//! The end of the app's own log, kept in memory for bug reports.
//!
//! Everything `tracing` writes to the console is also copied here (the last
//! [`MAX_BYTES`]). Nothing is written to disk. A report sends it only after
//! [`lisek_core::reports::redact_log`] removed tokens and passwords.

use std::collections::VecDeque;
use std::io;
use std::sync::{Mutex, OnceLock};

/// How much of the log is kept.
const MAX_BYTES: usize = 128 * 1024;

#[derive(Default)]
struct Ring {
    lines: VecDeque<String>,
    bytes: usize,
    /// Part of a line not yet ended by `\n`.
    partial: String,
}

fn ring() -> &'static Mutex<Ring> {
    static RING: OnceLock<Mutex<Ring>> = OnceLock::new();
    RING.get_or_init(Mutex::default)
}

/// The kept log, oldest line first, without colour codes.
pub fn snapshot() -> String {
    let ring = ring().lock().unwrap_or_else(|e| e.into_inner());
    let mut text = String::with_capacity(ring.bytes);
    for line in &ring.lines {
        text.push_str(line);
        text.push('\n');
    }
    text.push_str(&ring.partial);
    text
}

fn push(bytes: &[u8]) {
    let mut ring = ring().lock().unwrap_or_else(|e| e.into_inner());
    ring.partial.push_str(&String::from_utf8_lossy(bytes));
    while let Some(newline) = ring.partial.find('\n') {
        let line = strip_ansi(&ring.partial[..newline]);
        ring.partial.drain(..=newline);
        ring.bytes += line.len() + 1;
        ring.lines.push_back(line);
    }
    while ring.bytes > MAX_BYTES {
        match ring.lines.pop_front() {
            Some(old) => ring.bytes -= old.len() + 1,
            None => break,
        }
    }
}

/// Removes terminal colour sequences (`ESC [ … m`).
fn strip_ansi(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Writer for `tracing_subscriber::fmt`: the console and the memory copy.
#[derive(Clone, Copy, Default)]
pub struct Tee;

impl io::Write for Tee {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        push(buf);
        // The console may be missing (Windows GUI app): the copy still counts.
        let _ = io::stderr().write_all(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        io::stderr().flush()
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Tee {
    type Writer = Tee;

    fn make_writer(&'a self) -> Self::Writer {
        Tee
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_codes_are_removed() {
        assert_eq!(
            strip_ansi("\u{1b}[2m2026\u{1b}[0m \u{1b}[33m WARN\u{1b}[0m x"),
            "2026  WARN x"
        );
    }

    #[test]
    fn lines_are_kept_up_to_the_limit() {
        push(b"first line\nsecond ");
        push(b"half\n");
        let text = snapshot();
        assert!(text.contains("first line\nsecond half\n"));
        for _ in 0..3000 {
            push(&[b'y'; 99]);
            push(b"\n");
        }
        let text = snapshot();
        assert!(text.len() <= MAX_BYTES + 100);
        assert!(!text.contains("first line"));
    }
}
