//! FocusLog: bounded capacity, collapsing, ordering.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use whip_core::{FocusEvent, FocusLog};

fn at(secs: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(secs)
}

fn names(events: &[FocusEvent]) -> Vec<&str> {
    events.iter().map(|e| e.app_name.as_str()).collect()
}

#[test]
fn focus_log_keeps_only_the_newest_events_up_to_capacity() {
    let mut log = FocusLog::new(3);
    for i in 0..5 {
        log.record(FocusEvent::new(
            format!("App{i}"),
            Some(&format!("com.example.app{i}")),
            100 + i,
            at(u64::from(i)),
        ));
    }
    assert_eq!(log.len(), 3);
    assert_eq!(names(&log.recent(10)), ["App4", "App3", "App2"]);
    assert_eq!(names(&log.recent(1)), ["App4"]);
}

#[test]
fn focus_log_collapses_repeated_activation_of_the_same_app() {
    let mut log = FocusLog::default();
    log.record(FocusEvent::new(
        "Safari",
        Some("com.apple.Safari"),
        1,
        at(0),
    ));
    log.record(FocusEvent::new(
        "Safari",
        Some("com.apple.Safari"),
        1,
        at(10),
    ));
    assert_eq!(log.len(), 1);
    assert_eq!(log.recent(1)[0].at, at(10));
}

#[test]
fn focus_log_keeps_returning_to_an_earlier_app_as_a_new_switch() {
    let mut log = FocusLog::default();
    for (pid, name) in [(1, "Mail"), (2, "Safari"), (1, "Mail")] {
        log.record(FocusEvent::new(name, None, pid, at(u64::from(pid))));
    }
    assert_eq!(names(&log.recent(10)), ["Mail", "Safari", "Mail"]);
}

#[test]
fn focus_log_with_zero_capacity_still_remembers_the_current_app() {
    let mut log = FocusLog::new(0);
    log.record(FocusEvent::new("Mail", None, 1, at(0)));
    log.record(FocusEvent::new("Notes", None, 2, at(1)));
    assert_eq!(log.capacity(), 1);
    assert_eq!(names(&log.recent(10)), ["Notes"]);
}

#[test]
fn focus_log_reports_emptiness_and_default_capacity() {
    let log = FocusLog::default();
    assert!(log.is_empty());
    assert_eq!(log.capacity(), FocusLog::DEFAULT_CAPACITY);
    assert!(log.recent(5).is_empty());
}
