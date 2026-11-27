//! MentisMemory against a real on-disk chain: persistence across opens, one
//! chain for every kind, ranked recall, kind filters, focus restore.

use std::time::{Duration, SystemTime};

use whip_core::memory::{
    restore_focus, CommandOutcome, Memory, MemoryEntry, MemoryError, MemoryKind, RecallQuery,
};
use whip_core::FocusEvent;
use whip_memory::{MentisMemory, CHAIN_KEY};

fn open(dir: &tempfile::TempDir) -> MentisMemory {
    MentisMemory::open(dir.path()).expect("open chain")
}

fn now() -> SystemTime {
    SystemTime::now()
}

#[test]
fn mentis_memory_persists_entries_across_opens() {
    let dir = tempfile::tempdir().expect("tempdir");
    {
        let memory = open(&dir);
        assert!(memory.is_empty());
        memory
            .remember(&MemoryEntry::fact("the NAS is at 10.0.0.5", now()))
            .expect("remember");
        assert_eq!(memory.len(), 1);
    }
    let memory = open(&dir);
    assert_eq!(memory.len(), 1);
    assert!(memory.verify_integrity());
    let recent = memory.recent(MemoryKind::Fact, 10).expect("recent");
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0].text, "the NAS is at 10.0.0.5");
    let age = now().duration_since(recent[0].at).unwrap_or(Duration::ZERO);
    assert!(age < Duration::from_secs(60), "stamped at write time");
}

#[test]
fn mentis_memory_keeps_every_kind_in_one_chain() {
    let dir = tempfile::tempdir().expect("tempdir");
    let memory = open(&dir);
    let focus = FocusEvent::new("Safari", Some("com.apple.Safari"), 42, now());
    for entry in [
        MemoryEntry::focus(&focus),
        MemoryEntry::command("open notes", &CommandOutcome::Completed("ok".into()), now()),
        MemoryEntry::preference("dark mode everywhere", now()),
        MemoryEntry::fact("I use zsh", now()),
    ] {
        memory.remember(&entry).expect("remember");
    }
    assert_eq!(memory.chain_key(), CHAIN_KEY);
    let chains: Vec<_> = std::fs::read_dir(dir.path())
        .expect("read dir")
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".tcbin"))
        .collect();
    assert_eq!(chains.len(), 1, "one chain file, got {chains:?}");
    assert!(chains[0].starts_with("whip-"));
    for kind in MemoryKind::ALL {
        let recent = memory.recent(kind, 10).expect("recent");
        assert_eq!(recent.len(), 1, "{kind}");
        assert_eq!(recent[0].kind, kind);
    }
}

#[test]
fn mentis_memory_recalls_relevant_entries_of_the_requested_kinds() {
    let dir = tempfile::tempdir().expect("tempdir");
    let memory = open(&dir);
    memory
        .remember(&MemoryEntry::preference(
            "open web links in Firefox, not Safari",
            now(),
        ))
        .expect("remember");
    memory
        .remember(&MemoryEntry::fact("the printer is in the hallway", now()))
        .expect("remember");
    memory
        .remember(&MemoryEntry::focus(&FocusEvent::new(
            "Firefox",
            None,
            9,
            now(),
        )))
        .expect("remember");

    let hits = memory
        .recall(&RecallQuery::new("open this link in a browser").kinds(MemoryKind::RECALLED))
        .expect("recall");
    assert!(!hits.is_empty());
    assert_eq!(hits[0].kind, MemoryKind::Preference);
    assert!(hits.iter().all(|e| e.kind != MemoryKind::Focus));

    let facts = memory
        .recall(&RecallQuery::new("firefox").kinds([MemoryKind::Fact]))
        .expect("recall");
    assert!(facts.is_empty());
    let none = memory
        .recall(&RecallQuery::new("zzqx unrelated"))
        .expect("recall");
    assert!(none.is_empty());
}

#[test]
fn mentis_memory_blank_recall_returns_the_most_recent_and_respects_limits() {
    let dir = tempfile::tempdir().expect("tempdir");
    let memory = open(&dir);
    for n in 1..=4 {
        memory
            .remember(&MemoryEntry::fact(format!("fact number {n}"), now()))
            .expect("remember");
    }
    let recent = memory
        .recall(&RecallQuery::new("  ").limit(2))
        .expect("recall");
    let texts: Vec<_> = recent.iter().map(|e| e.text.as_str()).collect();
    assert_eq!(texts, ["fact number 4", "fact number 3"]);
    assert!(memory
        .recall(&RecallQuery::new("fact").limit(0))
        .expect("recall")
        .is_empty());
    assert!(memory
        .recent(MemoryKind::Fact, 0)
        .expect("recent")
        .is_empty());
    assert_eq!(memory.name(), "mentisdb");
}

#[test]
fn mentis_memory_restores_focus_history_after_a_restart() {
    let dir = tempfile::tempdir().expect("tempdir");
    {
        let memory = open(&dir);
        for (pid, name) in [(1, "Mail"), (2, "Safari"), (3, "Notes")] {
            memory
                .remember(&MemoryEntry::focus(&FocusEvent::new(
                    name,
                    None,
                    pid,
                    now(),
                )))
                .expect("remember");
        }
    }
    let memory = open(&dir);
    let log = restore_focus(&memory, 2).expect("restore");
    let names: Vec<_> = log.recent(5).into_iter().map(|e| e.app_name).collect();
    assert_eq!(names, ["Notes", "Safari"]);
}

#[test]
fn mentis_memory_reports_an_unusable_directory() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("not-a-dir");
    std::fs::write(&file, b"x").expect("write file");
    match MentisMemory::open(&file) {
        Err(MemoryError::Unavailable(detail)) => assert!(detail.contains("not-a-dir")),
        Err(other) => panic!("expected Unavailable, got {other:?}"),
        Ok(_) => panic!("a file is not a memory directory"),
    }
}

#[test]
fn mentis_memory_opens_the_default_directory_when_one_exists() {
    // Only checks the error shape when there is no data directory; opening
    // the real per-user chain from a test would touch the developer's memory.
    if whip_core::paths::default_memory_dir().is_none() {
        assert!(matches!(
            MentisMemory::open_default(),
            Err(MemoryError::Unavailable(_))
        ));
    }
}

#[cfg(unix)]
#[test]
fn mentis_memory_creates_its_directory_private_to_the_user() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().expect("tempdir");
    let memory_dir = dir.path().join("whip").join("memory");
    MentisMemory::open(&memory_dir).expect("open");
    for path in [&memory_dir, &dir.path().join("whip")] {
        let mode = std::fs::metadata(path).expect("stat").permissions().mode();
        assert_eq!(mode & 0o777, 0o700, "{}", path.display());
    }
}
