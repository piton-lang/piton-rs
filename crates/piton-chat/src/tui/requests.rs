//! The work that the loop does after the current key or event: a command,
//! the terminal for another program, or the end.

use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Requests {
    /// A command that runs after the current key or event.
    pub command: Option<String>,
    /// A file to open in the external editor at the next loop pass.
    pub edit: Option<PathBuf>,
    /// The line where the editor opens the file, when it can.
    pub edit_line: Option<usize>,
    pub suspend: bool,
    /// A program that gets the terminal at the next loop pass.
    pub terminal: Option<piton_chat_core::handover::Launch>,
    pub quit: bool,
    /// The time of the first Ctrl-C of a quit.
    pub quit_armed: Option<Instant>,
}

impl Requests {
    /// True when a first Ctrl-C came less than two seconds ago.
    pub fn armed(&self) -> bool {
        self.quit_armed.is_some_and(|t| t.elapsed() < Duration::from_secs(2))
    }

    pub fn disarm(&mut self) {
        self.quit_armed = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_ctrl_c_quits_only_soon_after_the_first() {
        let mut requests = Requests::default();
        assert!(!requests.armed());
        requests.quit_armed = Some(Instant::now());
        assert!(requests.armed());
        requests.quit_armed = Instant::now().checked_sub(Duration::from_secs(3));
        assert!(!requests.armed());
        requests.disarm();
        assert!(requests.quit_armed.is_none());
    }
}
