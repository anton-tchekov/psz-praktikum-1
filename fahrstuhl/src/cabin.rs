use std::thread;
use std::sync::mpsc;
use std::time::Duration;
use macroquad::prelude::*;
use ::rand::seq::SliceRandom;
use crate::constants::*;
use crate::Event;

#[derive(Copy, Clone, PartialEq, Debug)]
pub enum CabinState
{
	DoorClosing,
	Moving,
	DoorOpening,
	Stopped
}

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
	ticks_stopped: u32,
	ticks_requested: u32,
	occupants: u32
}

#[derive(Copy, Clone, Debug)]
pub struct CabinVisual
{
	pub id: usize,
	pub y: f32,
	pub door: f32,
	pub from: usize,
	pub target: usize,
	pub state: CabinState,
	pub floor_flags: u32,
	pub occupants: u32
}

impl Cabin
{
	fn go(&mut self, to: usize)
	{
		self.target = to;
		self.state = CabinState::DoorClosing;
	}

	pub fn start(id: usize, txr: &mpsc::Sender<Event>) -> mpsc::Sender<Event>
	{
		let (tx_c, rx_c) = mpsc::channel();
		let tx = txr.clone();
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
				ticks_requested: 0,
				ticks_stopped: 0,
				occupants: 0
			};

			let mut ticks = 0;
			loop
			{
				while let Ok(event) = rx_c.try_recv()
				{
					match event
					{
						Event::CabinRequest(floor) =>
						{
							if cabin.from == floor
							{
								let _ = tx.send(Event::CabinArrived(cabin.id, floor));
							}
							else
							{
								cabin.floor_flags |= 1 << floor;
							}
						}
						Event::CabinInsideRequest(floor) =>
						{
							cabin.floor_flags |= 1 << floor;
							cabin.ticks_requested = ticks;
						}
						Event::RequestEntering(player_id, cabin_id, player_from) =>
						{
							if cabin.state == CabinState::Stopped &&
								cabin.from == player_from
							{
								if cabin.occupants < MAX_OCCUPANTS
								{
									cabin.occupants += 1;
									let _ = tx.send(Event::EnteringGranted(player_id, cabin_id));
								}
								else
								{
									let _ = tx.send(Event::EnteringDenied(player_id, cabin_id));
								}
							}
						}
						Event::OccupantLeaving(_player_id, _cabin_id) =>
						{
							if cabin.occupants > 0
							{
								cabin.occupants -= 1;
							}
						}
						_ => {}
					}
				}

				match cabin.state
				{
					CabinState::Stopped =>
					{
						if (ticks - cabin.ticks_stopped > 30 * TICKS_PER_SEC) ||
							(ticks - cabin.ticks_requested > 10 * TICKS_PER_SEC)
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
						}
					}
					CabinState::DoorClosing =>
					{
						if cabin.door == 1.0
						{
							cabin.state = CabinState::Moving;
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
							cabin.ticks_stopped = ticks;
							cabin.ticks_requested = ticks;
							let _ = tx.send(Event::CabinArrived(cabin.id, cabin.target));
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

				let _ = tx.send(Event::CabinUpdate(
					CabinVisual
					{
						id: cabin.id,
						y: cabin.y,
						door: cabin.door,
						from: cabin.from,
						target: cabin.target,
						state: cabin.state,
						floor_flags: cabin.floor_flags,
						occupants: cabin.occupants
					}));

				thread::sleep(Duration::from_millis(INTERVAL_MS));
				ticks += 1;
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

pub fn cabin_print_targets<'a>(visuals: impl IntoIterator<Item = &'a CabinVisual>)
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

		draw_text(format!("Cabin ({}/{}) {}: {}", cabin.occupants, MAX_OCCUPANTS, cabin.id, s), 10.0, y, 24.0, WHITE);
		y += 30.0;
	}
}
