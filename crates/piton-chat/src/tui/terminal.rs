//! The terminal state: raw mode, the alternate screen, bracketed paste,
//! the keyboard protocol and the mouse. Each way out restores it: the
//! end of the program, an error, a panic of the interface, SIGTERM, SIGHUP
//! and a suspension. A panic of another thread, such as of a turn, keeps
//! the screen: the turn ends as failed with the message of the panic.

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread::ThreadId;

use crossterm::event::{
    DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste, EnableFocusChange, EnableMouseCapture, KeyboardEnhancementFlags,
    PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use crossterm::terminal::{self, EnterAlternateScreen, LeaveAlternateScreen};

static ENHANCED: AtomicBool = AtomicBool::new(false);
static MOUSE: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static TITLE: OnceLock<String> = OnceLock::new();
/// The thread that draws the interface.
static UI_THREAD: OnceLock<ThreadId> = OnceLock::new();
/// The message of the last panic of another thread, for the interface.
static PANIC: Mutex<Option<String>> = Mutex::new(None);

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

// piton: Chat.interface
/// Restores the terminal before the message of a panic of the interface.
/// The thread that calls this function is the thread of the interface. A
/// panic of another thread keeps the screen, and [`take_panic`] gives its
/// message, because the message would break the screen.
pub fn install_panic_hook() {
    let _ = UI_THREAD.set(std::thread::current().id());
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if !on_screen_elsewhere() {
            restore();
            previous(info);
            return;
        }
        let what = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
        let place = info.location().map(|l| format!(" at {}:{}", l.file(), l.line())).unwrap_or_default();
        if let Ok(mut slot) = PANIC.lock() {
            *slot = Some(format!("{what}{place}"));
        }
    }));
}

/// True when the interface has the screen and this thread is not the
/// thread of the interface.
fn on_screen_elsewhere() -> bool {
    ACTIVE.load(Ordering::SeqCst) && UI_THREAD.get().is_some_and(|ui| *ui != std::thread::current().id())
}

/// The message of the last panic of another thread, once.
pub fn take_panic() -> Option<String> {
    PANIC.lock().ok().and_then(|mut slot| slot.take())
}

/// Waits for SIGTERM or SIGHUP. Without signals it never ends.
// piton: Chat.interface
pub async fn ended() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        if let (Ok(mut term), Ok(mut hangup)) = (signal(SignalKind::terminate()), signal(SignalKind::hangup())) {
            tokio::select! {
                _ = term.recv() => {}
                _ = hangup.recv() => {}
            }
            return;
        }
    }
    std::future::pending::<()>().await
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

#[cfg(test)]
mod tests {
    use super::*;

    // piton: Chat.interface
    /// A panic of a turn thread keeps the screen of the interface and keeps
    /// its message for the interface.
    #[test]
    fn a_panic_of_another_thread_keeps_the_screen() {
        let _ = UI_THREAD.set(std::thread::current().id());
        // The test does not take the real terminal; the flag only says that
        // the interface has it.
        ACTIVE.store(true, Ordering::SeqCst);
        assert!(!on_screen_elsewhere(), "this thread is the interface");
        let elsewhere = std::thread::spawn(on_screen_elsewhere).join().unwrap();
        ACTIVE.store(false, Ordering::SeqCst);
        assert!(elsewhere);
        assert!(!std::thread::spawn(on_screen_elsewhere).join().unwrap(), "without the screen, the hook restores and prints");
    }
}
