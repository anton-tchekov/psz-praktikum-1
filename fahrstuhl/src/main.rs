mod cabin;
mod floor;
mod cube;
mod player;
mod skin;
mod render;
mod camera_params;
mod constants;
mod event;
mod threadutils;

use std::sync::mpsc;
use std::collections::{HashSet, HashMap, BTreeMap};

use macroquad::prelude::*;
use crate::event::*;
use crate::camera_params::*;
use crate::constants::*;
use crate::floor::*;
use crate::cabin::*;
use crate::skin::*;
use crate::render::*;
use crate::player::*;

#[macroquad::main("Fahrstuhl")]
async fn main()
{
	let (tx, rx) = mpsc::channel();
	let skins = load_skins().await;
	let mut camera_params = CameraParams::new(vec3(-4.85, 7.08, -11.9), 2.65, -0.13);
	let mut saved_params = camera_params;
	let mut cabins: [mpsc::Sender<Event>; NUM_CABINS] =
		std::array::from_fn(|i| Cabin::start(i, &tx));

	let mut floors: [Floor; NUM_FLOORS] = [Floor::new(); NUM_FLOORS];
	floors[0].doors.fill(0.0);

	let mut used_skins = HashSet::new();
	let mut players: HashMap<u64, mpsc::Sender<Event>> = HashMap::new();
	let mut player_visuals: BTreeMap<u64, PlayerVisual> = BTreeMap::new();
	let mut cabin_visuals = BTreeMap::new();

	let mut selected_view = None;

	rand::srand(macroquad::miniquad::date::now() as _);
	loop
	{
		clear_background(BLACK);

		if is_key_pressed(KeyCode::Escape)
		{
			selected_view = None;
			camera_params = saved_params;
		}
		else if is_key_pressed(KeyCode::Tab)
		{
			let player_keys: Vec<_> = player_visuals.keys().cloned().collect();
			let reverse = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);

			if selected_view.is_none()
			{
				saved_params = camera_params;
			}

			selected_view = if player_keys.is_empty()
			{
				None
			}
			else
			{
				match selected_view.as_ref().and_then(|current| player_keys.iter().position(|k| k == current)) {
					Some(i) if reverse => {
						if i == 0 {
							None
						} else {
							Some(player_keys[i - 1])
						}
					}
					Some(i) => {
						if i == player_keys.len() - 1 {
							None
						} else {
							Some(player_keys[i + 1])
						}
					}
					None if reverse => Some(player_keys[player_keys.len() - 1]),
					None => Some(player_keys[0])
				}
			};

			if selected_view.is_none()
			{
				camera_params = saved_params;
			}
		}

		while let Ok(event) = rx.try_recv()
		{
			match event
			{
				Event::PlayerUpdate(_, _) => {}
				Event::CabinUpdate(_) => {},
				_ => {
					println!("{event:?}");
				}
			}

			match event
			{
				Event::PlayerRequest(hall_req) =>
				{
					let floor = &mut floors[hall_req.from];
					if hall_req.up && !floor.indicator_up_on
					{
						floor.indicator_up_on = true;
						cabins_add_request(hall_req.from, hall_req.up,
							cabin_visuals.values(), &mut cabins);
					}
					else if !hall_req.up && !floor.indicator_up_on
					{
						floor.indicator_down_on = true;
						cabins_add_request(hall_req.from, hall_req.up,
							cabin_visuals.values(), &mut cabins);
					}
				}
				Event::ButtonPressed(elevator_req) =>
				{
					let _ = cabins[elevator_req.cabin].send(
						Event::CabinInsideRequest(elevator_req.to));
				}
				Event::PlayerUpdate(thread_id, mut visual) =>
				{
					if visual.state == PlayerState::Riding
					{
						if let Some(pv) = player_visuals.get(&thread_id)
						{
							// Nastiest hack ever
							visual.pos.y = pv.pos.y;
						}
					}

					player_visuals.insert(thread_id, visual);
				}
				Event::PlayerDespawn(thread_id) =>
				{
					player_visuals.remove(&thread_id);
					players.remove(&thread_id);
				}
				Event::CabinUpdate(cabin) =>
				{
					if cabin.state == CabinState::DoorClosing
					{
						floors[cabin.from].doors[cabin.id] = cabin.door;
					}

					if cabin.state == CabinState::DoorOpening
					{
						floors[cabin.target].doors[cabin.id] = cabin.door;
					}

					cabin_visuals.insert(cabin.id, cabin);

					// Temporarily Update Player Visuals (for smooth update)
					for player in &mut player_visuals.values_mut()
					{
						if player.cabin_id == cabin.id &&
							player.state == PlayerState::Riding
						{
							player.pos.y = cabin.y;
						}
					}
				}
				Event::CabinArrived(cabin_id, floor_no) =>
				{
					let floor = &mut floors[floor_no];
					floor.indicator_up_on = false;
					floor.indicator_down_on = false;

					for (id, player) in &player_visuals
					{
						if player.state == PlayerState::Idle &&
							player.spawn_floor == floor_no &&
							let Some(sender) = players.get(id)
						{
							let _ = sender.send(Event::CabinArrived(cabin_id, floor_no));
						}
						else if player.state == PlayerState::Riding &&
							player.goal_floor == floor_no &&
							cabin_id == player.cabin_id &&
							let Some(sender) = players.get(id)
						{
							let _ = sender.send(Event::CabinArrived(cabin_id, floor_no));
						}
					}
				}
				Event::OccupantLeaving(player_id, cabin_id) =>
				{
					let _ = cabins[cabin_id].send(
						Event::OccupantLeaving(player_id, cabin_id));
				}
				Event::RequestEntering(player_id, cabin_id, player_from) =>
				{
					let _ = cabins[cabin_id].send(
						Event::RequestEntering(player_id, cabin_id, player_from));
				}
				Event::EnteringGranted(player_id, cabin_id) =>
				{
					if let Some(sender) = players.get(&player_id)
					{
						let _ = sender.send(
							Event::EnteringGranted(player_id, cabin_id));
					}
				}
				Event::EnteringDenied(player_id, cabin_id) =>
				{
					if let Some(sender) = players.get(&player_id)
					{
						let _ = sender.send(
							Event::EnteringDenied(player_id, cabin_id));
					}
				}
				_ => {}
			}
		}

		spawn_players(&mut players, &mut used_skins, skins.len(), &tx);

		let movement =
			if let Some(key) = selected_view &&
				let Some(vis) = player_visuals.get(&key)
			{
				camera_params.follow_player(vis);
				false
			}
			else { true };

		camera_params.update(movement);
		draw_scene(cabin_visuals.values(), &floors);
		draw_players(player_visuals.values(), &skins);
		set_default_camera();

		draw_text("PSZ-02: Fahrstuhl", 10.0, 25.0, 30.0, WHITE);

		draw_text(format!("X = {:.02} | Y = {:.02} | Z = {:.02}",
			camera_params.pos.x, camera_params.pos.y, camera_params.pos.z),
			10.0, 75.0, 24.0, WHITE);

		draw_text(format!("Yaw = {:.02} | Pitch = {:.02}",
			camera_params.yaw.to_degrees(), camera_params.pitch.to_degrees()),
			10.0, 100.0, 24.0, WHITE);

		draw_text(format!("Num Characters = {}", player_visuals.len()),
			10.0, 125.0, 24.0, WHITE);

		let mut i = 0.0;
		for (id, player) in &player_visuals
		{
			draw_text(format!("Player {id}: {:?}", player.state),
				10.0, 250.0 + i, 24.0, WHITE);
			i += 25.0;
		}

		cabin_print_targets(cabin_visuals.values());

		next_frame().await
	}
}
