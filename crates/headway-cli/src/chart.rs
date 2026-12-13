//! A time-distance graph drawn with text.
//!
//! Stations run left to right, spaced by running time. Time runs down the
//! page. Each row shows where trains were planned to be (`.`) and where they
//! actually were (a letter per unit). A letter below its dots is a late train.
//! This is the terminal cousin of the graph the game will draw with egui.

use headway_sim::prelude::*;

const WIDTH: usize = 64;
const MAX_ROWS: u32 = 60;

pub struct Chart {
    line: LineId,
    rows: Vec<(Time, Vec<TrainView>)>,
}

/// Runs the simulation through the window, noting train positions at each row.
pub fn record(sim: &mut Simulation, line: LineId, from: Time, to: Time) -> Chart {
    // One row per minute, or fewer rows for long windows.
    let minutes = (to - from).as_secs() / 60;
    let step = Duration::mins(minutes.div_ceil(MAX_ROWS).max(1));

    let mut rows = Vec::new();
    let mut time = from;
    while time <= to {
        sim.run_until(time);
        rows.push((time, sim.positions()));
        time += step;
    }
    Chart { line, rows }
}

impl Chart {
    pub fn print(&self, sim: &Simulation) {
        let net = sim.network();
        let line = net.line(self.line);
        let columns = station_columns(net, line);
        let column_of = |s: StationId| {
            columns
                .iter()
                .find(|(id, _)| *id == s)
                .map(|&(_, c)| c as f32)
        };
        let x_between = |a: StationId, b: StationId, progress: f32| {
            Some(column_of(a)? + (column_of(b)? - column_of(a)?) * progress)
        };

        let title = format!("Time-distance graph, {} line", line.name);
        println!("{title}");
        println!("{}", "-".repeat(title.len()));
        println!("  `.` = where the timetable says a train should be, letter = where it is");
        println!();

        // Station codes across the top.
        let mut header = vec![' '; WIDTH + 4];
        for &(station, col) in &columns {
            let code = &net.station(station).code;
            let start = col.saturating_sub(1).min(WIDTH + 4 - code.len());
            for (i, ch) in code.chars().enumerate() {
                header[start + i] = ch;
            }
        }
        println!("        {}", header.iter().collect::<String>());

        let mut units_seen: Vec<TrainId> = Vec::new();
        for (time, trains) in &self.rows {
            let mut cells = vec![' '; WIDTH + 1];
            for &(_, col) in &columns {
                cells[col] = '|';
            }
            // Planned positions first, so actual trains draw on top.
            for (_, run) in sim.timetable().runs() {
                if let Some(x) = planned_x(run, *time, &x_between) {
                    cells[x.round() as usize] = '.';
                }
            }
            for view in trains {
                let x = match view.location {
                    Location::Station(s) => column_of(s),
                    Location::Section { from, to, progress } => x_between(from, to, progress),
                    Location::Depot => None,
                };
                if let Some(x) = x {
                    cells[x.round() as usize] = unit_letter(view.train);
                    if !units_seen.contains(&view.train) {
                        units_seen.push(view.train);
                    }
                }
            }
            println!("  {time}  {}", cells.iter().collect::<String>());
        }

        println!();
        println!("  Units:");
        units_seen.sort();
        for train in units_seen {
            let runs: Vec<&str> = sim
                .unit_runs(train)
                .iter()
                .map(|&r| sim.timetable().run(r))
                .filter(|r| r.first().depart <= self.rows.last().map_or(Time::MIDNIGHT, |r| r.0))
                .filter(|r| r.last().arrive >= self.rows.first().map_or(Time::MIDNIGHT, |r| r.0))
                .map(|r| r.name.as_str())
                .collect();
            println!("    {}  {}", unit_letter(train), runs.join(", "));
        }
        println!();
    }
}

/// Each station's column, spaced in proportion to running time.
fn station_columns(net: &Network, line: &Line) -> Vec<(StationId, usize)> {
    let mut distance = vec![0u32];
    for pair in line.stations.windows(2) {
        let section = net
            .section_between(pair[0], pair[1])
            .expect("lines have track");
        distance.push(distance.last().unwrap() + net.section(section).run_time.as_secs());
    }
    let total = *distance.last().unwrap() as f32;
    line.stations
        .iter()
        .zip(distance)
        .map(|(&station, d)| (station, (d as f32 / total * WIDTH as f32).round() as usize))
        .collect()
}

/// Where the timetable puts `run` at `time`, as a column.
fn planned_x(
    run: &Run,
    time: Time,
    x_between: &impl Fn(StationId, StationId, f32) -> Option<f32>,
) -> Option<f32> {
    for (i, stop) in run.stops.iter().enumerate() {
        if stop.arrive <= time && time <= stop.depart {
            return x_between(stop.station, stop.station, 0.0);
        }
        if let Some(next) = run.stops.get(i + 1)
            && stop.depart < time
            && time < next.arrive
        {
            let progress = (time - stop.depart).as_secs() as f32
                / (next.arrive - stop.depart).as_secs() as f32;
            return x_between(stop.station, next.station, progress);
        }
    }
    None
}

/// A, B, C... for units, then a, b, c...
fn unit_letter(train: TrainId) -> char {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    LETTERS[train.0 % LETTERS.len()] as char
}
