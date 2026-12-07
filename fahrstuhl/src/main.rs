mod cabin;
mod floor;
mod cube;
mod player;
mod skin;
mod render;
mod camera_params;
mod constants;
mod event;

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
	let mut cabins: [mpsc::Sender<Event>; NUM_CABINS] =
		std::array::from_fn(|i| Cabin::start(i, &tx));

	let mut floors: [Floor; NUM_FLOORS] = [Floor::new(); NUM_FLOORS];
	floors[0].doors.fill(0.0);

	let mut used_skins = HashSet::new();
	let mut player_visuals = HashMap::new();
	let mut cabin_visuals = BTreeMap::new();

	rand::srand(macroquad::miniquad::date::now() as _);
	loop
	{
		clear_background(BLACK);
		draw_text("PSZ-02: Fahrstuhl", 10.0, 25.0, 30.0, WHITE);

		draw_text(format!("X = {:.02} | Y = {:.02} | Z = {:.02}",
			camera_params.pos.x, camera_params.pos.y, camera_params.pos.z),
			10.0, 75.0, 24.0, WHITE);

		draw_text(format!("Yaw = {:.02} | Pitch = {:.02}",
			camera_params.yaw.to_degrees(), camera_params.pitch.to_degrees()),
			10.0, 100.0, 24.0, WHITE);

		cabin_print_targets(cabin_visuals.values());

		while let Ok(event) = rx.try_recv()
		{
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
						Event::CabinRequest(elevator_req.to));
				}
				Event::PlayerUpdate(thread_id, visual) =>
				{
					player_visuals.insert(thread_id, visual);
				}
				Event::PlayerDespawn(thread_id) =>
				{
					player_visuals.remove(&thread_id);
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
				}
				Event::CabinArrived(floor) =>
				{

				}
				_ => {}
			}
		}

		spawn_players(&mut used_skins, skins.len(), &tx);

		camera_params.update();
		draw_scene(cabin_visuals.values(), &floors);
		draw_players(player_visuals.values(), &skins);
		set_default_camera();
		next_frame().await
	}
}
