//! Turning simulation data into text for the terminal.

use headway_sim::prelude::*;
use headway_sim::report::{IncidentImpact, PUNCTUAL_SECS};

pub fn header(summary: &str) {
    println!("HEADWAY · simulation prototype");
    println!("{summary}");
    println!();
}

pub fn network(network: &Network) {
    section_title("Network");
    for (_, station) in network.stations() {
        let plural = if station.platforms == 1 { "" } else { "s" };
        println!(
            "  {} {:<18} {} platform{plural}",
            station.code, station.name, station.platforms
        );
    }
    println!();
    for (_, section) in network.sections() {
        let track = match section.track {
            Track::Single => "single",
            Track::Double => "double",
        };
        println!(
            "  {} - {}  {track} track, {}",
            network.station(section.a).code,
            network.station(section.b).code,
            section.run_time
        );
    }
    println!();
}

pub fn timetable(network: &Network, timetable: &Timetable) {
    section_title("Timetable");
    for (line_id, line) in network.lines() {
        let runs: Vec<&Run> = timetable
            .runs()
            .map(|(_, r)| r)
            .filter(|r| r.line == line_id)
            .collect();
        let Some(example) = runs.first() else {
            continue;
        };
        let journey = example.last().arrive - example.first().depart;
        let codes: Vec<&str> = line
            .stations
            .iter()
            .map(|&s| network.station(s).code.as_str())
            .collect();
        println!(
            "  {:<8} {} runs, {} ({} end to end)",
            line.name,
            runs.len(),
            codes.join(" - "),
            journey
        );
    }
    println!(
        "  {} units (physical trains) work the day",
        timetable.units().len()
    );
    println!();
}

pub fn conflicts(network: &Network, timetable: &Timetable, conflicts: &[Conflict]) {
    section_title("Conflict check");
    if conflicts.is_empty() {
        println!("  No conflicts. On a day with no incidents every train runs to time.");
    } else {
        println!("  {} conflicts:", conflicts.len());
        for conflict in conflicts {
            println!("  ! {}", conflict.describe(network, timetable));
        }
    }
    println!();
}

/// Prints the day. Without `everything`, only the trouble.
pub fn day_log(sim: &Simulation, everything: bool) {
    section_title(if everything {
        "The day, every event"
    } else {
        "The day, as it went wrong"
    });
    let net = sim.network();
    let tt = sim.timetable();
    let mut printed = 0;

    for event in sim.events() {
        let run = &tt.run(event.run).name;
        let line = match &event.kind {
            EventKind::Incident { incident, station } => {
                let i = sim.incident(*incident);
                Some(format!(
                    "{run:<5} {} at {} (+{}) [#{}]",
                    i.kind,
                    net.station(*station).name,
                    i.extra,
                    incident.0
                ))
            }
            EventKind::Held { reason, by_run, .. } => {
                let blocker = &tt.run(*by_run).name;
                Some(match reason {
                    HoldReason::SectionBusy { section } => {
                        let s = net.section(*section);
                        format!(
                            "{run:<5} held: track {}-{} occupied by {blocker}",
                            net.station(s.a).code,
                            net.station(s.b).code
                        )
                    }
                    HoldReason::NoPlatform { station } => {
                        format!(
                            "{run:<5} held: no free platform at {}, {blocker} is there",
                            net.station(*station).name
                        )
                    }
                })
            }
            EventKind::Arrived {
                station,
                late_secs,
                cause,
            } => {
                let at_destination = tt.run(event.run).last().station == *station;
                let late = *late_secs >= PUNCTUAL_SECS && at_destination;
                (everything || late).then(|| {
                    let because = cause
                        .map(|c| format!(", {}", describe_cause(sim, c)))
                        .unwrap_or_default();
                    format!(
                        "{run:<5} arrived {} {}{because}",
                        net.station(*station).name,
                        format_lateness(*late_secs)
                    )
                })
            }
            EventKind::Departed { station, late_secs } => everything.then(|| {
                format!(
                    "{run:<5} left {} {}",
                    net.station(*station).name,
                    format_lateness(*late_secs)
                )
            }),
            EventKind::EnteredService { station } => everything.then(|| {
                format!(
                    "{run:<5} unit out of depot at {}",
                    net.station(*station).name
                )
            }),
            EventKind::LeftService { station } => everything
                .then(|| format!("{run:<5} unit to depot at {}", net.station(*station).name)),
            EventKind::Gridlock { trains } => Some(format!(
                "GRIDLOCK: {} trains are waiting for each other and none can move",
                trains.len()
            )),
        };
        if let Some(line) = line {
            println!("  {:<8}  {line}", event.time.to_string());
            printed += 1;
        }
    }
    if printed == 0 {
        println!("  Nothing went wrong today.");
    }
    println!();
}

pub fn report(sim: &Simulation, report: &DayReport) {
    let tt = sim.timetable();
    section_title("End of day report");
    println!(
        "  Punctuality   {:.1}%  ({} of {} runs reached their destination less than 3 min late)",
        report.punctuality_percent(),
        report.punctual(),
        report.runs.len()
    );
    println!(
        "  Completed     {} of {} runs",
        report.completed(),
        report.runs.len()
    );
    println!(
        "  Lateness      {:.0} min in total at destinations",
        report.total_late_minutes()
    );
    println!("  Incidents     {}", report.impacts.len());

    let worst = report.worst_runs(5);
    if !worst.is_empty() {
        println!();
        println!("  Latest runs:");
        for r in worst {
            let run = tt.run(r.run);
            let final_late = r
                .final_late_secs
                .map_or("did not finish".to_string(), format_lateness);
            println!(
                "    {:<5} {} {} to {}: worst {}, at destination {}",
                run.name,
                run.first().depart,
                sim.network().station(run.first().station).code,
                sim.network().station(run.last().station).code,
                format_lateness(r.worst_late_secs),
                final_late
            );
        }
    }

    println!();
    section_title("Delay replay");
    if report.impacts.is_empty() {
        println!("  No incidents today.");
    }
    for impact in &report.impacts {
        print_impact(sim, impact);
    }
    if !report.congestion.is_empty() {
        println!("  Delays with no incident behind them (look for timetable conflicts):");
        for (run, late) in &report.congestion {
            println!("    {:<5} {}", tt.run(*run).name, format_lateness(*late));
        }
    }
    if let Some(trains) = &report.gridlock {
        println!(
            "  The day ended in gridlock with {} trains stuck.",
            trains.len()
        );
    }
    println!();
}

fn print_impact(sim: &Simulation, impact: &IncidentImpact) {
    let tt = sim.timetable();
    let incident = sim.incident(impact.incident);
    let where_when = impact
        .happened
        .map(|(time, station)| format!("{time} at {}", sim.network().station(station).name))
        .unwrap_or_default();
    println!(
        "  #{} {} on {}, {where_when}, +{}",
        impact.incident.0,
        incident.kind,
        tt.run(incident.run).name,
        incident.extra
    );
    let knock_on: Vec<&(RunId, i64)> = impact
        .affected
        .iter()
        .filter(|(r, _)| *r != incident.run)
        .collect();
    if let Some((_, own)) = impact.affected.iter().find(|(r, _)| *r == incident.run) {
        println!(
            "      {} itself: up to {}",
            tt.run(incident.run).name,
            format_lateness(*own)
        );
    } else {
        println!(
            "      absorbed: {} never ran more than a minute late",
            tt.run(incident.run).name
        );
    }
    for (run, late) in knock_on {
        println!(
            "      -> {:<5} up to {}",
            tt.run(*run).name,
            format_lateness(*late)
        );
    }
}

fn describe_cause(sim: &Simulation, cause: Cause) -> String {
    match cause {
        Cause::Incident(id) => {
            let i = sim.incident(id);
            format!(
                "from #{} {} on {}",
                id.0,
                i.kind,
                sim.timetable().run(i.run).name
            )
        }
        Cause::Congestion => "from congestion".to_string(),
    }
}

fn section_title(title: &str) {
    println!("{title}");
    println!("{}", "-".repeat(title.chars().count()));
}
