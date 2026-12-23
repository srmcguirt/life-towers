//! People, minute by minute.
//!
//! The books close once a day. In between, this module says where everybody is at any
//! minute of that day: staff arriving in the morning rush, customers dropping in, queues
//! at the elevators, lunch, home time. It is built from the same numbers the economy uses
//! (headcounts, customers, walking and riding times, the elevator's average wait), so a
//! slow elevator shows up as a queue in the lobby.
//!
//! It is a pure function of the city and the clock and changes nothing. That is what lets
//! you watch a morning in slow motion or skip ten years and still get the same city.

use crate::rng::{self, Stream};
use crate::world::{Sector, TowerWorld};

/// The part of the day worth watching: nobody is about before or after.
pub const DAY_START: f32 = 6.5 * 60.0;
pub const DAY_END: f32 = 19.5 * 60.0;

/// The street runs one level below the lobby.
pub const STREET: f32 = -1.0;
/// Middle of the elevator shaft, in suites from the left edge of its column.
pub const SHAFT: f32 = 0.125;
/// Minutes spent walking along the street to or from the door.
const APPROACH: f32 = 4.0;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Doing {
    Walking,
    /// Queueing for the elevator.
    Waiting,
    Riding,
    /// At work, or being served.
    Inside,
}

#[derive(Copy, Clone, Debug)]
pub struct Person {
    pub tower: usize,
    /// In suites from the left edge of the tower.
    pub x: f32,
    /// In floors; the feet are at this level. `STREET` is outside.
    pub y: f32,
    pub sector: usize,
    pub staff: bool,
    /// Paying for a desk by the day in one of the player's workspaces.
    pub guest: bool,
    pub doing: Doing,
    /// Which of the firm's people this is.
    pub number: u32,
    /// Fixed for a person: use it for clothes and the like.
    pub look: u32,
    pub heading_right: bool,
    /// Settled at a desk behind the others: there, but not worth drawing.
    pub in_back: bool,
}

/// Staff that fit side by side across one bay.
const DESKS_PER_BAY: u32 = 4;

/// An elevator car.
#[derive(Copy, Clone, Debug)]
pub struct Car {
    pub tower: usize,
    pub y: f32,
}

struct Lift {
    core: f32,
    top: f32,
    walk: f32,
    stairs: f32,
    ride: f32,
    stop: f32,
    wait: f32,
    /// Minutes between departures. Turning up at random means waiting half of it.
    interval: f32,
}

impl Lift {
    fn of(world: &TowerWorld, tower: usize) -> Lift {
        let t = &world.cfg.travel;
        let wait = world.elevators[tower].wait;
        Lift {
            core: world.travel[tower].core as f32 + SHAFT,
            top: (world.travel[tower].floors - 1) as f32,
            walk: t.walk_minutes_per_suite,
            stairs: t.stairs_minutes_per_floor,
            ride: t.ride_minutes_per_floor,
            stop: t.stop_minutes,
            wait,
            interval: (2.0 * wait).max(0.1),
        }
    }

    /// First departure from the lobby at or after `t`, given one passes `offset` later.
    fn next(&self, t: f32, offset: f32) -> f32 {
        ((t - offset) / self.interval).ceil() * self.interval
    }

    fn takes_stairs(&self, floor: f32) -> bool {
        self.stairs * floor <= self.wait + self.stop + self.ride * floor
    }

    /// Height of the car that left the lobby at `departed`, up to the top and back.
    fn car_height(&self, since: f32) -> f32 {
        let up = ((since - self.stop) / self.ride.max(1e-3)).max(0.0);
        if up <= self.top { up } else { (2.0 * self.top - up).max(0.0) }
    }

    /// Where someone is `t` minutes into the day on their way in from the street, having
    /// reached the door at `door`. `None` before they turn up, `Err(arrival)` once there.
    fn inbound(&self, t: f32, door: f32, floor: f32, desk: f32, width: f32, look: u32) -> Option<Result<(f32, f32, Doing, bool), f32>> {
        let from_left = look & 1 == 0;
        if t < door - APPROACH {
            return None;
        }
        if t < door {
            let edge = if from_left { -1.0 } else { width + 1.0 };
            let s = (t - door + APPROACH) / APPROACH;
            return Some(Ok((edge + (self.core - edge) * s, STREET, Doing::Walking, from_left)));
        }
        let mut upstairs = door;
        if floor > 0.0 {
            if self.takes_stairs(floor) {
                upstairs = door + self.stairs * floor;
                if t < upstairs {
                    return Some(Ok((self.core, (t - door) / self.stairs.max(1e-3), Doing::Walking, from_left)));
                }
            } else {
                let leaves = self.next(door, 0.0);
                if t < leaves {
                    return Some(Ok((self.queue(look), 0.0, Doing::Waiting, true)));
                }
                upstairs = leaves + self.stop + self.ride * floor;
                if t < upstairs {
                    return Some(Ok((self.core, self.car_height(t - leaves).min(floor), Doing::Riding, true)));
                }
            }
        }
        let there = upstairs + self.walk * (desk - self.core).abs();
        if t < there {
            let s = (t - upstairs) / (there - upstairs).max(1e-3);
            return Some(Ok((self.core + (desk - self.core) * s, floor, Doing::Walking, desk > self.core)));
        }
        Some(Err(there))
    }

    /// The way out, leaving the desk at `leave`. `None` once they are gone.
    fn outbound(&self, t: f32, leave: f32, floor: f32, desk: f32, width: f32, look: u32) -> Option<(f32, f32, Doing, bool)> {
        let to_right = look & 2 == 0;
        let core = leave + self.walk * (desk - self.core).abs();
        if t < core {
            let s = (t - leave) / (core - leave).max(1e-3);
            return Some((desk + (self.core - desk) * s, floor, Doing::Walking, desk < self.core));
        }
        let mut door = core;
        if floor > 0.0 {
            if self.takes_stairs(floor) {
                door = core + self.stairs * floor;
                if t < door {
                    return Some((self.core, floor - (t - core) / self.stairs.max(1e-3), Doing::Walking, to_right));
                }
            } else {
                // Cars pick up on the way down.
                let passes = self.stop + self.ride * (2.0 * self.top - floor);
                let boards = self.next(core, passes) + passes;
                if t < boards {
                    return Some((self.queue(look), floor, Doing::Waiting, true));
                }
                door = boards + self.ride * floor;
                if t < door {
                    return Some((self.core, floor * (1.0 - (t - boards) / (door - boards).max(1e-3)), Doing::Riding, true));
                }
            }
        }
        if t < door + APPROACH {
            let edge = if to_right { width + 1.0 } else { -1.0 };
            let s = (t - door) / APPROACH;
            return Some((self.core + (edge - self.core) * s, STREET, Doing::Walking, to_right));
        }
        None
    }

    fn queue(&self, look: u32) -> f32 {
        self.core - 0.35 - 1.8 * ((look >> 8) & 0xff) as f32 / 255.0
    }
}

/// Everyone who is in or near the towers at `minute` past midnight.
pub fn people_at(world: &TowerWorld, minute: f32, out: &mut Vec<Person>) {
    out.clear();
    let lifts: Vec<Lift> = (0..world.num_towers).map(|t| Lift::of(world, t)).collect();
    let width = world.suites_per_floor as f32;
    let rush = world.cfg.elevator.rush_minutes;
    let lunch_out = world.cfg.travel.staff_trips >= 3.0;
    let pop = &world.pop;
    for i in 0..pop.len() {
        if !pop.is_trading(i) {
            continue;
        }
        let at = pop.suite_idx[i] as usize;
        let (tower, floor, x) = world.coords(at);
        let lift = &lifts[tower];
        let sector = pop.sector[i].idx();
        let bays = world.bays_of(at) as f32;
        let (floor, x) = (floor as f32, x as f32);
        let draw = |k: u32, what: u64| rng::unit(world.seed, world.tick, (pop.uid[i] << 12 | k as u64) ^ what << 58, Stream::People);
        let mut add = |place: (f32, f32, Doing, bool), staff: bool, number: u32, look: u32| {
            let in_back = staff && place.2 == Doing::Inside && number >= DESKS_PER_BAY * bays as u32;
            out.push(Person { tower, x: place.0, y: place.1, doing: place.2, heading_right: place.3, sector, staff, guest: false, number, look, in_back });
        };

        // Staff: in for opening time, out to lunch, home at five.
        let opens = 9.0 * 60.0 - world.cfg.sectors.setup_minutes[sector];
        for k in 0..pop.headcount[i] as u32 {
            // The same face every day.
            let look = (rng::philox_hash(world.seed, 0, pop.uid[i] << 12 | k as u64, Stream::People) & 0xffff_ffff) as u32;
            let desks = DESKS_PER_BAY as f32 * bays;
            let seat = (k as f32 % desks + 0.35 + 0.3 * ((look >> 16) & 0xff) as f32 / 255.0) / desks;
            let desk = x + bays * (0.06 + 0.88 * seat);
            let door = opens - rush * draw(k, 0);
            let home = 17.0 * 60.0 + 45.0 * draw(k, 1);
            let lunch = 11.75 * 60.0 + 60.0 * draw(k, 2);
            let back = lunch + 25.0 + 25.0 * draw(k, 3);
            let place = if lunch_out && minute >= lunch && minute < back - APPROACH {
                lift.outbound(minute, lunch, floor, desk, width, look)
            } else if minute >= home {
                lift.outbound(minute, home, floor, desk, width, look)
            } else {
                let door = if lunch_out && minute >= back - APPROACH { back } else { door };
                lift.inbound(minute, door, floor, desk, width, look).map(|r| r.unwrap_or((desk, floor, Doing::Inside, look & 4 == 0)))
            };
            if let Some(place) = place {
                add(place, true, k, look);
            }
        }

        // Customers: some come in the morning rush, the rest through the day.
        for k in 0..pop.visitors[i].round().min(2000.0) as u32 {
            let n = k + 1024;
            let door = if draw(n, 0) < world.cfg.elevator.visitor_rush_share {
                9.0 * 60.0 + rush * draw(n, 1)
            } else {
                9.5 * 60.0 + 7.0 * 60.0 * draw(n, 1)
            };
            let look = (draw(n, 2) * 4.0e9) as u32;
            let desk = x + bays * (0.12 + 0.76 * draw(n, 3));
            let stay = 6.0 + 24.0 * draw(n, 4);
            let place = match lift.inbound(minute, door, floor, desk, width, look) {
                None => None,
                Some(Ok(place)) => Some(place),
                Some(Err(there)) if minute < there + stay => Some((desk, floor, Doing::Inside, look & 4 == 0)),
                Some(Err(there)) => lift.outbound(minute, there + stay, floor, desk, width, look),
            };
            if let Some(place) = place {
                add(place, false, k, look);
            }
        }
    }
    guests_at(world, &lifts, minute, out);
}

/// Freelancers who have taken a desk for the day: they drift in, stay some hours and go.
fn guests_at(world: &TowerWorld, lifts: &[Lift], minute: f32, out: &mut Vec<Person>) {
    let width = world.suites_per_floor as f32;
    for w in &world.workspaces {
        let at = w.office as usize;
        let (tower, floor, x) = world.coords(at);
        let (lift, bays) = (&lifts[tower], world.bays_of(at) as f32);
        let (floor, x) = (floor as f32, x as f32);
        let desks = DESKS_PER_BAY as f32 * bays;
        for number in 0..w.guests as u32 {
            let draw = |what: u64| rng::unit(world.seed, world.tick, (1 << 50 | (at as u64) << 12 | number as u64) ^ what << 58, Stream::People);
            let look = (draw(0) * 4.0e9) as u32;
            let desk = x + bays * (0.06 + 0.88 * (number as f32 % desks + 0.35 + 0.3 * draw(1)) / desks);
            let door = 8.5 * 60.0 + 120.0 * draw(2);
            let stay = 60.0 * (4.0 + 4.0 * draw(3));
            let place = match lift.inbound(minute, door, floor, desk, width, look) {
                None => continue,
                Some(Ok(place)) => Some(place),
                Some(Err(there)) if minute < there + stay => Some((desk, floor, Doing::Inside, look & 4 == 0)),
                Some(Err(there)) => lift.outbound(minute, there + stay, floor, desk, width, look),
            };
            let Some((x, y, doing, heading_right)) = place else {
                continue;
            };
            let in_back = doing == Doing::Inside && number >= DESKS_PER_BAY * bays as u32;
            out.push(Person { tower, x, y, sector: Sector::TechStartup.idx(), staff: true, guest: true, doing, number, look, heading_right, in_back });
        }
    }
}

/// Every elevator car that is on its way somewhere at `minute`.
pub fn cars_at(world: &TowerWorld, minute: f32, out: &mut Vec<Car>) {
    out.clear();
    for tower in 0..world.num_towers {
        let lift = Lift::of(world, tower);
        let trip = lift.stop + 2.0 * lift.top * lift.ride;
        let latest = (minute / lift.interval).floor();
        for back in 0..world.tower_cars[tower] {
            let since = minute - (latest - back as f32) * lift.interval;
            let y = if since < trip { lift.car_height(since) } else { 0.0 };
            out.push(Car { tower, y });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SimConfig;

    #[test]
    fn a_day_fills_and_empties_the_towers() {
        let mut cfg = SimConfig::default();
        cfg.macro_cycle.remix = 0.0;
        let mut w = TowerWorld::new(cfg);
        w.run(700);
        let before = w.tick;
        let mut crowd = Vec::new();
        let mut at = |minute: f32| {
            people_at(&w, minute, &mut crowd);
            let staff_in = crowd.iter().filter(|p| p.staff && p.doing == Doing::Inside).count();
            let waiting = crowd.iter().filter(|p| p.doing == Doing::Waiting).count();
            for p in &crowd {
                assert!(p.x > -1.5 && p.x < w.suites_per_floor as f32 + 1.5 && p.y >= STREET && p.y < w.floors as f32, "{p:?}");
            }
            (crowd.len(), staff_in, waiting)
        };
        let heads = w.stats.total_heads() as usize;
        assert_eq!(at(DAY_START).1, 0, "nobody works before dawn");
        let longest = (480..540).map(|m| at(m as f32).2).max().unwrap();
        assert!(longest >= 5, "the morning rush queues for the elevators, longest queue {longest}");
        assert!(at(10.5 * 60.0).1 * 10 > heads * 9, "by mid-morning nearly everyone is at work");
        assert!(at(12.5 * 60.0).1 * 10 < heads * 7, "many are out at lunch");
        assert_eq!(at(DAY_END).0, 0, "everybody goes home");
        assert_eq!(w.tick, before);
    }
}
