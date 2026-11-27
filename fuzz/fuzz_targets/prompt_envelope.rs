#![no_main]
//! Fuzzes the prompt envelope: whatever app names, ids, memory text and
//! request text come in, the output has exactly one of each section tag, one
//! line per focus entry and per memory, no memory longer than the cap, and no
//! raw markup outside the tags.

use std::time::{Duration, UNIX_EPOCH};

use arbitrary::Arbitrary;
use libfuzzer_sys::fuzz_target;
use whip_core::memory::{MemoryEntry, MemoryKind};
use whip_core::{prompt, FocusEvent, Platform};

#[derive(Arbitrary, Debug)]
struct Entry {
    name: String,
    id: Option<String>,
    pid: u32,
    secs: u32,
}

#[derive(Arbitrary, Debug)]
struct Remembered {
    kind: u8,
    text: String,
    secs: u32,
}

#[derive(Arbitrary, Debug)]
struct Input {
    request: String,
    entries: Vec<Entry>,
    memories: Vec<Remembered>,
    now_secs: u32,
    platform: u8,
}

const TAGS: [&str; 8] = [
    "<whip_context ",
    "</whip_context>",
    "<focus_history ",
    "</focus_history>",
    "<memories ",
    "</memories>",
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
    let memories: Vec<MemoryEntry> = input
        .memories
        .iter()
        .take(32)
        .map(|m| {
            let kind = MemoryKind::ALL[usize::from(m.kind) % MemoryKind::ALL.len()];
            MemoryEntry::new(kind, m.text.as_str(), UNIX_EPOCH + Duration::from_secs(u64::from(m.secs)))
        })
        .collect();
    let platform = match input.platform % 3 {
        0 => Platform::MacOs,
        1 => Platform::Windows,
        _ => Platform::Linux,
    };
    let now = UNIX_EPOCH + Duration::from_secs(u64::from(input.now_secs));
    let out = prompt::render(&input.request, &history, &memories, now, platform);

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
    let start = lines.iter().position(|l| l.starts_with("<memories ")).expect("open tag");
    let end = lines.iter().position(|l| *l == "</memories>").expect("close tag");
    assert_eq!(end - start - 1, memories.len(), "one line per memory");
    for (i, line) in lines[start + 1..end].iter().enumerate() {
        assert!(line.starts_with(&format!("{}. kind={} | at=", i + 1, memories[i].kind)));
        assert!(!line.contains('<') && !line.contains('>'), "raw markup in {line:?}");
        let text = line.splitn(4, " | ").nth(3).expect("memory text");
        // Escaping can grow the text (`&` -> `&amp;`); count the unescaped form.
        let unescaped = text.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&");
        assert!(unescaped.chars().count() <= prompt::MAX_MEMORY_CHARS, "memory over the cap: {line:?}");
    }
    let body = out.split("<user_request>\n").nth(1).expect("request section");
    let body = body.strip_suffix("\n</user_request>").expect("request close");
    assert!(!body.contains('<') && !body.contains('>'), "raw markup in request {body:?}");
});
