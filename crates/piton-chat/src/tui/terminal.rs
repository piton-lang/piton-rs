//! The terminal state: raw mode, the alternate screen, bracketed paste,
//! the keyboard protocol and the mouse. Each way out restores it: the
//! end of the program, an error, a panic, a signal and a suspension.

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use crossterm::event::{
    DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste, EnableFocusChange, EnableMouseCapture, KeyboardEnhancementFlags,
    PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use crossterm::terminal::{self, EnterAlternateScreen, LeaveAlternateScreen};

static ENHANCED: AtomicBool = AtomicBool::new(false);
static MOUSE: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static TITLE: OnceLock<String> = OnceLock::new();

// piton: Workstation.title
/// Keeps the title of the terminal tab for `enter`. A control character in
/// the project name must not end the sequence.
pub fn set_title(project: &str) {
    let project: String = project.chars().filter(|c| !c.is_control()).collect();
    let _ = TITLE.set(if project.is_empty() { "Piton Chat".into() } else { format!("Piton Chat · {project}") });
}

/// Takes the terminal for the interface.
pub fn enter(mouse: bool) -> std::io::Result<()> {
    terminal::enable_raw_mode()?;
    let mut out = std::io::stdout();
    if let Some(title) = TITLE.get() {
        // The terminal keeps the earlier title on its stack.
        let _ = write!(out, "\x1b[22;0t\x1b]0;{title}\x07");
    }
    crossterm::execute!(out, EnterAlternateScreen, EnableBracketedPaste, EnableFocusChange)?;
    let enhanced = terminal::supports_keyboard_enhancement().unwrap_or(false);
    if enhanced {
        let _ = crossterm::execute!(out, PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES));
    }
    if mouse {
        let _ = crossterm::execute!(out, EnableMouseCapture);
    }
    ENHANCED.store(enhanced, Ordering::SeqCst);
    MOUSE.store(mouse, Ordering::SeqCst);
    ACTIVE.store(true, Ordering::SeqCst);
    Ok(())
}

/// Gives the terminal back. It is safe to call more than once.
pub fn restore() {
    if !ACTIVE.swap(false, Ordering::SeqCst) {
        return;
    }
    let mut out = std::io::stdout();
    if ENHANCED.load(Ordering::SeqCst) {
        let _ = crossterm::execute!(out, PopKeyboardEnhancementFlags);
    }
    let _ = crossterm::execute!(out, DisableMouseCapture, DisableFocusChange, DisableBracketedPaste, LeaveAlternateScreen, crossterm::cursor::Show);
    if TITLE.get().is_some() {
        // An empty title lets a terminal without the stack use its own.
        let _ = write!(out, "\x1b]0;\x07\x1b[23;0t");
    }
    let _ = terminal::disable_raw_mode();
    let _ = out.flush();
}

pub fn set_mouse(on: bool) {
    let mut out = std::io::stdout();
    let _ = if on { crossterm::execute!(out, EnableMouseCapture) } else { crossterm::execute!(out, DisableMouseCapture) };
    MOUSE.store(on, Ordering::SeqCst);
}

pub fn mouse() -> bool {
    MOUSE.load(Ordering::SeqCst)
}

/// Restores the terminal before the message of a panic.
pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore();
        previous(info);
    }));
}

/// Stops the process until `fg`, and takes the terminal again after.
pub fn suspend() -> std::io::Result<()> {
    let mouse = mouse();
    restore();
    #[cfg(unix)]
    unsafe {
        libc::raise(libc::SIGTSTP);
    }
    enter(mouse)
}

/// Takes the terminal again after the process continued, such as after a
/// stop from outside.
pub fn resume() -> std::io::Result<()> {
    let mouse = mouse();
    ACTIVE.store(true, Ordering::SeqCst);
    restore();
    enter(mouse)
}

/// Restores the terminal when it goes out of scope.
pub struct Guard;

impl Drop for Guard {
    fn drop(&mut self) {
        restore();
    }
}

// piton: ExecutionReliability.waits
/// Rings the bell and asks the terminal for a desktop notification. A
/// terminal that does not know the sequences ignores them.
pub fn alert(text: &str) {
    let text: String = text.chars().filter(|c| !c.is_control() && *c != ';').collect();
    let mut out = std::io::stdout();
    // OSC 777 (rxvt, foot, WezTerm, Ghostty) and OSC 9 (iTerm2, kitty,
    // Windows Terminal), then BEL.
    let _ = write!(out, "\x1b]777;notify;Piton Chat;{text}\x07\x1b]9;{text}\x07\x07");
    let _ = out.flush();
}
