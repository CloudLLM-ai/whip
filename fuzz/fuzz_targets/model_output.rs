#![no_main]
//! Fuzzes what Whip does with raw model output: the reasoning splitter must
//! never lose or invent text however the output is cut into pieces, the
//! UTF-8 buffer must reassemble any byte split, and tool-call parsing must
//! never panic.

use libfuzzer_sys::fuzz_target;
use whip_llm::chat::{strip_thinking, ThinkSplitter};
use whip_llm::{parse_tool_call, Utf8Buffer};

fuzz_target!(|input: (&str, Vec<u8>)| {
    let (text, cuts) = input;

    // Same split whatever the piece boundaries.
    let whole = {
        let mut split = ThinkSplitter::default();
        let (r, a) = split.push(text);
        let (r2, a2) = split.finish();
        (r + &r2, a + &a2)
    };
    let mut split = ThinkSplitter::default();
    let (mut reasoning, mut answer) = (String::new(), String::new());
    let mut rest = text;
    for cut in cuts.iter().take(64) {
        let mut at = (*cut as usize).min(rest.len());
        while !rest.is_char_boundary(at) {
            at -= 1;
        }
        let (piece, tail) = rest.split_at(at);
        let (r, a) = split.push(piece);
        reasoning += &r;
        answer += &a;
        rest = tail;
    }
    let (r, a) = split.push(rest);
    reasoning += &r;
    answer += &a;
    let (r, a) = split.finish();
    reasoning += &r;
    answer += &a;
    assert_eq!((reasoning, answer), whole);
    let _ = strip_thinking(text);

    // UTF-8 reassembly across arbitrary byte cuts.
    let bytes = text.as_bytes();
    let mut buffer = Utf8Buffer::default();
    let mut out = String::new();
    let mut start = 0;
    for cut in cuts.iter().take(64) {
        let end = (start + *cut as usize % 8).min(bytes.len());
        out += &buffer.push(&bytes[start..end]);
        start = end;
    }
    out += &buffer.push(&bytes[start..]);
    out += &buffer.finish();
    assert_eq!(out, text);

    if let Some(call) = parse_tool_call(text, 0) {
        assert!(!call.name.trim().is_empty());
    }
});
