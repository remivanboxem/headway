# Headway

A game where you run the railway, not the train. You plan lines, write the
timetable, schedule works and keep the network running when things go wrong.

This repository holds the first milestones: the **simulation core**, a
**terminal program** that runs one day on a small sample network, and a
**game window** that shows the same day live on a map and a time-distance
graph.

![The game window at 09:30 on seed 1: two late trains in red on the single track, and the time-distance graph below](docs/screenshot.png)

## Play it

You need a recent stable Rust (1.97.1 or newer, [rustup.rs](https://rustup.rs)).

```sh
cargo run --release -p headway-app
```

The first build compiles Bevy and takes a few minutes; later builds are quick.
On Linux you may need the windowing headers first, for example
`sudo apt install libwayland-dev libxkbcommon-dev` on Debian or Ubuntu.

In the window:

- **Top bar:** the clock, Play/Pause, and speeds from real time up to
  20 simulated minutes per second. Seed, margin and incident rate apply
  when you press **New day**.
- **Map:** stations, single and double track, and a dot per train:
  green on time, amber 1 to 3 minutes late, red 3 minutes or more.
- **Right panel:** punctuality so far, and the latest trouble: incidents,
  trains waiting for track or platforms, and late arrivals.
- **Bottom panel:** the time-distance graph for the Coast line or the
  Thornby branch, from an hour ago to half an hour ahead. Grey is the
  timetable, colour is what actually happened, the blue line is now.

## Run it in the terminal

```sh
cargo run --release                         # one day, seed 1
cargo run --release -- --seed 7             # a different day
cargo run --release -- --seed 7 --margin 0  # same day, no recovery margin
cargo run --release -- --chart 08:30-09:50  # add a time-distance graph
cargo run --release -- --help
cargo test                                  # all tests
```

Things to try:

- **Margin.** `--margin` is the recovery time added to every journey. Run the
  same seed with `--margin 0`, `5` and `20` and compare punctuality against
  journey times. That trade is the heart of the timetable puzzle.
- **Bad days.** `--incidents 15` makes incidents three times as likely.
- **The graph.** `--chart 08:30-09:50` draws where each train should be (`.`)
  and where it actually is (a letter per physical train). A letter lagging
  below its dots is a late train.

## What the output shows

1. The network and the timetable.
2. The **conflict check**: two trains planned on the same single track, or
   more trains than platforms. The sample timetable has none.
3. **The day, as it went wrong**: incidents, trains held waiting for track
   or a platform, and late arrivals, with the incident each delay traces
   back to.
4. The **end of day report**: punctuality (runs reaching their destination
   less than 3 minutes late), total lateness and the latest runs.
5. The **delay replay**: each incident and every train it made late.

## The sample network: the Valley

```text
                                     Hillcrest (2)
                                   /single         \ single
Port Ellis (3) == Millbrook (2) == Ashford Jn (3)    Kestrel Bay (2)
                  double              \
                                       single
                                        \
                                         Thornby (1)
```

Numbers in brackets are platforms. The **Coast line** runs every 30 minutes
each way from Port Ellis to Kestrel Bay, with trains passing each other at
Hillcrest on the single track. The **Thornby branch** runs hourly and shares
the double track to Ashford Junction. Four physical trains work the whole day.

## Layout

```text
crates/
  headway-sim/   the simulation: plain Rust, no engine, no dependencies
  headway-cli/   the terminal program (binary name: headway)
  headway-app/   the game window: Bevy map and egui panels (binary name: headway-game)
docs/
  LEARNING.md    a guided tour of the code for Rust learners
```

The simulation crate knows nothing about screens. The terminal program and
the game window both drive the same crate. A WebAssembly build for browser
playtests is the next step.

## Tests

`cargo test` runs everything, with no window needed:

- `headway-sim`: unit tests per module, plus whole-day tests in `tests/day.rs`.
- `headway-app`: the maths behind the map and graph (`map_layout.rs`,
  `graph.rs`, `clock.rs`), and `tests/headless.rs`, which runs the game's
  simulation inside a real Bevy app without a window.

To check the look, `cargo run -p headway-app -- --screenshot shot.png` jumps
to 09:30, saves the window and quits.

## How the simulation works, briefly

- The clock ticks one second at a time.
- Trains need **resources**: a platform while standing, a section of track
  while moving. Single track holds one train; double track holds one per
  direction.
- A train that cannot get what it needs is **held**, and keeps whatever it
  already has. That is how one late train makes the next one late.
- Each train remembers the **cause** of its delay. Held trains inherit the
  cause from the train in their way, which gives us the delay replay.
- Trains **run to time**: an early train eases off. A late train runs at full
  speed, so the margin in the timetable lets it catch up.
- Physical trains **turn around** at the end of a run and work the next one
  back, so a late arrival can mean a late departure.
- If trains end up waiting for each other in a circle, the day stops in
  **gridlock**. The conflict checker warns about the timetables that cause it.

See [docs/LEARNING.md](docs/LEARNING.md) for a walk through the code.
