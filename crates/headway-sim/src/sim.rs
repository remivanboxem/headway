//! The running railway.
//!
//! [`Simulation`] owns the network, the timetable and the day's incidents,
//! and moves every train forward one second at a time with [`Simulation::step`].
//! A game front end calls `step` as often as its speed setting asks; the
//! terminal program just runs the whole day.
//!
//! # How delays spread
//!
//! Trains need resources: a platform while standing at a station, and a
//! section of track while running. When a train cannot get the resource it
//! needs, it is *held* and waits. If it was due to move, it becomes late,
//! and it keeps holding whatever it already had, which can hold up the next
//! train, and so on.
//!
//! Every train carries a [`Cause`] for its current delay. An incident sets
//! it. A train held by a late train inherits that train's cause. That chain
//! is what lets the end-of-day replay say "this door fault made six trains
//! late".

use crate::incidents::{Incident, IncidentId};
use crate::network::{Direction, Network, SectionId, StationId, Track};
use crate::rules::OperatingRules;
use crate::time::{Duration, Time};
use crate::timetable::{RunId, Stop, Timetable};

/// Index of a train (a physical unit) in the simulation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TrainId(pub usize);

/// Lateness under this is not counted as a delay.
const LATE_THRESHOLD_SECS: i64 = 60;

/// If no train has moved for this long while some are held, the network is
/// checked for gridlock.
const GRIDLOCK_CHECK_EVERY: u32 = 60;

/// Why a train is running late.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cause {
    /// Traced back to an incident.
    Incident(IncidentId),
    /// Held by a train that was not itself delayed by an incident, which
    /// usually means the timetable has a conflict.
    Congestion,
}

/// What a held train is waiting for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldReason {
    /// Standing at `station`, waiting for the section ahead to clear.
    SectionBusy { section: SectionId },
    /// Waiting outside `station` (or in the depot) for a free platform.
    NoPlatform { station: StationId },
}

#[derive(Clone, Debug, PartialEq)]
pub enum EventKind {
    /// The unit came out of the depot onto a platform.
    EnteredService {
        station: StationId,
    },
    Departed {
        station: StationId,
        late_secs: i64,
    },
    Arrived {
        station: StationId,
        late_secs: i64,
        cause: Option<Cause>,
    },
    /// The unit finished its last run and went to the depot.
    LeftService {
        station: StationId,
    },
    Incident {
        incident: IncidentId,
        station: StationId,
    },
    /// The train started waiting for a resource held by train `by`, which
    /// is working run `by_run`.
    Held {
        reason: HoldReason,
        by: TrainId,
        by_run: RunId,
    },
    /// No train can ever move again. The simulation stops.
    Gridlock {
        trains: Vec<TrainId>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub time: Time,
    pub train: TrainId,
    /// The run the train was working when the event happened.
    pub run: RunId,
    pub kind: EventKind,
}

/// Where a train is right now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Location {
    Depot,
    Station(StationId),
    /// Between two stations; `progress` goes from 0.0 at `from` to 1.0 at `to`.
    Section {
        from: StationId,
        to: StationId,
        progress: f32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrainView {
    pub train: TrainId,
    pub run: RunId,
    pub location: Location,
    /// How late the train is against its next timetabled event.
    pub late_secs: i64,
}

#[derive(Clone, Copy, Debug)]
enum State {
    /// Not out yet.
    Depot,
    /// Standing at a platform. May leave once `ready_at` and the timetabled
    /// departure have both passed.
    AtStation { station: StationId, ready_at: Time },
    /// On a section, heading for `to`. Arrives at `arrives_at` if a
    /// platform is free.
    Running {
        section: SectionId,
        from: StationId,
        to: StationId,
        entered: Time,
        arrives_at: Time,
    },
    /// Done for the day.
    Finished,
}

#[derive(Clone, Debug)]
struct Train {
    /// The runs this unit works, in order.
    runs: Vec<RunId>,
    /// Which of `runs` it is on now.
    run_index: usize,
    /// Index of the last stop it reached (or is about to leave).
    stop_index: usize,
    state: State,
    cause: Option<Cause>,
    held: Option<HoldReason>,
    /// Incident still to happen at the current stop, if any.
    pending: Option<IncidentId>,
    /// Lateness at the last departure or arrival, in seconds.
    last_late_secs: i64,
}

pub struct Simulation {
    network: Network,
    timetable: Timetable,
    rules: OperatingRules,
    incidents: Vec<Incident>,
    trains: Vec<Train>,
    /// Trains standing at each station.
    platforms: Vec<Vec<TrainId>>,
    /// Trains on each section, with their direction.
    sections: Vec<Vec<(TrainId, Direction)>>,
    now: Time,
    last_movement: Time,
    events: Vec<Event>,
    gridlocked: bool,
}

impl Simulation {
    /// Prepares a day. Units come from the timetable's turnaround links.
    pub fn new(
        network: Network,
        timetable: Timetable,
        rules: OperatingRules,
        incidents: Vec<Incident>,
    ) -> Simulation {
        let trains: Vec<Train> = timetable
            .units()
            .into_iter()
            .map(|runs| Train {
                runs,
                run_index: 0,
                stop_index: 0,
                state: State::Depot,
                cause: None,
                held: None,
                pending: None,
                last_late_secs: 0,
            })
            .collect();

        // Start a little before the first train needs to come out.
        let start = trains
            .iter()
            .map(|t| timetable.run(t.runs[0]).first().depart)
            .min()
            .unwrap_or(Time::MIDNIGHT)
            .saturating_sub(rules.origin_prep);

        let mut sim = Simulation {
            platforms: vec![Vec::new(); network.station_count()],
            sections: vec![Vec::new(); network.section_count()],
            network,
            timetable,
            rules,
            incidents,
            trains,
            now: start,
            last_movement: start,
            events: Vec::new(),
            gridlocked: false,
        };
        for index in 0..sim.trains.len() {
            sim.trains[index].pending = sim.incident_at(sim.trains[index].runs[0], 0);
        }
        sim
    }

    // ----- Read access for front ends -------------------------------------

    pub fn now(&self) -> Time {
        self.now
    }

    pub fn network(&self) -> &Network {
        &self.network
    }

    pub fn timetable(&self) -> &Timetable {
        &self.timetable
    }

    pub fn incidents(&self) -> &[Incident] {
        &self.incidents
    }

    pub fn incident(&self, id: IncidentId) -> &Incident {
        &self.incidents[id.0]
    }

    /// Everything that has happened so far, oldest first.
    pub fn events(&self) -> &[Event] {
        &self.events
    }

    pub fn train_count(&self) -> usize {
        self.trains.len()
    }

    /// The runs a unit works during the day.
    pub fn unit_runs(&self, train: TrainId) -> &[RunId] {
        &self.trains[train.0].runs
    }

    /// True once every train is in the depot, or the network has gridlocked.
    pub fn is_finished(&self) -> bool {
        self.gridlocked
            || self
                .trains
                .iter()
                .all(|t| matches!(t.state, State::Finished))
    }

    pub fn is_gridlocked(&self) -> bool {
        self.gridlocked
    }

    /// Where every train in service is, for drawing.
    pub fn positions(&self) -> Vec<TrainView> {
        self.trains
            .iter()
            .enumerate()
            .filter_map(|(index, t)| {
                let location = match t.state {
                    State::Depot | State::Finished => return None,
                    State::AtStation { station, .. } => Location::Station(station),
                    State::Running {
                        from,
                        to,
                        entered,
                        arrives_at,
                        ..
                    } => {
                        let total = (arrives_at - entered).as_secs().max(1) as f32;
                        let done = (self.now - entered).as_secs() as f32;
                        Location::Section {
                            from,
                            to,
                            progress: (done / total).min(1.0),
                        }
                    }
                };
                Some(TrainView {
                    train: TrainId(index),
                    run: t.runs[t.run_index],
                    location,
                    late_secs: self.lateness(t),
                })
            })
            .collect()
    }

    // ----- Running ------------------------------------------------------------

    /// Runs until every train is done, or until `limit` as a safety net.
    pub fn run_to_end(&mut self, limit: Time) {
        while !self.is_finished() && self.now < limit {
            self.step();
        }
    }

    /// Runs until the clock reaches `time` (or the day ends).
    pub fn run_until(&mut self, time: Time) {
        while !self.is_finished() && self.now < time {
            self.step();
        }
    }

    /// Advances the world by one second.
    pub fn step(&mut self) {
        if self.is_finished() {
            return;
        }

        // Let trains act in timetable order, so the train that is due first
        // gets a free section first. Repeat until nobody can move: a train
        // leaving a platform this second can let another one in this second.
        let mut order: Vec<TrainId> = (0..self.trains.len()).map(TrainId).collect();
        order.sort_by_key(|&id| (self.next_due(&self.trains[id.0]), id));
        loop {
            let mut anyone_moved = false;
            for &id in &order {
                if self.update_train(id) {
                    anyone_moved = true;
                    self.last_movement = self.now;
                }
            }
            if !anyone_moved {
                break;
            }
        }

        let idle = (self.now - self.last_movement).as_secs();
        if idle > 0 && idle.is_multiple_of(GRIDLOCK_CHECK_EVERY) {
            self.check_gridlock();
        }

        self.now += Duration::secs(1);
    }

    /// Lets one train do whatever it can. Returns `true` if it moved.
    fn update_train(&mut self, id: TrainId) -> bool {
        match self.trains[id.0].state {
            State::Depot => self.try_enter_service(id),
            State::AtStation { station, ready_at } => self.try_depart(id, station, ready_at),
            State::Running {
                section,
                to,
                arrives_at,
                ..
            } => self.now >= arrives_at && self.try_arrive(id, section, to),
            State::Finished => false,
        }
    }

    fn try_enter_service(&mut self, id: TrainId) -> bool {
        let first = *self.current_stop(id);
        if self.now < first.depart.saturating_sub(self.rules.origin_prep) {
            return false;
        }
        if let Some(blocker) = self.platform_blocker(first.station) {
            self.hold(
                id,
                HoldReason::NoPlatform {
                    station: first.station,
                },
                blocker,
                first.depart,
            );
            return false;
        }
        self.platforms[first.station.0].push(id);
        let train = &mut self.trains[id.0];
        train.held = None;
        train.state = State::AtStation {
            station: first.station,
            ready_at: self.now,
        };
        self.record(
            id,
            EventKind::EnteredService {
                station: first.station,
            },
        );
        true
    }

    fn try_depart(&mut self, id: TrainId, station: StationId, ready_at: Time) -> bool {
        let stop = *self.current_stop(id);
        if self.now < ready_at.max(stop.depart) {
            return false;
        }

        let next_stop = *self
            .next_stop(id)
            .expect("a train at the last stop of a run has already turned around");

        // A stop-lengthening incident happens when the train tries to leave.
        if let Some(incident) = self.trains[id.0].pending
            && !self.incident(incident).kind.slows_running()
        {
            let extra = self.incident(incident).extra;
            let train = &mut self.trains[id.0];
            train.pending = None;
            train.cause = Some(Cause::Incident(incident));
            train.state = State::AtStation {
                station,
                ready_at: self.now + extra,
            };
            self.record(id, EventKind::Incident { incident, station });
            return true;
        }

        let section = self
            .network
            .section_between(station, next_stop.station)
            .expect("runs only use existing track");
        let direction = self.network.section(section).direction_from(station);
        if let Some(blocker) = self.section_blocker(section, direction) {
            self.hold(
                id,
                HoldReason::SectionBusy { section },
                blocker,
                stop.depart,
            );
            return false;
        }

        // Clear to go. Leaving on time wipes out any earlier delay cause.
        let late_secs = self.now.seconds_after(stop.depart);
        if late_secs < LATE_THRESHOLD_SECS {
            self.trains[id.0].cause = None;
        }

        // A signal fault adds time to this journey.
        let mut running = self.network.section(section).run_time;
        if let Some(incident) = self.trains[id.0].pending.take() {
            running = running + self.incident(incident).extra;
            self.trains[id.0].cause = Some(Cause::Incident(incident));
            self.record(id, EventKind::Incident { incident, station });
        }

        self.platforms[station.0].retain(|&t| t != id);
        self.sections[section.0].push((id, direction));

        let train = &mut self.trains[id.0];
        train.held = None;
        train.last_late_secs = late_secs;
        // Trains run to time: an early train eases off and arrives on time.
        train.state = State::Running {
            section,
            from: station,
            to: next_stop.station,
            entered: self.now,
            arrives_at: (self.now + running).max(next_stop.arrive),
        };
        self.record(id, EventKind::Departed { station, late_secs });
        true
    }

    fn try_arrive(&mut self, id: TrainId, section: SectionId, station: StationId) -> bool {
        let stop = *self.next_stop(id).expect("a running train has a next stop");
        if let Some(blocker) = self.platform_blocker(station) {
            self.hold(id, HoldReason::NoPlatform { station }, blocker, stop.arrive);
            return false;
        }

        self.sections[section.0].retain(|&(t, _)| t != id);
        self.platforms[station.0].push(id);

        let late_secs = self.now.seconds_after(stop.arrive);
        let train = &mut self.trains[id.0];
        train.held = None;
        train.last_late_secs = late_secs;
        train.stop_index += 1;
        if late_secs < LATE_THRESHOLD_SECS {
            train.cause = None;
        }
        let cause = train.cause;
        train.state = State::AtStation {
            station,
            ready_at: self.now + self.rules.min_dwell,
        };
        let run = train.runs[train.run_index];
        let stop_index = train.stop_index;
        self.trains[id.0].pending = self.incident_at(run, stop_index);

        self.record(
            id,
            EventKind::Arrived {
                station,
                late_secs,
                cause,
            },
        );
        if self.next_stop(id).is_none() {
            self.finish_run(id, station);
        }
        true
    }

    /// At the end of a run: turn around for the next run, or go to the depot.
    fn finish_run(&mut self, id: TrainId, station: StationId) {
        let train = &self.trains[id.0];
        if train.run_index + 1 < train.runs.len() {
            let next_run = train.runs[train.run_index + 1];
            let pending = self.incident_at(next_run, 0);
            let train = &mut self.trains[id.0];
            train.run_index += 1;
            train.stop_index = 0;
            // A new run starts with a clean slate; if the turnaround runs
            // late, `lateness` will notice.
            train.last_late_secs = 0;
            train.pending = pending;
            train.state = State::AtStation {
                station,
                ready_at: self.now + self.rules.min_turnaround,
            };
        } else {
            self.platforms[station.0].retain(|&t| t != id);
            self.trains[id.0].state = State::Finished;
            self.record(id, EventKind::LeftService { station });
        }
    }

    /// Notes that a train is waiting for `blocker`, and passes the blame on
    /// if the wait is making it late.
    fn hold(&mut self, id: TrainId, reason: HoldReason, blocker: TrainId, due: Time) {
        if self.now >= due {
            // Blame the blocker's own cause. If the blocker is not delayed
            // itself, keep any cause this train already had.
            let train_cause = self.trains[id.0].cause;
            let inherited = self.trains[blocker.0]
                .cause
                .or(train_cause)
                .unwrap_or(Cause::Congestion);
            self.trains[id.0].cause = Some(inherited);
        }
        if self.trains[id.0].held != Some(reason) {
            self.trains[id.0].held = Some(reason);
            let blocker_train = &self.trains[blocker.0];
            let by_run = blocker_train.runs[blocker_train.run_index];
            self.record(
                id,
                EventKind::Held {
                    reason,
                    by: blocker,
                    by_run,
                },
            );
        }
    }

    // ----- Resources ------------------------------------------------------

    /// A train blocking the platforms at `station`, or `None` if one is free.
    fn platform_blocker(&self, station: StationId) -> Option<TrainId> {
        let standing = &self.platforms[station.0];
        if standing.len() < usize::from(self.network.station(station).platforms) {
            None
        } else {
            standing.first().copied()
        }
    }

    /// A train blocking entry to `section` in `direction`, if any.
    fn section_blocker(&self, section: SectionId, direction: Direction) -> Option<TrainId> {
        let single = self.network.section(section).track == Track::Single;
        self.sections[section.0]
            .iter()
            .find(|&&(_, d)| single || d == direction)
            .map(|&(t, _)| t)
    }

    /// Every train currently keeping `id` from moving.
    fn blockers(&self, id: TrainId) -> Vec<TrainId> {
        match self.trains[id.0].held {
            Some(HoldReason::NoPlatform { station }) => self.platforms[station.0].clone(),
            Some(HoldReason::SectionBusy { section }) => {
                let State::AtStation { station, .. } = self.trains[id.0].state else {
                    return Vec::new();
                };
                let direction = self.network.section(section).direction_from(station);
                let single = self.network.section(section).track == Track::Single;
                self.sections[section.0]
                    .iter()
                    .filter(|&&(_, d)| single || d == direction)
                    .map(|&(t, _)| t)
                    .collect()
            }
            None => Vec::new(),
        }
    }

    /// Gridlock: a group of held trains that are each waiting only for other
    /// trains in the same group. Nobody in it can ever move.
    fn check_gridlock(&mut self) {
        let mut stuck: Vec<TrainId> = (0..self.trains.len())
            .map(TrainId)
            .filter(|&id| self.trains[id.0].held.is_some())
            .collect();
        loop {
            let before = stuck.len();
            let snapshot = stuck.clone();
            stuck.retain(|&id| {
                let blockers = self.blockers(id);
                !blockers.is_empty() && blockers.iter().all(|b| snapshot.contains(b))
            });
            if stuck.len() == before {
                break;
            }
        }
        if !stuck.is_empty() {
            self.gridlocked = true;
            self.record(stuck[0], EventKind::Gridlock { trains: stuck });
        }
    }

    // ----- Small helpers --------------------------------------------------

    fn current_stop(&self, id: TrainId) -> &Stop {
        let t = &self.trains[id.0];
        &self.timetable.run(t.runs[t.run_index]).stops[t.stop_index]
    }

    fn next_stop(&self, id: TrainId) -> Option<&Stop> {
        let t = &self.trains[id.0];
        self.timetable
            .run(t.runs[t.run_index])
            .stops
            .get(t.stop_index + 1)
    }

    /// The next timetabled moment this train is working towards.
    fn next_due(&self, t: &Train) -> Time {
        let run = self.timetable.run(t.runs[t.run_index]);
        match t.state {
            State::Running { .. } => run.stops[t.stop_index + 1].arrive,
            _ => run.stops[t.stop_index].depart,
        }
    }

    /// How late a train is right now: what it was at its last stop, or
    /// more if it is already overdue at the next one.
    fn lateness(&self, t: &Train) -> i64 {
        let overdue = self.now.seconds_after(self.next_due(t));
        overdue.max(t.last_late_secs).max(0)
    }

    fn incident_at(&self, run: RunId, stop: usize) -> Option<IncidentId> {
        self.incidents
            .iter()
            .position(|i| i.run == run && i.stop == stop)
            .map(IncidentId)
    }

    fn record(&mut self, train: TrainId, kind: EventKind) {
        let t = &self.trains[train.0];
        self.events.push(Event {
            time: self.now,
            train,
            run: t.runs[t.run_index],
            kind,
        });
    }
}
