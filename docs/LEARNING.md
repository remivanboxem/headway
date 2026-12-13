# Learning Rust through Headway

This is a reading order for the code, with the Rust ideas each file shows.
Read the files in this order; each one only uses things from the ones before.

Run `cargo doc --open` to browse the same code as documentation.

## 1. `crates/headway-sim/src/time.rs`: types that stop mistakes

`Time` (a clock time) and `Duration` (a length of time) are both just a
`u32` of seconds inside. They are separate types so the compiler refuses
`time + time`, which would be meaningless.

Rust ideas:

- **Newtypes**: `pub struct Time(u32);` wraps a value in its own type at zero cost.
- **`#[derive(...)]`**: asks the compiler to write `Clone`, `Copy`, `PartialEq`,
  `Ord` and friends for you.
- **Operator traits**: `impl Add<Duration> for Time` is what makes `time + duration` work.
- **`Display`**: `impl fmt::Display` decides what `println!("{time}")` prints.
- **`Option`**: `Time::parse` returns `Option<Time>`; `?` inside it returns
  `None` early as soon as anything fails to parse.
- **Unit tests** live in a `#[cfg(test)] mod tests` at the bottom of the file.

## 2. `network.rs`: ids instead of references

Stations and sections live in `Vec`s inside `Network`, and everything else
refers to them by index (`StationId(3)`). Beginners often try to store
`&Station` references in other structs and fight the borrow checker. Ids
avoid that, and they also save and load easily and suit Bevy later.

Rust ideas:

- **Enums** for closed choices: `Track::Single | Track::Double`.
- **`Result` and custom errors**: `add_line` returns `Result<LineId, NetworkError>`.
- **Iterators**: `stations()` returns `impl Iterator`, built with
  `.iter().enumerate().map(...)`.
- **`windows(2)`**: walks a slice in overlapping pairs, perfect for
  "each station and the next one".

## 3. `rules.rs` and `timetable.rs`: plain data and building it

`Pattern` is how a player describes service ("every 30 minutes from 06:00");
`add_pattern` turns it into concrete `Run`s with stop times.
`link_turnarounds` chains runs into physical trains.

Rust ideas:

- **Struct update syntax**: `Pattern { reverse: true, ..base.clone() }` copies
  every other field (used in `scenario.rs`).
- **`impl Default`**: sensible starting values for `OperatingRules`.
- **Closures** in `filter` and `min_by_key`.
- **Ownership**: `add_pattern(&mut self, network: &Network, ...)` borrows the
  network to read and the timetable to change.

## 4. `conflicts.rs`: an algorithm on plain data

Each run occupies sections and platforms for intervals of time. Two
occupations clash if they overlap. Platforms use a sweep: sort every start
and end by time and count how many trains are present.

Rust ideas:

- **Enums with data**: `Conflict::Section { section, first, second, at }`.
- **`match` with patterns**, including `Conflict::Section { at, .. }` to pick one field.
- **Tuple sorting**: `sort_by_key(|&(time, is_start, run)| (time, is_start, run))`
  sorts by time first, then puts ends before starts.

## 5. `rng.rs` and `incidents.rs`: determinism

The day's incidents are rolled from a seed up front, then the simulation
just applies them. Same seed, same day: great for bug reports and for tests.

## 6. `sim.rs`: the heart

`Simulation` owns everything. `step()` moves the clock one second and lets
each train try to act. A train is always in one `State`: in the depot, at a
station, running on a section, or finished. Read `update_train`, then the
three `try_...` functions it calls.

Rust ideas:

- **State machines with enums**: each `State` variant carries exactly the
  data that state needs, so you cannot read `arrives_at` from a train that
  is standing still.
- **`let ... else`**: `let Some(x) = ... else { return ... };` unwraps or leaves early.
- **`if let ... &&` chains** (new in Rust 2024) in `try_depart`.
- **Borrowing one field at a time**: notice how functions take a `TrainId`
  and look the train up when needed instead of holding `&mut Train` across
  calls to other methods; that is the usual way around "cannot borrow
  `self` as mutable more than once".

## 7. `report.rs`: deriving results from events

The report reads only `sim.events()`. Because every number comes from the
event log, the report can never disagree with what happened.

Rust ideas: `BTreeMap` (a sorted map), `entry(...).or_insert(...)`,
`filter_map`, `std::cmp::Reverse` to sort high to low.

## 8. The terminal program: `crates/headway-cli`

- `main.rs` parses arguments by hand with `std::env::args()` and returns an
  `ExitCode`. Real projects often use the `clap` crate instead.
- `print.rs` formats everything.
- `chart.rs` draws the time-distance graph by pausing the simulation at
  each row with `run_until` and asking where every train is.

## 9. The game window: `crates/headway-app`

Read `lib.rs` first: it splits the app into three Bevy plugins.

- `clock.rs` and `game.rs` are plain Rust with a `#[derive(Resource)]` on
  top. Resources are Bevy's global singletons; systems ask for them with
  `Res<T>` (read) or `ResMut<T>` (write).
- `map_layout.rs` and `graph.rs` hold all the maths as plain functions.
  The Bevy and egui code calls them, and the tests call them too.
- `map.rs` is the Bevy side. `spawn_stations` runs once at `Startup`;
  `draw_track`, `sync_trains` and `fit_camera` run every frame in `Update`.
  `sync_trains` is a common Bevy pattern: compare what the entities show
  with what the data says, then spawn, update or despawn to match.
- `ui.rs` is the egui side. egui is *immediate mode*: the whole interface
  is described again every frame, so there is no widget state to keep in
  sync with the game.

Rust and Bevy ideas: systems are ordinary functions whose parameters say
what they need (`Query`, `Res`, `Commands`), `Single<...>` for exactly one
matching entity, `children![...]` to spawn an entity with children, and
explicit `use` lines to settle a name clash between two `*` imports (both
Bevy and `headway_sim` have a `Time`).

## Tests worth reading

`crates/headway-sim/tests/day.rs` checks behaviour of a whole day:

- a conflict-free timetable with no incidents runs perfectly;
- a door fault before single track makes the opposite train late too;
- more margin means less lateness;
- the same seed gives exactly the same day;
- two trains facing each other on single track gridlock, and the checker
  warns about it first.

`crates/headway-app/tests/headless.rs` builds a real Bevy `App` with
`MinimalPlugins` (no window) and steps it frame by frame with a fake clock,
to check that speed, pause and the end of the day work.

## Exercises

Small changes that each touch one idea:

1. Add a `--punctual <MINUTES>` option to change the 3 minute threshold.
2. Give the Coast line a 15 minute frequency in `scenario.rs`, run
   `cargo run -- --check` and read the conflicts. Then add platforms or a
   passing loop until it is clean.
3. Add an incident kind, such as `Trespasser`, that stops a train for a long time.
4. Better signalling: let a double-track section hold two trains per
   direction (`Simulation::section_blocker`) and see how much tighter the
   timetable can get.
