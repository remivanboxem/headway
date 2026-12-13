//! Ready-made networks to play with until world generation exists.

use crate::network::{Network, Point, Track};
use crate::rules::OperatingRules;
use crate::time::{Duration, Time};
use crate::timetable::{Pattern, Timetable};

pub struct Scenario {
    pub network: Network,
    pub timetable: Timetable,
}

/// The Valley: a small fictional regional network.
///
/// ```text
///                                      Hillcrest (2)
///                                    /single 7 min  \ single 6.5 min
/// Port Ellis (3) == Millbrook (2) == Ashford Jn (3)   Kestrel Bay (2)
///     double 6 min     double 5.5 min \
///                                       single 8 min
///                                        \
///                                         Thornby (1)
/// ```
///
/// Two lines share the double track from Port Ellis to Ashford Junction:
///
/// - **Coast line**, Port Ellis to Kestrel Bay, every 30 minutes each way.
///   Beyond Ashford it is single track, so trains in opposite directions are
///   timed to pass each other at Hillcrest.
/// - **Thornby branch**, Port Ellis to Thornby, every hour each way.
///
/// `margin_percent` is the recovery margin added to running times, the main
/// knob for trading speed against reliability.
pub fn valley(margin_percent: u32, rules: &OperatingRules) -> Scenario {
    let mut net = Network::new();
    // Positions are in kilometres, roughly matching the running times.
    let port_ellis = net.add_station_at("Port Ellis", "PEL", 3, Point::new(0.0, 0.0));
    let millbrook = net.add_station_at("Millbrook", "MIL", 2, Point::new(8.0, 1.5));
    let ashford = net.add_station_at("Ashford Junction", "ASH", 3, Point::new(15.0, 0.5));
    let hillcrest = net.add_station_at("Hillcrest", "HIL", 2, Point::new(21.0, 5.0));
    let kestrel = net.add_station_at("Kestrel Bay", "KES", 2, Point::new(28.0, 3.5));
    let thornby = net.add_station_at("Thornby", "THO", 1, Point::new(22.0, -5.0));

    net.add_section(port_ellis, millbrook, Track::Double, Duration::mins(6));
    net.add_section(millbrook, ashford, Track::Double, Duration::min_sec(5, 30));
    net.add_section(ashford, hillcrest, Track::Single, Duration::mins(7));
    let hill_kes = net.add_section(hillcrest, kestrel, Track::Single, Duration::min_sec(6, 30));
    net.add_section(ashford, thornby, Track::Single, Duration::mins(8));

    let coast = net
        .add_line(
            "Coast",
            &[port_ellis, millbrook, ashford, hillcrest, kestrel],
        )
        .expect("the coast line has track");
    let branch = net
        .add_line("Thornby", &[port_ellis, millbrook, ashford, thornby])
        .expect("the branch has track");

    let base = Pattern {
        line: coast,
        reverse: false,
        first: Time::hm(6, 0),
        last: Time::hm(21, 30),
        every: Duration::mins(30),
        dwell: Duration::mins(1),
        margin_percent,
        prefix: "C".to_string(),
        first_number: 101,
    };

    let mut timetable = Timetable::new();
    let coast_down = timetable.add_pattern(&net, &base);

    // Time the up trains so they reach Hillcrest at the same moment as the
    // down trains: that is where they can pass on the single track.
    let meet = timetable.run(coast_down[0]).stops[3].arrive;
    let kes_to_hill = net
        .section(hill_kes)
        .run_time
        .padded_to_minute(margin_percent);
    let up_first = Time::from_secs(meet.secs() - kes_to_hill.as_secs());
    timetable.add_pattern(
        &net,
        &Pattern {
            reverse: true,
            first: up_first,
            prefix: "C".into(),
            first_number: 201,
            ..base.clone()
        },
    );

    // The branch leaves Port Ellis at quarter past, between two coast trains.
    let branch_down = timetable.add_pattern(
        &net,
        &Pattern {
            line: branch,
            first: Time::hm(6, 15),
            last: Time::hm(21, 15),
            every: Duration::mins(60),
            prefix: "B".into(),
            first_number: 301,
            ..base.clone()
        },
    );

    // One unit shuttles up and down the branch: it leaves Thornby again
    // after the shortest possible turnaround.
    let at_thornby = timetable.run(branch_down[0]).last().arrive;
    let branch_up_first = at_thornby + rules.min_turnaround;
    timetable.add_pattern(
        &net,
        &Pattern {
            line: branch,
            reverse: true,
            first: branch_up_first,
            last: Time::hm(22, 0),
            every: Duration::mins(60),
            prefix: "B".into(),
            first_number: 401,
            ..base
        },
    );

    timetable.link_turnarounds(rules);
    Scenario {
        network: net,
        timetable,
    }
}
