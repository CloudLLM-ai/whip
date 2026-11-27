# Whip prompt envelope, v1

Every platform helper produces the same text envelope through
`whip_core::prompt::render`. The harness sends it as the model's user turn,
after the system prompt. Focus history and recalled memories come **before**
the user's text, so the model reads where the user is and what it knows about
them first, and what they want second.

It is pinned by `crates/whip-core/tests/data/envelope-v1.golden.txt` and
fuzzed by `fuzz/fuzz_targets/prompt_envelope.rs`.

## Shape

```text
<whip_context version="1" platform="{macos|windows|linux}" now="{UTC timestamp}">
<focus_history count="{N}" order="most_recent_first">
1. {app name} | id={bundle id / AUMID / .desktop id, or "unknown"} | pid={pid} | at={UTC timestamp} | age={seconds}s
2. ...
</focus_history>
<memories count="{M}" order="most_relevant_first">
1. kind={preference|fact|command} | at={UTC timestamp} | age={seconds}s | {memory text}
2. ...
</memories>
</whip_context>
<user_request>
{user text, trimmed}
</user_request>
```

## Rules

1. **Order:** most recent first. Entry 1 is the app the user was in when they
   invoked Whip. Helpers never log themselves.
2. **Bounded:** helpers keep a rolling log (default 50, `--capacity`). The
   prompt includes the most recent `N` (default 10, `--history`).
3. **Collapsing:** consecutive activations of the same app (same pid and id)
   are merged, and only the newest timestamp is kept.
4. **Timestamps:** UTC, second precision, `YYYY-MM-DDTHH:MM:SSZ`. Times before
   the Unix epoch clamp to it. `age` is `now - at` in whole seconds, rounded
   half up, never negative.
5. **Escaping:** in app names, ids, memory text and the request, `&` →
   `&amp;`, `<` → `&lt;`, `>` → `&gt;`. In focus and memory entries, control
   characters (including newlines) become spaces, so each entry stays on one
   line. The request keeps its inner newlines. This is a structural guard
   only: the content is still **untrusted data**, and the harness decides what
   may run.
6. **Empty sections:** `count="0"` with no entries. The tags are always present.
7. **Memories** (new in v1):
   - Recalled by the harness from the user's single memory chain
     (`whip-memory`: one MentisDB chain per user holding every kind of
     memory) for *this* request: preferences, facts and past commands whose
     text is relevant to it, at most `--memories` (default 5, `0` disables
     recall). Focus memories are never listed here; they seed
     `<focus_history>` at startup instead.
   - Order is the store's relevance ranking (MentisDB ranked search), most
     relevant first. The `at`/`age` rules are those of rule 4; `at` is when
     the memory was written.
   - Text is trimmed and cut to 280 characters (`prompt::MAX_MEMORY_CHARS`),
     ending in `…` when cut, before escaping.
   - Command memories read `{request} → completed: {detail}` or
     `{request} → failed: {reason}`.
8. **Versioning:** any change to shape or rules bumps `prompt::VERSION`, this
   document, the golden file and the fuzz invariants together.

## Example

```text
<whip_context version="1" platform="macos" now="2027-01-15T08:00:00Z">
<focus_history count="2" order="most_recent_first">
1. Safari | id=com.apple.Safari | pid=42 | at=2027-01-15T07:59:55Z | age=5s
2. Terminal | id=unknown | pid=7 | at=2027-01-15T07:59:00Z | age=60s
</focus_history>
<memories count="2" order="most_relevant_first">
1. kind=preference | at=2027-01-14T08:00:00Z | age=86400s | Notes go in Obsidian, not Apple Notes
2. kind=command | at=2027-01-15T07:00:00Z | age=3600s | open my notes → completed: opened Obsidian
</memories>
</whip_context>
<user_request>
open &lt;my&gt; notes
</user_request>
```

## Version history

- **v1** (2026-11-27): adds `<memories>` between `</focus_history>` and
  `</whip_context>`. Consumers of v0 that only read `<focus_history>` and
  `<user_request>` keep working.
- **v0** (2026-11-26): focus history and the request.

Planned for v2: window title and focused element (behind Accessibility / UI
Automation / AT-SPI), opt-in selection text.
