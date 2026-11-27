#![no_main]
//! Fuzzes the text Whip reads back out of memory: focus memories
//! (`parse_focus_text`) and `/prefer` / `/remember` directives.
//!
//! - `parse_focus_text` never panics on arbitrary text, and a parsed event
//!   writes back (`focus_text`) to the text it came from whenever that text
//!   was itself canonical.
//! - `focus_text` of any event always parses back to the same pid, and to
//!   the name and id with `|` and control characters replaced.
//! - `Directive::parse` returns trimmed, non-empty text of a remembered kind.

use std::time::UNIX_EPOCH;

use arbitrary::Arbitrary;
use libfuzzer_sys::fuzz_target;
use whip_core::memory::{focus_text, parse_focus_text, Directive, MemoryKind};
use whip_core::FocusEvent;

#[derive(Arbitrary, Debug)]
struct Input {
    raw: String,
    name: String,
    id: Option<String>,
    pid: u32,
}

fn sanitized(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '|' => '/',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect()
}

fuzz_target!(|input: Input| {
    if let Ok(event) = parse_focus_text(&input.raw, UNIX_EPOCH) {
        let canonical = focus_text(&event);
        if canonical == input.raw {
            assert_eq!(parse_focus_text(&canonical, UNIX_EPOCH), Ok(event));
        }
    }

    let event = FocusEvent::new(input.name.as_str(), input.id.as_deref(), input.pid, UNIX_EPOCH);
    let back = parse_focus_text(&focus_text(&event), UNIX_EPOCH).expect("focus_text always parses");
    assert_eq!(back.pid, input.pid);
    assert_eq!(back.app_name, sanitized(&input.name));
    let id = input.id.as_deref().map(sanitized).filter(|id| id != "unknown");
    assert_eq!(back.app_id, id);

    if let Some(directive) = Directive::parse(&input.raw) {
        assert!(matches!(directive.kind, MemoryKind::Preference | MemoryKind::Fact));
        assert!(!directive.text.is_empty());
        assert_eq!(directive.text, directive.text.trim());
    }
});
