#![no_main]
//! Fuzzes the prompt envelope: whatever app names, ids and request text come
//! in, the output has exactly one of each section tag, one line per focus
//! entry, and no raw markup outside the tags.

use std::time::{Duration, UNIX_EPOCH};

use arbitrary::Arbitrary;
use libfuzzer_sys::fuzz_target;
use whip_core::{prompt, FocusEvent, Platform};

#[derive(Arbitrary, Debug)]
struct Entry {
    name: String,
    id: Option<String>,
    pid: u32,
    secs: u32,
}

#[derive(Arbitrary, Debug)]
struct Input {
    request: String,
    entries: Vec<Entry>,
    now_secs: u32,
    platform: u8,
}

const TAGS: [&str; 6] = [
    "<whip_context ",
    "</whip_context>",
    "<focus_history ",
    "</focus_history>",
    "<user_request>",
    "</user_request>",
];

fuzz_target!(|input: Input| {
    let history: Vec<FocusEvent> = input
        .entries
        .iter()
        .take(64)
        .map(|e| {
            FocusEvent::new(
                e.name.as_str(),
                e.id.as_deref(),
                e.pid,
                UNIX_EPOCH + Duration::from_secs(u64::from(e.secs)),
            )
        })
        .collect();
    let platform = match input.platform % 3 {
        0 => Platform::MacOs,
        1 => Platform::Windows,
        _ => Platform::Linux,
    };
    let now = UNIX_EPOCH + Duration::from_secs(u64::from(input.now_secs));
    let out = prompt::render(&input.request, &history, now, platform);

    for tag in TAGS {
        assert_eq!(out.matches(tag).count(), 1, "tag {tag} not unique in {out:?}");
    }
    let lines: Vec<&str> = out.lines().collect();
    let start = lines.iter().position(|l| l.starts_with("<focus_history ")).expect("open tag");
    let end = lines.iter().position(|l| *l == "</focus_history>").expect("close tag");
    assert_eq!(end - start - 1, history.len(), "one line per focus entry");
    for (i, line) in lines[start + 1..end].iter().enumerate() {
        assert!(line.starts_with(&format!("{}. ", i + 1)));
        assert!(!line.contains('<') && !line.contains('>'), "raw markup in {line:?}");
    }
    let body = out.split("<user_request>\n").nth(1).expect("request section");
    let body = body.strip_suffix("\n</user_request>").expect("request close");
    assert!(!body.contains('<') && !body.contains('>'), "raw markup in request {body:?}");
});
