use std::thread;
use std::sync::mpsc;
use std::collections::{HashSet, HashMap};
use std::time::Duration;
use macroquad::prelude::*;
use ::rand::rng;
use ::rand::RngExt;

use crate::constants::*;
use crate::cube::*;
use crate::skin::*;
use crate::render::*;
use crate::event::*;
use crate::threadutils::thread_id;

#[derive(Copy, Clone, PartialEq, Debug)]
pub enum PlayerState
{
	Arrived,
	Idle,
	GotoCabin,
	CheckingInside,
	Entering,
	Riding,
	Leaving,
	GotoEnd,
	End
}

pub struct Player
{
	pub target_pos: Vec3,
	pub pos: Vec3,
	pub rot: f32,
	pub walking: bool,
	pub skin_id: usize,
	pub state: PlayerState,
	pub cabin_id: usize,
	pub spawn_floor: usize,
	pub goal_floor: usize
}

#[derive(Debug)]
pub struct PlayerVisual
{
	pub pos: Vec3,
	pub rot: f32,
	pub walking: bool,
	pub state: PlayerState,
	pub cabin_id: usize,
	pub skin_id: usize,
	pub spawn_floor: usize,
	pub goal_floor: usize
}

impl PlayerVisual
{
	pub fn draw(&self, skins: &[Skin])
	{
		let skin = &skins[self.skin_id];
		draw_player(self.pos, self.rot, skin.slim, &skin.texture, self.walking);
		draw_digit(self.pos + vec3(0.0, 1.0, 0.0), WHITE, self.goal_floor + 1, 0.1);
	}
}

fn choose_target_floor(cur: usize) -> usize
{
	let mut goal;
	while {
		goal = rand::gen_range(0, NUM_FLOORS);
		goal == cur
	} {}

	goal
}

fn choose_skin(used_skins: &mut HashSet<usize>, max_players: usize) -> usize
{
	let mut skin_id;
	while {
		skin_id = rand::gen_range(0, max_players);
		used_skins.contains(&skin_id)
	} {}

	used_skins.insert(skin_id);
	skin_id
}

pub fn draw_players<'a>(players: impl IntoIterator<Item = &'a PlayerVisual>,
	skins: &[Skin])
{
	for player in players
	{
		player.draw(skins);
	}
}

pub fn spawn_players(
	players: &mut HashMap<u64, mpsc::Sender<Event>>,
	used_skins: &mut HashSet<usize>,
	max_players: usize, tx: &mpsc::Sender<Event>)
{
	if used_skins.len() < max_players &&
		rand::gen_range(0.0, 1.0) < get_frame_time() * SPAWN_RATE
	{
		let (id, sender) = Player::start(used_skins, max_players, tx);
		players.insert(id, sender);
	}
}

impl Player
{
	pub fn start(players: &mut HashSet<usize>,
		max_players: usize,
		txr: &mpsc::Sender<Event>) -> (u64, mpsc::Sender<Event>)
	{
		let floor = rand::gen_range(0, NUM_FLOORS);
		let y = floor as f32 * FLOOR_HEIGHT;
		let skin_id = choose_skin(players, max_players);

		let mut player = Player {
			pos: vec3(0.0, y, 0.0),
			target_pos: vec3(0.0, y, 0.0),
			rot: 0.0,
			walking: false,
			skin_id,
			state: PlayerState::Idle,
			cabin_id: 0,
			spawn_floor: floor,
			goal_floor: choose_target_floor(floor)
		};

		let (tx_c, rx_c) = mpsc::channel();
		let tx = txr.clone();
		let thread_id = thread_id();
		thread::spawn(move ||
		{
			let mut destination_flag = false;
			let _ = tx.send(Event::PlayerRequest(HallRequest {
				from: player.spawn_floor,
				up: player.goal_floor > player.spawn_floor
			}));

			let mut req_ticks = 0;
			let mut ticks = 0;
			let mut rng = rng();
			loop
			{
				while let Ok(event) = rx_c.try_recv()
				{
					match event
					{
						Event::CabinArrived(cabin_id, floor_no) =>
						{
							if player.state == PlayerState::Idle
							{
								player.target_pos = vec3(
									WALL + WIDTH / 2.0 + cabin_id as f32 * CABIN_STEP,
									player.pos.y, FLOOR_D - FLOOR_BORDER);
								player.cabin_id = cabin_id;
								player.state = PlayerState::GotoCabin;
							}
							else if player.state == PlayerState::Riding	&&
								floor_no == player.goal_floor
							{
								player.pos.y = player.goal_floor as f32 * FLOOR_HEIGHT;
								player.target_pos = vec3(
									WALL + WIDTH / 2.0 + cabin_id as f32 * CABIN_STEP,
									player.pos.y, FLOOR_D - FLOOR_BORDER);
								player.state = PlayerState::Leaving;
								let _ = tx.send(Event::OccupantLeaving(thread_id, player.cabin_id));
							}
						}
						Event::EnteringGranted(_player_id, _cabin_id) =>
						{
							let mx = WIDTH / 4.0;
							let mz = DEPTH / 4.0;
							let ox = rng.random_range(-mx..=mx);
							let oz = rng.random_range(-mz..=mz);

							player.state = PlayerState::Entering;
							player.target_pos = vec3(
								player.pos.x + ox,
								player.pos.y,
								FLOOR_D + DEPTH / 2.0 + oz);
						}
						Event::EnteringDenied(_player_id, _cabin_id) =>
						{
							player.state = PlayerState::Idle;
						}
						_ => {}
					}
				}

				match player.state
				{
					PlayerState::Arrived =>
					{
						if player.pos.distance(player.target_pos) < 0.3
						{
							player.target_pos = vec3(
								rand::gen_range(FLOOR_BORDER, FLOOR_W - FLOOR_BORDER),
								player.pos.y,
								rand::gen_range(FLOOR_BORDER, FLOOR_D - FLOOR_BORDER));
						}

						if ticks - req_ticks > 10 * TICKS_PER_SEC
						{
							player.state = PlayerState::Idle;
							player.spawn_floor = player.goal_floor;
							player.goal_floor = choose_target_floor(player.spawn_floor);
							req_ticks = ticks;
							let _ = tx.send(Event::PlayerRequest(HallRequest {
								from: player.spawn_floor,
								up: player.goal_floor > player.spawn_floor
							}));
						}
					}
					PlayerState::Idle =>
					{
						if player.pos.distance(player.target_pos) < 0.3
						{
							player.target_pos = vec3(
								rand::gen_range(FLOOR_BORDER, FLOOR_W - FLOOR_BORDER),
								player.pos.y,
								rand::gen_range(FLOOR_BORDER, FLOOR_D - FLOOR_BORDER));
						}

						if ticks - req_ticks > 10 * TICKS_PER_SEC
						{
							req_ticks = ticks;
							let _ = tx.send(Event::PlayerRequest(HallRequest {
								from: player.spawn_floor,
								up: player.goal_floor > player.spawn_floor
							}));
						}
					}
					PlayerState::GotoCabin =>
					{
						if destination_flag
						{
							let _ = tx.send(Event::RequestEntering(thread_id, player.cabin_id, player.spawn_floor));
							player.state = PlayerState::CheckingInside;
						}
					}
					PlayerState::CheckingInside =>
					{
						// Wait for check
					}
					PlayerState::Entering =>
					{
						if destination_flag
						{
							player.state = PlayerState::Riding;
							let _ = tx.send(Event::ButtonPressed(ElevatorRequest {
								cabin: player.cabin_id,
								to: player.goal_floor
							}));
						}
					}
					PlayerState::Riding =>
					{
						// Do Nothing
					}
					PlayerState::Leaving =>
					{
						if destination_flag
						{
							if ENDLESS
							{
								player.state = PlayerState::Arrived;
								req_ticks = ticks;
							}
							else
							{
								player.target_pos = vec3(FLOOR_W / 2.0,
									player.pos.y, 0.0);
								player.state = PlayerState::GotoEnd;
							}
						}
					}
					PlayerState::GotoEnd =>
					{
						if destination_flag
						{
							player.state = PlayerState::End;
						}
					}
					PlayerState::End =>
					{
						let _ = tx.send(Event::PlayerDespawn(thread_id));
						return;
					}
				}

				if destination_flag
				{
					destination_flag = false;
				}

				if player.pos.distance(player.target_pos) < 0.3
				{
					player.pos = player.target_pos;
					player.walking = false;
					destination_flag = true;
				}
				else
				{
					player.walking = true;

					let dir = (player.target_pos - player.pos).normalize();
					let upd = dir * INTERVAL_S * PLAYER_SPEED;

					player.rot = f32::atan2(dir.x, dir.z);
					player.pos += upd;
				}

				let _ = tx.send(Event::PlayerUpdate(thread_id,
					PlayerVisual
					{
						pos: player.pos,
						rot: player.rot,
						walking: player.walking,
						state: player.state,
						cabin_id: player.cabin_id,
						skin_id: player.skin_id,
						spawn_floor: player.spawn_floor,
						goal_floor: player.goal_floor
					}));

				thread::sleep(Duration::from_millis(INTERVAL_MS));
				ticks += 1;
			}
		});

		(thread_id, tx_c)
	}
}

const fn t(x: i32, y: i32, w: i32, h: i32) -> Rect
{
	const TW: f32 = 64.0;
	Rect::new(x as f32 / TW, y as f32 / TW, w as f32 / TW, h as f32 / TW)
}

const HEAD_TEX: [Rect; 6] =
[
	t(8, 8, 8, 8), t(24, 8, 8, 8),
	t(16, 8, 8, 8), t(0, 8, 8, 8),
	t(8, 0, 8, 8), t(16, 0, 8, 8)
];

const HEAD2_TEX: [Rect; 6] =
[
	t(40, 8, 8, 8),  t(32 + 24, 8, 8, 8),
	t(48, 8, 8, 8), t(32, 8, 8, 8),
	t(40, 0, 8, 8),  t(48, 0, 8, 8)
];

const RIGHT_LEG_TEX: [Rect; 6] =
[
	t(4, 20, 4, 12), t(12, 20, 4, 12),
	t(0, 20, 4, 12), t(8, 20, 4, 12),
	t(4, 16, 4, 4),  t(8, 16, 4, 4)
];

const RIGHT_LEG2_TEX: [Rect; 6] =
[
	t(4, 16 + 20, 4, 12), t(12, 16 + 20, 4, 12),
	t(0, 16 + 20, 4, 12), t( 8, 16 + 20, 4, 12),
	t(4, 16 + 16, 4, 4),  t( 8, 16 + 16, 4, 4)
];

const LEFT_LEG_TEX: [Rect; 6] =
[
	t(20, 52, 4, 12), t(28, 52, 4, 12),
	t(16, 52, 4, 12), t(24, 52, 4, 12),
	t(20, 48, 4, 4),  t(24, 48, 4, 4)
];

const LEFT_LEG2_TEX: [Rect; 6] =
[
	t(4, 52, 4, 12), t(28 - 16, 52, 4, 12),
	t(0, 52, 4, 12), t(24 - 16, 52, 4, 12),
	t(4, 48, 4, 4),  t(24 - 16, 48, 4, 4)
];

const BODY_TEX: [Rect; 6] =
[
	t(20, 20, 8, 12), t(32, 20, 8, 12),
	t(16, 20, 4, 12), t(28, 20, 4, 12),
	t(20, 16, 8, 4),  t(28, 16, 8, 4)
];

const BODY2_TEX: [Rect; 6] =
[
	t(20, 16 + 20, 8, 12), t(32, 16 + 20, 8, 12),
	t(16, 16 + 20, 4, 12), t(28, 16 + 20, 4, 12),
	t(20, 16 + 16, 8, 4),  t(28, 16 + 16, 8, 4)
];

const LEFT_ARM_TEX: [Rect; 6] =
[
	t(36, 52, 4, 12), t(44, 52, 4, 12),
	t(32, 52, 4, 12), t(40, 52, 4, 12),
	t(36, 48, 4, 4),  t(40, 48, 4, 4)
];

const LEFT_ARM2_TEX: [Rect; 6] =
[
	t(16 + 36, 52, 4, 12), t(16 + 44, 52, 4, 12),
	t(16 + 32, 52, 4, 12), t(16 + 40, 52, 4, 12),
	t(16 + 36, 48, 4, 4),  t(16 + 40, 48, 4, 4)
];

const RIGHT_ARM_TEX: [Rect; 6] =
[
	t(44, 20, 4, 12), t(52, 20, 4, 12),
	t(40, 20, 4, 12), t(48, 20, 4, 12),
	t(44, 16, 4, 4),  t(48, 16, 4, 4)
];

const RIGHT_ARM2_TEX: [Rect; 6] =
[
	t(44, 16 + 20, 4, 12), t(52, 16 + 20, 4, 12),
	t(40, 16 + 20, 4, 12), t(48, 16 + 20, 4, 12),
	t(44, 16 + 16, 4, 4),  t(48, 16 + 16, 4, 4)
];

const LEFT_ARM_TEX_SLIM: [Rect; 6] =
[
	t(36, 52, 3, 12), t(43, 52, 3, 12),
	t(32, 52, 4, 12), t(39, 52, 4, 12),
	t(36, 48, 3, 4),  t(39, 48, 3, 4)
];

const LEFT_ARM2_TEX_SLIM: [Rect; 6] =
[
	t(36 + 14, 52, 3, 12), t(43 + 14, 52, 3, 12),
	t(32 + 14, 52, 4, 12), t(39 + 14, 52, 4, 12),
	t(36 + 14, 48, 3, 4),  t(39 + 14, 48, 3, 4)
];

const RIGHT_ARM_TEX_SLIM: [Rect; 6] =
[
	t(44, 20, 3, 12), t(51, 20, 3, 12),
	t(40, 20, 4, 12), t(47, 20, 4, 12),
	t(44, 16, 3, 4),  t(47, 16, 3, 4)
];

const RIGHT_ARM2_TEX_SLIM: [Rect; 6] =
[
	t(44, 20 + 16, 3, 12), t(51, 20 + 16, 3, 12),
	t(40, 20 + 16, 4, 12), t(47, 20 + 16, 4, 12),
	t(44, 16 + 16, 3, 4),  t(47, 16 + 16, 3, 4)
];

struct Layer
{
	head: [Rect; 6],
	body: [Rect; 6],
	left_arm: [Rect; 6],
	right_arm: [Rect; 6],
	left_leg: [Rect; 6],
	right_leg: [Rect; 6],
	left_arm_slim: [Rect; 6],
	right_arm_slim: [Rect; 6]
}

const LAYER_INNER: Layer = Layer {
	head: HEAD_TEX,
	body: BODY_TEX,
	left_arm: LEFT_ARM_TEX,
	right_arm: RIGHT_ARM_TEX,
	left_leg: LEFT_LEG_TEX,
	right_leg: RIGHT_LEG_TEX,
	left_arm_slim: LEFT_ARM_TEX_SLIM,
	right_arm_slim: RIGHT_ARM_TEX_SLIM
};

const LAYER_OUTER: Layer = Layer {
	head: HEAD2_TEX,
	body: BODY2_TEX,
	left_arm: LEFT_ARM2_TEX,
	right_arm: RIGHT_ARM2_TEX,
	left_leg: LEFT_LEG2_TEX,
	right_leg: RIGHT_LEG2_TEX,
	left_arm_slim: LEFT_ARM2_TEX_SLIM,
	right_arm_slim: RIGHT_ARM2_TEX_SLIM
};

fn draw_layer(pos: Vec3, rot: f32, size: f32, mut scale: f32, arm_thin: bool,
	texture: &Texture2D, layer: &Layer, walking: bool)
{
	let head_size = 8.0 * size;
	let arm_wide = if arm_thin { 3.0 } else { 4.0 } * size;
	let arm_thick = 4.0 * size;
	let arm_height = 12.0 * size;
	let leg_width = 4.0 * size;
	let leg_height = 12.0 * size;
	let body_width = 8.0 * size;
	let body_thick = 4.0 * size;
	let body_height = 12.0 * size;

	let transform = Mat4::from_translation(pos) *
		Mat4::from_rotation_y(rot) * Mat4::from_translation(-pos);

	let angle = if walking
		{
			(get_time() * 5.0).sin() as f32 * 30.0_f32.to_radians()
		}
		else
		{
			0.0
		};

	// Legs
	draw_cube_textured(transform, pos + vec3(-leg_width, 0.0, -leg_width / 2.0),
		vec3(leg_width, leg_height, leg_width),
		pos + vec3(0.0, leg_height, 0.0), vec3(angle, 0.0, 0.0),
		texture, layer.left_leg, scale);

	scale += 0.0001;

	draw_cube_textured(transform, pos + vec3(0.0, 0.0, -leg_width / 2.0),
		vec3(leg_width, leg_height, leg_width),
		pos + vec3(0.0, leg_height, 0.0), vec3(-angle, 0.0, 0.0),
		texture, layer.right_leg, scale);

	scale += 0.0001;

	// Arms
	draw_cube_textured(transform, pos + vec3(-leg_width - arm_wide, leg_height, -arm_thick / 2.0),
		vec3(arm_wide, arm_height, arm_thick),
		pos + vec3(0.0, leg_height + body_height - arm_thick / 2.0, 0.0), vec3(-angle, 0.0, 0.0),
		texture, if arm_thin { layer.right_arm_slim } else { layer.right_arm }, scale);

	scale += 0.0001;

	draw_cube_textured(transform, pos + vec3(leg_width, leg_height, -arm_thick / 2.0),
		vec3(arm_wide, arm_height, arm_thick),
		pos + vec3(0.0, leg_height + body_height - arm_thick / 2.0, 0.0), vec3(angle, 0.0, 0.0),
		texture, if arm_thin { layer.left_arm_slim } else { layer.left_arm }, scale);

	scale += 0.0001;

	// Body
	draw_cube_textured(transform, pos + vec3(-body_width / 2.0, leg_height, -body_thick / 2.0),
		vec3(body_width, body_height, body_thick),
		vec3(0.0, 0.0, 0.0), vec3(0.0, 0.0, 0.0),
		texture, layer.body, scale);

	scale += 0.0001;

	// Head
	draw_cube_textured(transform, pos + vec3(-head_size / 2.0, leg_height + body_height, -head_size / 2.0),
		vec3(head_size, head_size, head_size),
		vec3(0.0, 0.0, 0.0), vec3(0.0, 0.0, 0.0),
		texture, layer.head, scale);
}

pub fn draw_player(pos: Vec3, rot: f32, arm_thin: bool, texture: &Texture2D,
	walking: bool)
{
	let size = 0.03;
	draw_layer(pos, rot, size, 0.0, arm_thin, texture, &LAYER_INNER, walking);
	draw_layer(pos, rot, size, 0.01, arm_thin, texture, &LAYER_OUTER, walking);
}
