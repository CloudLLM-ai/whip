//! Stdout records and stdin mode, including I/O failures.

use std::io::{self, BufRead, Read, Write};

use whip_core::output::{serve_lines, write_record, RECORD_SEPARATOR};

#[test]
fn write_record_appends_the_separator_line() {
    let mut out = Vec::new();
    write_record(&mut out, "a\nb").expect("write to Vec");
    assert_eq!(
        String::from_utf8(out).expect("utf8"),
        format!("a\nb\n{RECORD_SEPARATOR}\n")
    );
}

#[test]
fn serve_lines_trims_requests_and_skips_blank_lines() {
    let mut seen = Vec::new();
    let mut out = Vec::new();
    let written = serve_lines("  first  \n\n\t\nsecond".as_bytes(), &mut out, |r| {
        seen.push(r.to_owned());
        r.to_uppercase()
    })
    .expect("in-memory io");
    assert_eq!(written, 2);
    assert_eq!(seen, ["first", "second"]);
    assert_eq!(
        String::from_utf8(out).expect("utf8"),
        "FIRST\n---\nSECOND\n---\n"
    );
}

struct FailingWriter;

impl Write for FailingWriter {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed"))
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn serve_lines_stops_at_the_first_write_error() {
    let err =
        serve_lines("one\ntwo\n".as_bytes(), FailingWriter, str::to_owned).expect_err("must fail");
    assert_eq!(err.kind(), io::ErrorKind::BrokenPipe);
}

struct FailingReader;

impl Read for FailingReader {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::new(io::ErrorKind::InvalidData, "bad stdin"))
    }
}

#[test]
fn serve_lines_reports_read_errors() {
    let input: Box<dyn BufRead> = Box::new(io::BufReader::new(FailingReader));
    let err = serve_lines(input, Vec::new(), str::to_owned).expect_err("must fail");
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
}
