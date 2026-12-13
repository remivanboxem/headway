//! `headway`: run one simulated day of the Valley network in the terminal.
//!
//! Try `cargo run -- --help`.

mod chart;
mod print;

use std::process::ExitCode;

use headway_sim::prelude::*;

const END_OF_DAY: Time = Time::hm(26, 0);

const HELP: &str = "\
headway: run one day of the Valley railway and see how delays spread

USAGE:
    headway [OPTIONS]

OPTIONS:
    --seed <N>             Which day to roll. Same seed, same day. [default: 1]
    --margin <PERCENT>     Recovery margin added to running times. [default: 5]
    --incidents <PERCENT>  Chance that a departure has an incident. [default: 5]
    --chart <FROM-TO>      Draw a time-distance graph, e.g. 07:00-09:00
    --line <NAME>          Line for the graph: coast or thornby. [default: coast]
    --log                  Print every departure and arrival, not just the trouble.
    --check                Only check the timetable for conflicts, do not run.
    -h, --help             Show this help.

EXAMPLES:
    headway --seed 7
    headway --seed 7 --margin 0          (same day, tighter timetable)
    headway --seed 7 --chart 07:00-09:00
";

/// Everything the user can set on the command line.
struct Options {
    seed: u64,
    margin: u32,
    incident_percent: f64,
    chart: Option<(Time, Time)>,
    line: String,
    log: bool,
    check_only: bool,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            seed: 1,
            margin: 5,
            incident_percent: 5.0,
            chart: None,
            line: "coast".to_string(),
            log: false,
            check_only: false,
        }
    }
}

/// What the command line asked for: run with options, or show help.
enum Command {
    Run(Options),
    Help,
}

/// A tiny hand-written parser. A real game would use the `clap` crate, but
/// this keeps the project dependency-free and shows how `std::env::args` works.
fn parse_args(args: impl Iterator<Item = String>) -> Result<Command, String> {
    let mut options = Options::default();
    let mut args = args.peekable();

    while let Some(arg) = args.next() {
        // Pulls the value that follows a flag, or explains what is missing.
        let mut value = |name: &str| args.next().ok_or(format!("{name} needs a value"));
        match arg.as_str() {
            "-h" | "--help" => return Ok(Command::Help),
            "--seed" => {
                options.seed = value("--seed")?
                    .parse()
                    .map_err(|_| "--seed must be a whole number")?
            }
            "--margin" => {
                options.margin = value("--margin")?
                    .parse()
                    .map_err(|_| "--margin must be a whole number")?
            }
            "--incidents" => {
                options.incident_percent = value("--incidents")?
                    .parse()
                    .map_err(|_| "--incidents must be a number such as 3 or 2.5")?
            }
            "--chart" => options.chart = Some(parse_window(&value("--chart")?)?),
            "--line" => options.line = value("--line")?,
            "--log" => options.log = true,
            "--check" => options.check_only = true,
            other => return Err(format!("unknown option {other}, try --help")),
        }
    }
    Ok(Command::Run(options))
}

/// Parses `07:00-09:00`.
fn parse_window(text: &str) -> Result<(Time, Time), String> {
    let error = || format!("--chart wants a window like 07:00-09:00, got {text}");
    let (from, to) = text.split_once('-').ok_or_else(error)?;
    let from = Time::parse(from).ok_or_else(error)?;
    let to = Time::parse(to).ok_or_else(error)?;
    if from >= to {
        return Err(error());
    }
    Ok((from, to))
}

fn main() -> ExitCode {
    let options = match parse_args(std::env::args().skip(1)) {
        Ok(Command::Run(options)) => options,
        Ok(Command::Help) => {
            print!("{HELP}");
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            eprintln!("error: {message}");
            return ExitCode::FAILURE;
        }
    };

    let rules = OperatingRules::default();
    let scenario = scenario::valley(options.margin, &rules);

    print::header(&options_summary(&options));
    print::network(&scenario.network);
    print::timetable(&scenario.network, &scenario.timetable);

    let conflicts = find_conflicts(&scenario.network, &scenario.timetable, &rules);
    print::conflicts(&scenario.network, &scenario.timetable, &conflicts);
    if options.check_only {
        return if conflicts.is_empty() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }

    let settings = IncidentSettings {
        chance_per_departure: options.incident_percent / 100.0,
        ..IncidentSettings::default()
    };
    let incidents = roll_incidents(&scenario.timetable, &settings, options.seed);
    let mut sim = Simulation::new(scenario.network, scenario.timetable, rules, incidents);

    // With a chart, pause the day at each row of the graph to note where
    // every train is. Without one, run straight to the end.
    let chart = match (options.chart, sim.network().line_by_name(&options.line)) {
        (Some((from, to)), Some(line)) => Some(chart::record(&mut sim, line, from, to)),
        (Some(_), None) => {
            eprintln!(
                "error: no line called {}, try coast or thornby",
                options.line
            );
            return ExitCode::FAILURE;
        }
        (None, _) => None,
    };
    sim.run_to_end(END_OF_DAY);

    print::day_log(&sim, options.log);
    let report = DayReport::from_simulation(&sim);
    print::report(&sim, &report);
    if let Some(chart) = chart {
        chart.print(&sim);
    }
    ExitCode::SUCCESS
}

fn options_summary(o: &Options) -> String {
    format!(
        "seed {}, {}% recovery margin, {}% chance of an incident per departure",
        o.seed, o.margin, o.incident_percent
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Command, String> {
        parse_args(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn parses_options() {
        let Ok(Command::Run(o)) =
            parse(&["--seed", "7", "--margin", "0", "--chart", "07:00-08:30"])
        else {
            panic!("should parse");
        };
        assert_eq!(o.seed, 7);
        assert_eq!(o.margin, 0);
        assert_eq!(o.chart, Some((Time::hm(7, 0), Time::hm(8, 30))));
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse(&["--seed"]).is_err());
        assert!(parse(&["--seed", "many"]).is_err());
        assert!(parse(&["--chart", "09:00-07:00"]).is_err());
        assert!(parse(&["--wat"]).is_err());
    }
}
