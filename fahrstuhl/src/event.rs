use crate::player::PlayerVisual;
use crate::cabin::CabinVisual;

#[derive(Debug)]
pub struct HallRequest
{
	pub from: usize,
	pub up: bool
}

#[derive(Debug)]
pub struct ElevatorRequest
{
	pub cabin: usize,
	pub to: usize
}

#[derive(Debug)]
pub enum Event
{
	ButtonPressed(ElevatorRequest),
	PlayerRequest(HallRequest),
	PlayerUpdate(u64, PlayerVisual),
	PlayerDespawn(u64),
	CabinRequest(usize),
	CabinUpdate(CabinVisual),
	CabinArrived(usize, usize),
	CabinInsideRequest(usize),
	RequestEntering(u64, usize, usize),
	EnteringGranted(u64, usize),
	EnteringDenied(u64, usize),
	OccupantLeaving(u64, usize)
}
