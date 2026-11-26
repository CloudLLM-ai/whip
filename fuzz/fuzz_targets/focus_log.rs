#![no_main]
//! Model-based fuzzing of FocusLog: a sequence of activations is replayed
//! against a plain Vec model with the same rules (collapse repeats, keep the
//! newest `capacity`), and the two must always agree.

use std::time::{Duration, UNIX_EPOCH};

use arbitrary::Arbitrary;
use libfuzzer_sys::fuzz_target;
use whip_core::{FocusEvent, FocusLog};

#[derive(Arbitrary, Debug)]
struct Input {
    capacity: u8,
    activations: Vec<(u8, u16)>, // (app, seconds)
    limit: u8,
}

fuzz_target!(|input: Input| {
    let mut log = FocusLog::new(usize::from(input.capacity));
    let capacity = usize::from(input.capacity).max(1);
    let mut model: Vec<FocusEvent> = Vec::new();

    for &(app, secs) in input.activations.iter().take(512) {
        let id = format!("app{}", app % 8);
        let event = FocusEvent::new(
            id.as_str(),
            Some(id.as_str()),
            u32::from(app % 8),
            UNIX_EPOCH + Duration::from_secs(u64::from(secs)),
        );
        log.record(event.clone());
        match model.last_mut() {
            Some(last) if last.pid == event.pid && last.app_id == event.app_id => *last = event,
            _ => {
                model.push(event);
                if model.len() > capacity {
                    model.remove(0);
                }
            }
        }
        assert!(log.len() <= capacity);
    }

    let limit = usize::from(input.limit);
    let expected: Vec<FocusEvent> = model.iter().rev().take(limit).cloned().collect();
    assert_eq!(log.recent(limit), expected);
    let recent = log.recent(usize::MAX);
    assert!(recent.windows(2).all(|w| w[0].pid != w[1].pid), "adjacent repeats were not collapsed");
});
