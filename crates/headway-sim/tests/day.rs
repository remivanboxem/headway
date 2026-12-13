//! Whole-day tests: the simulation and the report working together.

use headway_sim::prelude::*;

const END_OF_DAY: Time = Time::hm(26, 0);

fn run_valley(margin: u32, incidents: Vec<Incident>) -> Simulation {
    let rules = OperatingRules::default();
    let scenario = scenario::valley(margin, &rules);
    let mut sim = Simulation::new(scenario.network, scenario.timetable, rules, incidents);
    sim.run_to_end(END_OF_DAY);
    sim
}

#[test]
fn valley_timetable_has_no_conflicts_at_any_margin() {
    let rules = OperatingRules::default();
    for margin in [0, 5, 10, 15, 20, 30] {
        let s = scenario::valley(margin, &rules);
        let conflicts = find_conflicts(&s.network, &s.timetable, &rules);
        let described: Vec<String> = conflicts
            .iter()
            .map(|c| c.describe(&s.network, &s.timetable))
            .collect();
        assert!(conflicts.is_empty(), "margin {margin}%: {described:#?}");
    }
}

#[test]
fn a_conflict_free_day_without_incidents_runs_perfectly() {
    for margin in [0, 10, 25] {
        let sim = run_valley(margin, Vec::new());
        assert!(sim.is_finished() && !sim.is_gridlocked());

        let report = DayReport::from_simulation(&sim);
        assert_eq!(report.completed(), report.runs.len(), "every run completes");
        for result in &report.runs {
            assert_eq!(
                result.final_late_secs,
                Some(0),
                "{} at margin {margin}%",
                sim.timetable().run(result.run).name
            );
        }
        assert!(report.congestion.is_empty());
    }
}

#[test]
fn a_door_fault_on_single_track_spreads_to_other_trains() {
    let rules = OperatingRules::default();
    let timetable = scenario::valley(0, &rules).timetable;
    let c105 = timetable.run_by_name("C105").unwrap();

    // C105 gets stuck for 8 minutes at Ashford Junction (stop 2), just
    // before the single track to Hillcrest.
    let door_fault = Incident {
        run: c105,
        stop: 2,
        kind: IncidentKind::DoorFault,
        extra: Duration::mins(8),
    };
    let sim = run_valley(0, vec![door_fault]);
    let report = DayReport::from_simulation(&sim);

    let impact = &report.impacts[0];
    assert_eq!(impact.affected[0].0, c105, "the train itself comes first");
    assert!(impact.affected[0].1 >= 8 * 60);
    assert!(
        impact.affected.len() >= 2,
        "the train coming the other way waits at Hillcrest, so the delay spreads: {:?}",
        impact.affected
    );
}

#[test]
fn margin_soaks_up_delay() {
    // Same incidents, more recovery margin: the train recovers some time.
    let rules = OperatingRules::default();
    let late_at_destination = |margin: u32| {
        let timetable = scenario::valley(margin, &rules).timetable;
        let c110 = timetable.run_by_name("C110").unwrap();
        let fault = Incident {
            run: c110,
            stop: 0,
            kind: IncidentKind::LateCrew,
            extra: Duration::mins(3),
        };
        let sim = run_valley(margin, vec![fault]);
        let report = DayReport::from_simulation(&sim);
        report.runs[c110.0].final_late_secs.unwrap()
    };
    assert!(late_at_destination(25) < late_at_destination(0));
}

#[test]
fn same_seed_same_day() {
    let rules = OperatingRules::default();
    let day = |seed| {
        let s = scenario::valley(10, &rules);
        let incidents = roll_incidents(&s.timetable, &IncidentSettings::default(), seed);
        let mut sim = Simulation::new(s.network, s.timetable, rules, incidents);
        sim.run_to_end(END_OF_DAY);
        sim.events().to_vec()
    };
    assert_eq!(day(7), day(7));
    assert_ne!(day(7), day(8));
}

#[test]
fn busy_days_finish_without_gridlock() {
    let rules = OperatingRules::default();
    let settings = IncidentSettings {
        chance_per_departure: 0.15,
        ..IncidentSettings::default()
    };
    for seed in 0..30 {
        let s = scenario::valley(10, &rules);
        let incidents = roll_incidents(&s.timetable, &settings, seed);
        let mut sim = Simulation::new(s.network, s.timetable, rules, incidents);
        sim.run_to_end(END_OF_DAY);
        assert!(
            sim.is_finished(),
            "seed {seed} did not finish by the end of the day"
        );
        assert!(!sim.is_gridlocked(), "seed {seed} gridlocked");
    }
}

#[test]
fn head_on_trains_on_single_track_gridlock() {
    // X and Y each have one platform and one train, and each train wants to
    // go to the other station over the same single track. The first one in
    // reaches Y and finds the other train still on the only platform.
    let mut net = Network::new();
    let x = net.add_station("X", "X", 1);
    let y = net.add_station("Y", "Y", 1);
    net.add_section(x, y, Track::Single, Duration::mins(10));
    let line = net.add_line("XY", &[x, y]).unwrap();

    let t = Time::hm;
    let mut tt = Timetable::new();
    let stop = |station, time| Stop {
        station,
        arrive: time,
        depart: time,
    };
    tt.add_run("D1", line, vec![stop(x, t(7, 0)), stop(y, t(7, 10))]);
    tt.add_run("U1", line, vec![stop(y, t(7, 0)), stop(x, t(7, 10))]);

    let rules = OperatingRules::default();
    assert!(
        !find_conflicts(&net, &tt, &rules).is_empty(),
        "the checker sees it coming"
    );

    let mut sim = Simulation::new(net, tt, rules, Vec::new());
    sim.run_to_end(END_OF_DAY);
    assert!(sim.is_gridlocked());
    let report = DayReport::from_simulation(&sim);
    assert_eq!(report.gridlock.as_ref().map(Vec::len), Some(2));
}

#[test]
fn a_late_train_shows_as_late_while_running() {
    let rules = OperatingRules::default();
    let timetable = scenario::valley(0, &rules).timetable;
    let c105 = timetable.run_by_name("C105").unwrap();
    let late_start = Incident {
        run: c105,
        stop: 0,
        kind: IncidentKind::LateCrew,
        extra: Duration::mins(5),
    };

    let s = scenario::valley(0, &rules);
    let mut sim = Simulation::new(s.network, s.timetable, rules, vec![late_start]);
    // C105 is timetabled to leave Port Ellis at 08:00; two minutes after its
    // late departure it is on the move, and should show as about 5 min late.
    sim.run_until(Time::hm(8, 7));
    let view = sim.positions().into_iter().find(|v| v.run == c105).unwrap();
    assert!(matches!(view.location, Location::Section { .. }));
    assert!(view.late_secs >= 4 * 60, "shows {} s late", view.late_secs);
}
