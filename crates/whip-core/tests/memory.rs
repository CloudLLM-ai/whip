//! Memory: kinds and tags, entries, the in-process store, focus text round
//! trips, focus restore and directives.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use whip_core::memory::{
    focus_text, parse_focus_text, restore_focus, CommandOutcome, Directive, FocusTextError,
    InMemory, Memory, MemoryEntry, MemoryError, MemoryKind, ParseMemoryKindError, RecallQuery,
};
use whip_core::FocusEvent;

fn at(secs: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(secs)
}

#[test]
fn memory_kinds_round_trip_through_names_and_tags() {
    for kind in MemoryKind::ALL {
        assert_eq!(kind.as_str().parse::<MemoryKind>(), Ok(kind));
        assert_eq!(MemoryKind::from_tag(kind.tag()), Some(kind));
        assert_eq!(kind.tag(), format!("whip:{kind}"));
    }
    assert_eq!(MemoryKind::from_tag("whip:other"), None);
    assert_eq!(
        "Focus".parse::<MemoryKind>(),
        Err(ParseMemoryKindError("Focus".into()))
    );
}

#[test]
fn memory_errors_explain_themselves() {
    assert_eq!(
        MemoryError::Unavailable("no HOME".into()).to_string(),
        "memory unavailable: no HOME"
    );
    assert_eq!(
        MemoryError::Storage("io".into()).to_string(),
        "memory storage error: io"
    );
}

#[test]
fn command_entries_trim_the_request_and_spell_out_the_outcome() {
    let entry = MemoryEntry::command(
        "  play music \n",
        &CommandOutcome::Failed("no player".into()),
        at(1),
    );
    assert_eq!(entry.text, "play music → failed: no player");
    assert_eq!((entry.kind, entry.at), (MemoryKind::Command, at(1)));
}

#[test]
fn in_memory_recall_ranks_by_shared_words_then_recency() {
    let memory = InMemory::new();
    for (secs, text) in [
        (1, "notes live in ~/notes"),
        (2, "open notes with Obsidian"),
        (3, "printer in the hall"),
        (4, "Notes sync nightly"),
    ] {
        memory
            .remember(&MemoryEntry::fact(text, at(secs)))
            .expect("store");
    }
    let hits = memory
        .recall(&RecallQuery::new("Open my NOTES"))
        .expect("recall");
    let texts: Vec<_> = hits.iter().map(|e| e.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "open notes with Obsidian",
            "Notes sync nightly",
            "notes live in ~/notes"
        ]
    );
    let limited = memory
        .recall(&RecallQuery::new("notes").limit(1))
        .expect("recall");
    assert_eq!(limited[0].text, "Notes sync nightly");
}

#[test]
fn in_memory_recall_filters_kinds_and_returns_recent_for_blank_text() {
    let memory = InMemory::new();
    memory
        .remember(&MemoryEntry::fact("a fact", at(1)))
        .expect("store");
    memory
        .remember(&MemoryEntry::preference("a preference", at(2)))
        .expect("store");
    let prefs = memory
        .recall(&RecallQuery::new("a fact").kinds([MemoryKind::Preference]))
        .expect("recall");
    assert!(prefs.is_empty(), "the fact matches but is the wrong kind");
    let wordless = memory.recall(&RecallQuery::new("a ?")).expect("recall");
    assert_eq!(wordless.len(), 2, "no words means most recent");
    let recent = memory.recall(&RecallQuery::new("  ")).expect("recall");
    assert_eq!(recent.len(), 2);
    assert_eq!(recent[0].text, "a preference");
    let facts = memory
        .recall(&RecallQuery::new("").kinds([MemoryKind::Fact]))
        .expect("recall");
    assert_eq!(facts.len(), 1);
    assert!(memory
        .recall(&RecallQuery::new("zebra"))
        .expect("recall")
        .is_empty());
}

#[test]
fn in_memory_recent_returns_newest_first_per_kind() {
    let memory = InMemory::new();
    assert!(memory.is_empty());
    for secs in 1..=3 {
        memory
            .remember(&MemoryEntry::fact(format!("fact {secs}"), at(secs)))
            .expect("store");
    }
    memory
        .remember(&MemoryEntry::preference("pref", at(9)))
        .expect("store");
    let recent = memory.recent(MemoryKind::Fact, 2).expect("recent");
    let texts: Vec<_> = recent.iter().map(|e| e.text.as_str()).collect();
    assert_eq!(texts, ["fact 3", "fact 2"]);
    assert_eq!(memory.len(), 4);
    assert_eq!(memory.name(), "in-memory");
}

#[test]
fn focus_text_round_trips_and_sanitizes_separators() {
    let event = FocusEvent::new("Safari", Some("com.apple.Safari"), 42, at(5));
    assert_eq!(parse_focus_text(&focus_text(&event), at(5)), Ok(event));

    let hostile = FocusEvent::new("A | id=x | pid=1", Some("b\n|c"), 7, at(5));
    let text = focus_text(&hostile);
    assert_eq!(text, "A / id=x / pid=1 | id=b /c | pid=7");
    let back = parse_focus_text(&text, at(5)).expect("parses");
    assert_eq!(
        (back.app_name.as_str(), back.app_id.as_deref(), back.pid),
        ("A / id=x / pid=1", Some("b /c"), 7)
    );

    let unknown = FocusEvent::new("Term", None, 1, at(0));
    assert_eq!(
        parse_focus_text(&focus_text(&unknown), at(0))
            .expect("parses")
            .app_id,
        None
    );
}

#[test]
fn parse_focus_text_rejects_malformed_text() {
    assert_eq!(
        parse_focus_text("Safari | id=x", at(0)),
        Err(FocusTextError::MissingPid)
    );
    assert_eq!(
        parse_focus_text("Safari | id=x | pid=-1", at(0)),
        Err(FocusTextError::InvalidPid("-1".into()))
    );
    assert_eq!(
        parse_focus_text("Safari | pid=1", at(0)),
        Err(FocusTextError::MissingId)
    );
    assert_eq!(
        FocusTextError::MissingPid.to_string(),
        "focus memory has no pid field"
    );
    assert_eq!(
        FocusTextError::InvalidPid("x".into()).to_string(),
        r#"focus memory has an invalid pid "x""#
    );
    assert_eq!(
        FocusTextError::MissingId.to_string(),
        "focus memory has no id field"
    );
}

#[test]
fn restore_focus_rebuilds_the_newest_history_and_skips_garbage() {
    let memory = InMemory::new();
    for pid in 1..=4 {
        memory
            .remember(&MemoryEntry::focus(&FocusEvent::new(
                format!("App{pid}"),
                None,
                pid,
                at(pid.into()),
            )))
            .expect("store");
    }
    memory
        .remember(&MemoryEntry::new(MemoryKind::Focus, "garbage", at(9)))
        .expect("store");
    let log = restore_focus(&memory, 3).expect("restore");
    let names: Vec<_> = log.recent(10).into_iter().map(|e| e.app_name).collect();
    assert_eq!(names, ["App4", "App3"]);
    assert_eq!(log.recent(1)[0].at, at(4));
}

#[test]
fn directives_need_a_known_word_and_text() {
    assert_eq!(
        Directive::parse("/Prefer\tdark mode"),
        Some(Directive {
            kind: MemoryKind::Preference,
            text: "dark mode".into()
        })
    );
    for not in [
        "",
        "/prefer   ",
        "/remember",
        "prefer dark",
        "/forget x",
        "x /prefer y",
    ] {
        assert_eq!(Directive::parse(not), None, "{not:?}");
    }
    let entry = Directive::parse("/remember zsh")
        .expect("directive")
        .entry(at(3));
    assert_eq!(entry, MemoryEntry::fact("zsh", at(3)));
}

#[test]
fn recall_query_defaults_to_every_kind() {
    let query = RecallQuery::new("x");
    assert!(MemoryKind::ALL.iter().all(|k| query.matches_kind(*k)));
    assert_eq!(query.limit, RecallQuery::DEFAULT_LIMIT);
}
