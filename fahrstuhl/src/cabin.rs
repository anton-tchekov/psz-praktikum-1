use std::thread;
use std::sync::{mpsc, Arc, RwLock};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use macroquad::prelude::*;
use ::rand::seq::SliceRandom;
use crate::constants::*;
use crate::Event;

#[derive(Copy, Clone, PartialEq)]
pub enum CabinState
{
	DoorClosing,
	Moving,
	DoorOpening,
	/// Halts at a floor with open doors
	Stopped,
	/// S4: Stands at a floor with closed doors
	Idle
}

//#[derive(Copy, Clone)]
pub struct Cabin
{
	pub id: usize,
	pub y: f32,
	pub door: f32,
	pub from: usize,
	pub target: usize,
	pub state: CabinState,
	pub move_up: bool,
	pub floor_flags: u32,
	pub dwell: f32
}

#[derive(Copy, Clone)]
pub struct CabinVisual
{
	pub id: usize,
	pub y: f32,
	pub door: f32,
	pub from: usize,
	pub target: usize,
	pub state: CabinState,
	pub move_up: bool,
	pub floor_flags: u32
}

impl CabinVisual
{
	/// P2: Cabin halts at the floor and the doors are not fully closed
	pub fn can_enter_at(&self, floor: usize) -> bool
	{
		let at = match self.state
		{
			CabinState::DoorOpening => self.target,
			CabinState::Moving => return false,
			_ => self.from
		};

		at == floor && self.door < 1.0
	}

	/// P4: Doors are fully open at the floor
	pub fn can_leave_at(&self, floor: usize) -> bool
	{
		self.state == CabinState::Stopped && self.from == floor && self.door == 0.0
	}
}

/// Latest state of each cabin, written by the cabin threads,
/// read by the passenger threads
pub type CabinStatus = Arc<[CabinShared; NUM_CABINS]>;

pub struct CabinShared
{
	pub visual: RwLock<CabinVisual>,
	/// S5: Passengers inside or on their way in
	pub passengers: AtomicUsize
}

pub fn new_cabin_status() -> CabinStatus
{
	Arc::new(std::array::from_fn(|id| CabinShared
	{
		passengers: AtomicUsize::new(0),
		visual: RwLock::new(CabinVisual
		{
			id,
			y: 0.0,
			door: 0.0,
			from: 0,
			target: 0,
			state: CabinState::Stopped,
			move_up: true,
			floor_flags: 0
		})
	}))
}

pub fn read_cabin(status: &CabinStatus, id: usize) -> CabinVisual
{
	*status[id].visual.read().unwrap()
}

/// S5: Take a place in the cabin. Fails if the cabin is full.
/// Atomic, so two passengers can never take the last place together.
pub fn reserve_place(status: &CabinStatus, id: usize) -> bool
{
	status[id].passengers
		.try_update(Ordering::SeqCst, Ordering::SeqCst,
			|n| if n < MAX_PASSENGERS { Some(n + 1) } else { None })
		.is_ok()
}

pub fn free_place(status: &CabinStatus, id: usize)
{
	status[id].passengers.fetch_sub(1, Ordering::SeqCst);
}

impl Cabin
{
	fn go(&mut self, to: usize)
	{
		self.target = to;
		self.state = CabinState::DoorClosing;
	}

	pub fn start(id: usize, txr: &mpsc::Sender<Event>, status: &CabinStatus)
		-> mpsc::Sender<Event>
	{
		let (tx_c, rx_c) = mpsc::channel();
		let tx = txr.clone();
		let status = status.clone();
		thread::spawn(move ||
		{
			let mut cabin = Cabin
			{
				id,
				y: 0.0,
				door: 0.0,
				from: 0,
				target: 0,
				state: CabinState::Stopped,
				move_up: true,
				floor_flags: 0,
				dwell: 0.0
			};

			loop
			{
				while let Ok(event) = rx_c.try_recv()
				{
					match event
					{
						Event::CabinRequest(floor) =>
						{
							cabin.floor_flags |= 1 << floor;
						}
						Event::DoorBlocked(_) =>
						{
							// S7: Someone is in the door while closing: open again
							if cabin.state == CabinState::DoorClosing
							{
								cabin.target = cabin.from;
								cabin.state = CabinState::DoorOpening;
							}
						}
						_ => {}
					}
				}

				match cabin.state
				{
					CabinState::Stopped if cabin.dwell < DOOR_CLOSE_TIMEOUT =>
					{
						// Keep the doors open so passengers can enter and leave
						cabin.dwell += INTERVAL_S;
					}
					CabinState::Stopped =>
					{
						let mut closest_up = None;
						let mut closest_down = None;
						for i in (cabin.from + 1)..NUM_FLOORS
						{
							if cabin.floor_flags & (1 << i) != 0
							{
								closest_up = Some(i);
								break;
							}
						}

						for i in (0..cabin.from).rev()
						{
							if cabin.floor_flags & (1 << i) != 0
							{
								closest_down = Some(i);
								break;
							}
						}

						if cabin.move_up
						{
							if let Some(c_up) = closest_up
							{
								cabin.go(c_up);
							}
							else if let Some(c_down) = closest_down
							{
								cabin.go(c_down);
							}
						}
						else
						{
							if let Some(c_down) = closest_down
							{
								cabin.go(c_down);
							}
							else if let Some(c_up) = closest_up
							{
								cabin.go(c_up);
							}
						}

						// S4: Nothing to do, close the doors after the timeout
						if cabin.state == CabinState::Stopped
						{
							cabin.target = cabin.from;
							cabin.state = CabinState::DoorClosing;
						}
					}
					CabinState::Idle =>
					{
						if cabin.floor_flags & (1 << cabin.from) != 0
						{
							// Request for this floor: open the doors
							cabin.target = cabin.from;
							cabin.state = CabinState::DoorOpening;
						}
						else if cabin.floor_flags != 0
						{
							// Request for another floor: let Stopped pick it
							// (the doors are already closed)
							cabin.dwell = DOOR_CLOSE_TIMEOUT;
							cabin.state = CabinState::Stopped;
						}
					}
					CabinState::DoorClosing =>
					{
						if cabin.door == 1.0
						{
							cabin.state = if cabin.target == cabin.from
							{
								CabinState::Idle
							}
							else
							{
								CabinState::Moving
							};
						}
						else
						{
							cabin.door += DOOR_SPEED * INTERVAL_S;
							if cabin.door >= 1.0
							{
								cabin.door = 1.0;
							}
						}
					}
					CabinState::DoorOpening =>
					{
						if cabin.door == 0.0
						{
							cabin.floor_flags &= !(1 << cabin.target);
							cabin.from = cabin.target;
							cabin.state = CabinState::Stopped;
							cabin.dwell = 0.0;
							let _ = tx.send(Event::CabinArrived(cabin.target));
						}
						else
						{
							cabin.door -= DOOR_SPEED * INTERVAL_S;
							if cabin.door <= 0.0
							{
								cabin.door = 0.0;
							}
						}
					}
					CabinState::Moving =>
					{
						let target_y = cabin.target as f32 * FLOOR_HEIGHT;
						if cabin.y < target_y
						{
							cabin.move_up = true;
							cabin.y += CABIN_SPEED * INTERVAL_S;
							if cabin.y >= target_y
							{
								cabin.y = target_y;
								cabin.state = CabinState::DoorOpening;
							}
						}
						else if cabin.y > target_y
						{
							cabin.move_up = false;
							cabin.y -= CABIN_SPEED * INTERVAL_S;
							if cabin.y <= target_y
							{
								cabin.y = target_y;
								cabin.state = CabinState::DoorOpening;
							}
						}
					}
				}

				let visual = CabinVisual
					{
						id: cabin.id,
						y: cabin.y,
						door: cabin.door,
						from: cabin.from,
						target: cabin.target,
						state: cabin.state,
						move_up: cabin.move_up,
						floor_flags: cabin.floor_flags
					};

				*status[cabin.id].visual.write().unwrap() = visual;
				let _ = tx.send(Event::CabinUpdate(visual));

				thread::sleep(Duration::from_millis(INTERVAL_MS));
			}
		});

		tx_c
	}
}

pub fn cabins_add_request<'a>(floor: usize, dir: bool,
	visuals: impl IntoIterator<Item = &'a CabinVisual>,
	cabins: &mut [mpsc::Sender<Event>])
{
	let mut closest = 0;
	let mut min_goals = 1000;
	let mut min_dist = 1000.0;
	let mut vs: Vec<&'a CabinVisual> = visuals.into_iter().collect();
	vs.shuffle(&mut ::rand::rng());
	for visual in vs
	{
		if visual.floor_flags & (1 << floor) != 0
		{
			return;
		}

		let elev_dir = visual.target > visual.from;
		let dir_penalty = if dir != elev_dir { 1.0 } else { 0.0 };
		let dist = ((visual.y / FLOOR_HEIGHT) - (floor as f32)).abs() + dir_penalty;
		let goals = visual.floor_flags.count_ones();
		if dist < min_dist || (dist == min_dist && goals < min_goals)
		{
			min_dist = dist;
			min_goals = goals;
			closest = visual.id;
		}
	}

	let _ = cabins[closest].send(Event::CabinRequest(floor));
}

pub fn cabin_print_targets<'a>(visuals: impl IntoIterator<Item = &'a CabinVisual>,
	status: &CabinStatus)
{
	let mut y = 150.0;
	for cabin in visuals
	{
		let mut s = String::new();
		for bit in 0..NUM_FLOORS
		{
			if cabin.floor_flags & (1 << bit) != 0
			{
				s += &format!(" [{}]", bit + 1);
			}
		}

		// C4, S6: Show the number of passengers, and if the cabin is full
		let n = status[cabin.id].passengers.load(Ordering::SeqCst);
		let full = if n >= MAX_PASSENGERS { " FULL" } else { "" };
		draw_text(format!("Cabin {}: {}/{}{} |{}", cabin.id, n, MAX_PASSENGERS, full, s),
			10.0, y, 24.0, WHITE);
		y += 30.0;
	}
}
