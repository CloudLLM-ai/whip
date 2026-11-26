//! How the helpers emit prompts today: one envelope per request on stdout,
//! each followed by a [`RECORD_SEPARATOR`] line. No model is called yet.

use std::io::{self, BufRead, Write};

/// Line written after every envelope.
///
/// # Examples
///
/// ```
/// assert_eq!(whip_core::output::RECORD_SEPARATOR, "---");
/// ```
pub const RECORD_SEPARATOR: &str = "---";

/// Writes one envelope followed by [`RECORD_SEPARATOR`] and flushes.
///
/// # Errors
///
/// Returns any I/O error from `out`.
///
/// # Examples
///
/// ```
/// let mut out = Vec::new();
/// whip_core::output::write_record(&mut out, "<envelope>")?;
/// assert_eq!(out, b"<envelope>\n---\n");
/// # Ok::<(), std::io::Error>(())
/// ```
pub fn write_record<W: Write>(mut out: W, envelope: &str) -> io::Result<()> {
    writeln!(out, "{envelope}\n{RECORD_SEPARATOR}")?;
    out.flush()
}

/// Stdin mode: renders every non-blank input line and writes it as a record.
///
/// Returns the number of records written once `input` reaches end of file.
///
/// # Errors
///
/// Returns the first I/O error from reading `input` or writing `out`.
///
/// # Examples
///
/// ```
/// let input = "open notes\n\n  \nplay music\n".as_bytes();
/// let mut out = Vec::new();
/// let written = whip_core::output::serve_lines(input, &mut out, |request| format!("[{request}]"))?;
/// assert_eq!(written, 2);
/// assert_eq!(out, b"[open notes]\n---\n[play music]\n---\n");
/// # Ok::<(), std::io::Error>(())
/// ```
pub fn serve_lines<R, W, F>(input: R, mut out: W, mut render: F) -> io::Result<usize>
where
    R: BufRead,
    W: Write,
    F: FnMut(&str) -> String,
{
    let mut written = 0;
    for line in input.lines() {
        let line = line?;
        let request = line.trim();
        if request.is_empty() {
            continue;
        }
        write_record(&mut out, &render(request))?;
        written += 1;
    }
    Ok(written)
}
