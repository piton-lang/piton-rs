//! Copies through the terminal: OSC 52 sets the clipboard of the terminal,
//! also over SSH. Inside tmux, the sequence goes through to the outer
//! terminal when tmux permits it.

use std::io::Write;

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The escape sequence that puts text on the clipboard.
pub fn sequence(text: &str, tmux: bool) -> String {
    let osc = format!("\x1b]52;c;{}\x07", base64(text.as_bytes()));
    if tmux {
        format!("\x1bPtmux;{}\x1b\\", osc.replace('\x1b', "\x1b\x1b"))
    } else {
        osc
    }
}

/// Puts text on the clipboard of the terminal.
pub fn copy(text: &str) {
    let tmux = std::env::var_os("TMUX").is_some();
    let mut out = std::io::stdout();
    let _ = out.write_all(sequence(text, false).as_bytes());
    if tmux {
        let _ = out.write_all(sequence(text, true).as_bytes());
    }
    let _ = out.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_and_sequence() {
        assert_eq!(base64(b"hello"), "aGVsbG8=");
        assert_eq!(base64(b"hi!"), "aGkh");
        assert_eq!(sequence("hi!", false), "\x1b]52;c;aGkh\x07");
        assert!(sequence("x", true).starts_with("\x1bPtmux;\x1b\x1b]52"));
    }
}
