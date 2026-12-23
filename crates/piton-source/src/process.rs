//! Managed subprocesses.
//!
//! Each command runs as `sh -c` in its own process group, and as `cmd /C`
//! on Windows. It has an
//! explicit work directory and an empty standard input. Its standard output and
//! standard error come line by line, in one stream. A timeout or a
//! cancellation stops the whole process group: first with SIGTERM, then,
//! after two seconds, with SIGKILL. On Windows it ends the tree of
//! processes at once.
//!
//! This is not a sandbox. The command has the access of the user.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::sync::Notify;

/// A cancellation signal that many tasks can share.
#[derive(Clone, Default)]
pub struct Cancel {
    flag: Arc<AtomicBool>,
    notify: Arc<Notify>,
}

impl Cancel {
    pub fn new() -> Cancel {
        Cancel::default()
    }

    pub fn cancel(&self) {
        self.flag.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }

    /// Completes when the signal is given.
    pub async fn cancelled(&self) {
        loop {
            let notified = self.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.is_cancelled() {
                return;
            }
            notified.await;
        }
    }
}

/// A command to run.
#[derive(Debug, Clone)]
pub struct Spec {
    pub command: String,
    pub cwd: PathBuf,
    pub timeout: Option<Duration>,
    /// Environment variables to remove, such as API keys.
    pub env_remove: Vec<String>,
    /// The most bytes of output to keep. The start and the end are kept.
    pub max_output: usize,
}

/// The end of a command.
#[derive(Debug, Clone, Serialize)]
pub struct Outcome {
    pub command: String,
    /// The exit code, or `None` when a signal stopped the command.
    pub code: Option<i32>,
    pub output: String,
    /// The number of bytes of output that are not in `output`.
    pub omitted: usize,
    pub elapsed_ms: u128,
    pub timed_out: bool,
    pub cancelled: bool,
}

impl Outcome {
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }

    /// One line that tells how the command ended.
    pub fn status_line(&self) -> String {
        let seconds = self.elapsed_ms as f64 / 1000.0;
        if self.timed_out {
            format!("timed out after {seconds:.1}s and was stopped")
        } else if self.cancelled {
            format!("cancelled after {seconds:.1}s")
        } else {
            match self.code {
                Some(code) => format!("exit code {code} after {seconds:.1}s"),
                None => format!("stopped by a signal after {seconds:.1}s"),
            }
        }
    }
}

/// Output that keeps its start and its end within a byte limit.
#[derive(Debug, Default)]
pub struct Capture {
    head: String,
    tail: std::collections::VecDeque<String>,
    tail_bytes: usize,
    omitted: usize,
    limit: usize,
}

impl Capture {
    pub fn new(limit: usize) -> Capture {
        Capture { limit: limit.max(256), ..Default::default() }
    }

    // piton: ExecutionReliability.processes
    /// Keeps a line without its terminal escape codes. Readers of the text
    /// match words, and a colour code hides them.
    pub fn push(&mut self, line: &str) {
        let plain = plain(line);
        let line = plain.as_str();
        if self.head.len() + line.len() + 1 <= self.limit / 2 {
            self.head.push_str(line);
            self.head.push('\n');
            return;
        }
        self.tail.push_back(line.to_string());
        self.tail_bytes += line.len() + 1;
        while self.tail_bytes > self.limit / 2 {
            if let Some(old) = self.tail.pop_front() {
                self.tail_bytes -= old.len() + 1;
                self.omitted += old.len() + 1;
            }
        }
    }

    pub fn text(&self) -> (String, usize) {
        let mut out = self.head.clone();
        if self.omitted > 0 {
            out.push_str(&format!("… [{} bytes of output omitted] …\n", self.omitted));
        }
        for line in &self.tail {
            out.push_str(line);
            out.push('\n');
        }
        (out, self.omitted)
    }
}

/// A line without its terminal escape codes: CSI sequences such as colours,
/// OSC sequences such as links, and other escapes of two characters.
pub fn plain(line: &str) -> String {
    if !line.contains('\x1b') {
        return line.to_string();
    }
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\x1b' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('[') => {
                // The final byte of a CSI sequence is in the range @ to ~.
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
            Some(']') => {
                // An OSC sequence ends with BEL or with ESC and a backslash.
                while let Some(c) = chars.next() {
                    if c == '\x07' {
                        break;
                    }
                    if c == '\x1b' && chars.peek() == Some(&'\\') {
                        chars.next();
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// How to stop a process group: ask it, or end it.
#[derive(Clone, Copy)]
enum Stop {
    Term,
    Kill,
}

#[cfg(unix)]
fn signal_group(pid: u32, stop: Stop) {
    let signal = match stop {
        Stop::Term => libc::SIGTERM,
        Stop::Kill => libc::SIGKILL,
    };
    // SAFETY: `kill` with a negative pid sends the signal to a process group.
    // A wrong group gives an error that this code ignores.
    unsafe {
        libc::kill(-(pid as i32), signal);
    }
}

/// Windows has no process groups. taskkill ends the tree of the process.
#[cfg(windows)]
fn signal_group(pid: u32, _stop: Stop) {
    if pid != 0 {
        let _ = std::process::Command::new("taskkill").args(["/T", "/F", "/PID", &pid.to_string()]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
    }
}

// piton: ExecutionReliability.processes
/// The process groups of commands that ended and left processes behind.
/// Only groups that this program started are here.
static STRAYS: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// True when a process of the group still runs in the session of this
/// program. A group id that an unrelated process uses again is in another
/// session, so it does not count.
#[cfg(windows)]
fn group_alive(_pgid: u32) -> bool {
    false
}

#[cfg(unix)]
fn group_alive(pgid: u32) -> bool {
    // SAFETY: `kill` with signal 0 only tests the group. `getsid(0)` reads
    // the session of this process.
    let exists = unsafe { libc::kill(-(pgid as i32), 0) } == 0;
    if !exists {
        return false;
    }
    let session = unsafe { libc::getsid(0) };
    let Ok(entries) = std::fs::read_dir("/proc") else { return true };
    for entry in entries.flatten() {
        let Ok(stat) = std::fs::read_to_string(entry.path().join("stat")) else { continue };
        // The fields after the name: state, ppid, pgrp, session.
        let Some(rest) = stat.rsplit_once(')').map(|(_, r)| r) else { continue };
        let fields: Vec<&str> = rest.split_whitespace().collect();
        if fields.len() > 3 && fields[2] == pgid.to_string() {
            return fields[3] == session.to_string();
        }
    }
    false
}

/// Stops the process groups that commands left behind: SIGTERM now, and
/// SIGKILL two seconds later to each group that still runs.
pub fn stop_strays() -> usize {
    let groups: Vec<u32> = std::mem::take(&mut *STRAYS.lock().unwrap()).into_iter().filter(|g| group_alive(*g)).collect();
    for group in &groups {
        signal_group(*group, Stop::Term);
    }
    if !groups.is_empty() {
        let later = groups.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(2));
            for group in later.into_iter().filter(|g| group_alive(*g)) {
                signal_group(group, Stop::Kill);
            }
        });
    }
    groups.len()
}

/// A reader of the lines of a pipe. A line that is not UTF-8 is decoded
/// with replacement characters, so the rest of the output still comes.
struct LineReader<R> {
    reader: BufReader<R>,
    /// The bytes of the current line. A cancelled read keeps its bytes here,
    /// and the next read goes on from them.
    buffer: Vec<u8>,
}

impl<R: AsyncRead + Unpin> LineReader<R> {
    fn new(reader: R) -> LineReader<R> {
        LineReader { reader: BufReader::new(reader), buffer: Vec::new() }
    }

    async fn next_line(&mut self) -> std::io::Result<Option<String>> {
        let read = self.reader.read_until(b'\n', &mut self.buffer).await?;
        if read == 0 && self.buffer.is_empty() {
            return Ok(None);
        }
        let mut line = std::mem::take(&mut self.buffer);
        if line.last() == Some(&b'\n') {
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
        }
        Ok(Some(String::from_utf8_lossy(&line).into_owned()))
    }
}

/// Runs a command. `on_line` gets each line of output as it comes.
pub async fn run(spec: &Spec, cancel: &Cancel, mut on_line: impl FnMut(&str)) -> Result<Outcome, String> {
    let started = Instant::now();
    let shell = if cfg!(windows) { "cmd" } else { "sh" };
    let mut command = tokio::process::Command::new(shell);
    // cmd does not parse its arguments as other programs do. The command
    // goes to it as it is, so its quotes stay.
    #[cfg(windows)]
    command.arg("/C").raw_arg(&spec.command);
    #[cfg(not(windows))]
    command.arg("-c").arg(&spec.command);
    command
        .current_dir(&spec.cwd)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    for name in &spec.env_remove {
        command.env_remove(name);
    }
    let mut child = command.spawn().map_err(|error| format!("cannot start `{shell}`: {error}"))?;
    let pid = child.id().unwrap_or(0);
    let stdout = child.stdout.take().map(LineReader::new);
    let stderr = child.stderr.take().map(LineReader::new);
    let mut capture = Capture::new(spec.max_output);
    let (mut stdout, mut stderr) = (stdout, stderr);
    let deadline = spec.timeout.map(|timeout| tokio::time::Instant::now() + timeout);
    let mut timed_out = false;
    let mut cancelled = false;
    let mut status = None;
    // The time of the SIGKILL after a SIGTERM. It is set once, so output
    // after the SIGTERM does not move it.
    let mut kill_at: Option<tokio::time::Instant> = None;
    loop {
        tokio::select! {
            line = async { match stdout.as_mut() { Some(s) => s.next_line().await, None => std::future::pending().await } } => {
                match line {
                    Ok(Some(line)) => { on_line(&line); capture.push(&line); }
                    _ => stdout = None,
                }
            }
            line = async { match stderr.as_mut() { Some(s) => s.next_line().await, None => std::future::pending().await } } => {
                match line {
                    Ok(Some(line)) => { on_line(&line); capture.push(&line); }
                    _ => stderr = None,
                }
            }
            exit = child.wait(), if status.is_none() => {
                status = Some(exit.map_err(|error| error.to_string())?);
            }
            _ = async { match deadline { Some(d) => tokio::time::sleep_until(d).await, None => std::future::pending().await } }, if !timed_out && !cancelled => {
                timed_out = true;
                signal_group(pid, Stop::Term);
                kill_at = Some(tokio::time::Instant::now() + Duration::from_secs(2));
            }
            _ = cancel.cancelled(), if !timed_out && !cancelled => {
                cancelled = true;
                signal_group(pid, Stop::Term);
                kill_at = Some(tokio::time::Instant::now() + Duration::from_secs(2));
            }
            _ = async { match kill_at { Some(at) => tokio::time::sleep_until(at).await, None => std::future::pending().await } } => {
                signal_group(pid, Stop::Kill);
                kill_at = Some(tokio::time::Instant::now() + Duration::from_secs(2));
            }
        }
        // The command ended and its pipes are closed. A process that it left
        // in the background can keep a pipe open. Thus the wait for output
        // ends a short time after the exit.
        if status.is_some() && stdout.is_none() && stderr.is_none() {
            break;
        }
        if status.is_some() && (timed_out || cancelled) {
            signal_group(pid, Stop::Kill);
            break;
        }
        if status.is_some() {
            let rest = tokio::time::timeout(Duration::from_millis(300), async {
                while let Some(Ok(Some(line))) = match stdout.as_mut() { Some(s) => Some(s.next_line().await), None => None } {
                    on_line(&line);
                    capture.push(&line);
                }
                while let Some(Ok(Some(line))) = match stderr.as_mut() { Some(s) => Some(s.next_line().await), None => None } {
                    on_line(&line);
                    capture.push(&line);
                }
            })
            .await;
            let _ = rest;
            break;
        }
    }
    let status = status.expect("the loop ends after the exit");
    // piton: ExecutionReliability.processes
    // A command that ended can leave processes in its group, such as a
    // server that it started with `&`. They stop later with the context.
    if pid != 0 && !timed_out && !cancelled && group_alive(pid) {
        STRAYS.lock().unwrap().push(pid);
    }
    let (output, omitted) = capture.text();
    Ok(Outcome {
        command: spec.command.clone(),
        code: status.code(),
        output,
        omitted,
        elapsed_ms: started.elapsed().as_millis(),
        timed_out,
        cancelled,
    })
}

/// A command that runs in the background.
pub struct Background {
    pub id: usize,
    pub command: String,
    pub started: Instant,
    pub output: Arc<Mutex<Capture>>,
    /// The new output since the last read, in bytes from the start.
    pub read_to: Mutex<usize>,
    pub lines: Arc<Mutex<Recent>>,
    pub outcome: Arc<Mutex<Option<Outcome>>>,
    pub cancel: Cancel,
}

/// The last lines of a background command within a byte limit. The count
/// of the dropped lines keeps the number of each line.
#[derive(Debug, Default)]
pub struct Recent {
    lines: std::collections::VecDeque<String>,
    bytes: usize,
    /// The count of the lines that were dropped from the start.
    dropped: usize,
    limit: usize,
}

impl Recent {
    pub fn new(limit: usize) -> Recent {
        Recent { limit: limit.max(256), ..Default::default() }
    }

    pub fn push(&mut self, line: String) {
        self.bytes += line.len() + 1;
        self.lines.push_back(line);
        while self.bytes > self.limit && self.lines.len() > 1 {
            if let Some(old) = self.lines.pop_front() {
                self.bytes -= old.len() + 1;
                self.dropped += 1;
            }
        }
    }

    /// The count of all the lines, also the dropped ones.
    pub fn total(&self) -> usize {
        self.dropped + self.lines.len()
    }

    /// The kept lines from the line with the number `from`, and the count of
    /// the lines from there that were dropped.
    pub fn since(&self, from: usize) -> (Vec<String>, usize) {
        let lost = self.dropped.saturating_sub(from);
        let start = from.saturating_sub(self.dropped).min(self.lines.len());
        (self.lines.iter().skip(start).cloned().collect(), lost)
    }
}

/// The background commands of one session.
#[derive(Default, Clone)]
pub struct Processes {
    inner: Arc<Mutex<BTreeMap<usize, Arc<Background>>>>,
}

impl Processes {
    /// Starts a command in the background and returns its id.
    pub fn start(&self, spec: Spec) -> usize {
        let mut map = self.inner.lock().unwrap();
        let id = map.keys().next_back().map_or(1, |last| last + 1);
        let background = Arc::new(Background {
            id,
            command: spec.command.clone(),
            started: Instant::now(),
            output: Arc::new(Mutex::new(Capture::new(spec.max_output))),
            read_to: Mutex::new(0),
            lines: Arc::new(Mutex::new(Recent::new(spec.max_output))),
            outcome: Arc::new(Mutex::new(None)),
            cancel: Cancel::new(),
        });
        map.insert(id, background.clone());
        drop(map);
        tokio::spawn(async move {
            let lines = background.lines.clone();
            let capture = background.output.clone();
            let cancel = background.cancel.clone();
            let result = run(&spec, &cancel, |line| {
                lines.lock().unwrap().push(plain(line));
                capture.lock().unwrap().push(line);
            })
            .await;
            let outcome = result.unwrap_or_else(|error| Outcome {
                command: spec.command.clone(),
                code: None,
                output: error,
                omitted: 0,
                elapsed_ms: 0,
                timed_out: false,
                cancelled: false,
            });
            let slot = background.outcome.clone();
            let mut slot = slot.lock().unwrap();
            *slot = Some(outcome);
        });
        id
    }

    pub fn get(&self, id: usize) -> Option<Arc<Background>> {
        self.inner.lock().unwrap().get(&id).cloned()
    }

    pub fn list(&self) -> Vec<Arc<Background>> {
        self.inner.lock().unwrap().values().cloned().collect()
    }

    /// The output lines since the last call, at most `limit` lines, and
    /// the outcome when the command ended.
    pub fn read_new(&self, id: usize, limit: usize) -> Option<(Vec<String>, usize, Option<Outcome>)> {
        let background = self.get(id)?;
        let lines = background.lines.lock().unwrap();
        let mut from = background.read_to.lock().unwrap();
        let (new, lost) = lines.since(*from);
        let skipped = new.len().saturating_sub(limit);
        let shown: Vec<String> = new.into_iter().skip(skipped).collect();
        let skipped = skipped + lost;
        *from = lines.total();
        let outcome = background.outcome.lock().unwrap().clone();
        Some((shown, skipped, outcome))
    }

    /// Stops a command.
    pub fn stop(&self, id: usize) -> bool {
        match self.get(id) {
            Some(background) => {
                background.cancel.cancel();
                true
            }
            None => false,
        }
    }

    /// Stops each command that still runs, and the processes that ended
    /// commands left behind.
    pub fn stop_all(&self) {
        for background in self.list() {
            if background.outcome.lock().unwrap().is_none() {
                background.cancel.cancel();
            }
        }
        stop_strays();
    }

    /// Stops the processes that ended commands left behind.
    pub fn stop_strays(&self) -> usize {
        stop_strays()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(command: &str) -> Spec {
        Spec { command: command.into(), cwd: std::env::temp_dir(), timeout: None, env_remove: vec![], max_output: 10_000 }
    }

    #[test]
    fn the_kept_output_has_no_escape_codes() {
        assert_eq!(plain("\x1b[1m\x1b[91merror\x1b[0m: no test target named `nope`"), "error: no test target named `nope`");
        assert_eq!(plain("\x1b]8;;https://x.example\x1b\\link\x1b]8;;\x07 done"), "link done");
        let mut capture = Capture::new(1000);
        capture.push("\x1b[32mok\x1b[0m");
        assert_eq!(capture.text().0, "ok\n");
    }

    #[tokio::test]
    async fn a_line_that_is_not_utf8_does_not_end_the_output() {
        let mut seen = Vec::new();
        let outcome = run(&spec("printf 'one\\n\\377\\376 bad\\nthree\\r\\nfour'"), &Cancel::new(), |l| seen.push(l.to_string())).await.unwrap();
        assert_eq!(outcome.code, Some(0));
        assert_eq!(seen, ["one", "\u{fffd}\u{fffd} bad", "three", "four"]);
        assert!(outcome.output.contains("four"), "{}", outcome.output);
    }

    #[test]
    fn the_lines_of_a_background_command_are_bounded() {
        let mut recent = Recent::new(300);
        for i in 0..100 {
            recent.push(format!("line {i:03}"));
        }
        assert_eq!(recent.total(), 100);
        assert!(recent.bytes <= 300);
        let (kept, lost) = recent.since(0);
        assert_eq!(kept.last().unwrap(), "line 099");
        assert_eq!(lost + kept.len(), 100);
        let (kept, lost) = recent.since(99);
        assert_eq!((kept, lost), (vec!["line 099".to_string()], 0));
    }

    // The command is of the Unix shell.
    #[cfg(unix)]
    #[tokio::test]
    async fn output_and_exit_codes_are_reported() {
        let mut seen = Vec::new();
        let outcome = run(&spec("echo one; echo two >&2; exit 3"), &Cancel::new(), |l| seen.push(l.to_string())).await.unwrap();
        assert_eq!(outcome.code, Some(3));
        assert!(outcome.output.contains("one") && outcome.output.contains("two"));
        assert_eq!(seen.len(), 2);
    }

    #[tokio::test]
    async fn a_timeout_stops_the_process_group() {
        let mut timed = spec("sleep 30 & sleep 30; echo never");
        timed.timeout = Some(Duration::from_millis(200));
        let started = Instant::now();
        let outcome = run(&timed, &Cancel::new(), |_| {}).await.unwrap();
        assert!(outcome.timed_out);
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(!outcome.output.contains("never"));
    }

    #[tokio::test]
    async fn cancellation_stops_a_command() {
        let cancel = Cancel::new();
        let stopper = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(150)).await;
            stopper.cancel();
        });
        let outcome = run(&spec("sleep 30"), &cancel, |_| {}).await.unwrap();
        assert!(outcome.cancelled);
    }

    /// True when a process runs whose arguments are `sleep` and `time`.
    #[cfg(target_os = "linux")]
    fn sleeping(time: &str) -> bool {
        let needle = format!("sleep\0{time}\0");
        std::fs::read_dir("/proc").into_iter().flatten().flatten().any(|e| std::fs::read(e.path().join("cmdline")).is_ok_and(|c| String::from_utf8_lossy(&c).contains(&needle)))
    }

    // Only Linux shows the arguments of a process below /proc.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_process_left_behind_stops_with_the_strays() {
        let time = format!("200.{}", std::process::id() % 997 + 1);
        let outcome = run(&spec(&format!("sleep {time} > /dev/null 2>&1 & echo started")), &Cancel::new(), |_| {}).await.unwrap();
        assert!(outcome.success());
        assert!(sleeping(&time), "the process runs after its command ended");
        stop_strays();
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(!sleeping(&time), "the stray group stopped");
    }

    #[test]
    fn a_capture_keeps_the_start_and_the_end() {
        let mut capture = Capture::new(256);
        for index in 0..200 {
            capture.push(&format!("line {index}"));
        }
        let (text, omitted) = capture.text();
        assert!(text.starts_with("line 0\n"));
        assert!(text.trim_end().ends_with("line 199"));
        assert!(omitted > 0 && text.contains("omitted"));
    }

    #[cfg(unix)]
    #[test]
    fn an_environment_variable_can_be_removed() {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        std::env::set_var("PITON_TEST_SECRET", "hidden");
        let mut secret = spec("echo [$PITON_TEST_SECRET]");
        secret.env_remove = vec!["PITON_TEST_SECRET".into()];
        let outcome = runtime.block_on(run(&secret, &Cancel::new(), |_| {})).unwrap();
        assert_eq!(outcome.output.trim(), "[]");
    }
}
