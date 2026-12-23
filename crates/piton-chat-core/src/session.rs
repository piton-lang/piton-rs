//! Sessions on disk.
//!
//! Each session is one JSON Lines file below
//! `$XDG_DATA_HOME/piton/chat/sessions/<project>/`. Each line is one
//! record. A record goes to disk at once, so a crash loses at most the
//! response that streamed at that moment. A compaction writes a snapshot
//! of the messages and of the results that changed. A resume reads the
//! records in their order and takes each snapshot. No database is necessary, and `jq` can read a file.
//!
//! Transcripts never hold credentials. The harness puts no key into a
//! message, and it redacts tool output. The writer replaces the values of
//! credential variables.

use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::context::{CompactionReport, Conversation, ResultInfo};
use crate::provider::Message;
use crate::usage::{Ledger, Record};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Entry {
    Header { id: String, root: String, created: String, model: String, version: String },
    Message { message: Message },
    Result { tool_use_id: String, info: ResultInfo },
    Usage { record: Record },
    /// With `partial`, the snapshot holds only the results that changed after
    /// the file got them. A text that did not change is empty.
    Compaction {
        report: CompactionReport,
        snapshot: Conversation,
        #[serde(default)]
        partial: bool,
    },
    /// A renewal of the conversation, with the new conversation.
    // piton: ContextRenewal.safety
    Renewal {
        report: crate::renewal::RenewalReport,
        snapshot: Conversation,
        #[serde(default)]
        partial: bool,
    },
    /// A change of model, mode or other state, and notes for observation.
    Event { at: String, kind: String, detail: Value },
    /// The configuration of the harness: profile, model, parameters,
    /// prompt and tool fingerprints. A new one follows each change. It
    /// holds no credentials.
    Manifest { at: String, manifest: Value },
}

pub fn data_dir() -> PathBuf {
    std::env::var_os("PITON_CHAT_DATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_DATA_HOME").map(|d| PathBuf::from(d).join("piton").join("chat")))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share/piton/chat")))
        .unwrap_or_else(|| PathBuf::from(".piton-chat"))
}

/// The directory of the sessions of one project.
pub fn project_dir(root: &Path) -> PathBuf {
    let name = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "root".into());
    let name: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    let hash = piton_source::revision(root.to_string_lossy().as_bytes());
    data_dir().join("sessions").join(format!("{name}-{}", &hash[..8]))
}

/// The time now as `YYYY-MM-DDTHH:MM:SSZ`.
pub fn now() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    let days = secs.div_euclid(86_400);
    let rest = secs.rem_euclid(86_400);
    // The civil date from days since 1970-01-01 (Howard Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", rest / 3600, rest % 3600 / 60, rest % 60)
}

pub fn new_id() -> String {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let stamp = now().replace([':', '-'], "");
    let tail = piton_source::revision(format!("{nanos}-{}", std::process::id()).as_bytes());
    format!("{}-{}", &stamp[..15], &tail[..6])
}

pub struct Writer {
    pub id: String,
    pub path: PathBuf,
    file: std::fs::File,
    secrets: Vec<String>,
    /// The state of each result in the file: a hash of its text, and of all.
    known: BTreeMap<String, (u64, u64)>,
    _lock: Lock,
}

/// The locks of the sessions that this process writes, with a count of the
/// writers of each one. A reload opens the session again in the same
/// process, and that is permitted.
static LOCKS: std::sync::Mutex<BTreeMap<PathBuf, (std::fs::File, usize)>> = std::sync::Mutex::new(BTreeMap::new());

/// An advisory lock on a session file. One instance at a time writes a
/// session. The operating system releases the lock when the process ends.
// piton: Chat.sessions
struct Lock {
    path: PathBuf,
}

impl Lock {
    fn take(session: &Path) -> Result<Lock, String> {
        let path = session.with_extension("jsonl.lock");
        let mut locks = LOCKS.lock().unwrap();
        if let Some((_, count)) = locks.get_mut(&path) {
            *count += 1;
            return Ok(Lock { path });
        }
        let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
        match file.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => {
                let id = session.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                return Err(format!("the session {id} is open in another Piton Chat instance. Close it there, or start a new session."));
            }
            // A file system without locks: the session still opens.
            Err(std::fs::TryLockError::Error(_)) => {}
        }
        locks.insert(path.clone(), (file, 1));
        Ok(Lock { path })
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let mut locks = LOCKS.lock().unwrap();
        if let Some((_, count)) = locks.get_mut(&self.path) {
            *count -= 1;
            if *count == 0 {
                // The close of the file releases the lock. The file stays, so
                // that two instances always lock the same file.
                locks.remove(&self.path);
            }
        }
    }
}

fn state(info: &ResultInfo) -> (u64, u64) {
    use std::hash::{Hash, Hasher};
    let hash = |text: &str| {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        text.hash(&mut hasher);
        hasher.finish()
    };
    (hash(&info.full), hash(&serde_json::to_string(info).unwrap_or_default()))
}

impl Writer {
    /// Tells which results the file has. A resume calls it, because the writer
    /// did not write them.
    pub fn knows(&mut self, results: &BTreeMap<String, ResultInfo>) {
        self.known = results.iter().map(|(id, info)| (id.clone(), state(info))).collect();
    }

    /// The results that a snapshot must hold, because the file has another
    /// state of them. `None` when the file must get the whole snapshot.
    // piton: Chat.sessions
    fn changed(&self, results: &BTreeMap<String, ResultInfo>) -> Option<BTreeMap<String, ResultInfo>> {
        // A partial snapshot cannot say that a result is gone.
        if self.known.keys().any(|id| !results.contains_key(id)) {
            return None;
        }
        let mut out = BTreeMap::new();
        for (id, info) in results {
            let (text, whole) = state(info);
            let mut info = info.clone();
            match self.known.get(id) {
                Some((_, before)) if *before == whole => continue,
                Some((before, _)) if *before == text => info.full.clear(),
                // An empty text in the file means the earlier text.
                Some(_) if info.full.is_empty() => return None,
                _ => {}
            }
            out.insert(id.clone(), info);
        }
        Some(out)
    }

    pub fn create(root: &Path, model: &str, secrets: Vec<String>) -> Result<Writer, String> {
        let dir = project_dir(root);
        std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        let id = new_id();
        let path = dir.join(format!("{id}.jsonl"));
        let lock = Lock::take(&path)?;
        let file = open(&path)?;
        let mut writer = Writer { id: id.clone(), path, file, secrets, known: BTreeMap::new(), _lock: lock };
        writer.write(&Entry::Header {
            id,
            root: root.display().to_string(),
            created: now(),
            model: model.to_string(),
            version: crate::version().to_string(),
        })?;
        Ok(writer)
    }

    /// Continues an existing session file.
    /// A crash can leave the last line without its end. A new record then
    /// starts on a new line, so it does not join the damaged line.
    pub fn append(path: &Path, secrets: Vec<String>) -> Result<Writer, String> {
        let id = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let lock = Lock::take(path)?;
        let mut file = open(path)?;
        let ends_open = last_byte(path).is_some_and(|b| b != b'\n');
        if ends_open {
            file.write_all(b"\n").map_err(|e| format!("cannot write the session: {e}"))?;
        }
        Ok(Writer { id, path: path.to_path_buf(), file, secrets, known: BTreeMap::new(), _lock: lock })
    }

    pub fn write(&mut self, entry: &Entry) -> Result<(), String> {
        let mut line = match entry {
            Entry::Compaction { snapshot, .. } | Entry::Renewal { snapshot, .. } => {
                let mut value = serde_json::to_value(entry).map_err(|e| e.to_string())?;
                if let Some(changed) = self.changed(&snapshot.results) {
                    value["snapshot"]["results"] = serde_json::to_value(changed).map_err(|e| e.to_string())?;
                    value["partial"] = Value::Bool(true);
                }
                value.to_string()
            }
            entry => serde_json::to_string(entry).map_err(|e| e.to_string())?,
        };
        for secret in &self.secrets {
            if line.contains(secret.as_str()) {
                line = line.replace(secret.as_str(), "[REDACTED]");
            }
        }
        line.push('\n');
        self.file.write_all(line.as_bytes()).map_err(|e| format!("cannot write the session: {e}"))?;
        self.file.flush().map_err(|e| e.to_string())?;
        match entry {
            Entry::Compaction { snapshot, .. } | Entry::Renewal { snapshot, .. } => self.knows(&snapshot.results),
            Entry::Result { tool_use_id, info } => {
                self.known.insert(tool_use_id.clone(), state(info));
            }
            _ => {}
        }
        Ok(())
    }
}

fn open(path: &Path) -> Result<std::fs::File, String> {
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path).map_err(|e| format!("cannot open {}: {e}", path.display()))
}

/// The last byte of a file, without a read of the rest.
fn last_byte(path: &Path) -> Option<u8> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    file.seek(SeekFrom::End(-1)).ok()?;
    let mut byte = [0];
    file.read_exact(&mut byte).ok()?;
    Some(byte[0])
}

/// Gives each line of a session file that belongs to the conversation with
/// the user. The record of the implementation can be very large, and no
/// reader of the conversation needs it.
// piton: Chat.sessions
fn conversation_lines(path: &Path, mut take: impl FnMut(&[u8]) -> std::ops::ControlFlow<()>) -> std::io::Result<()> {
    let mut reader = std::io::BufReader::with_capacity(1 << 20, std::fs::File::open(path)?);
    let mut line = Vec::new();
    loop {
        // The start of a line shows its kind, so a skipped line uses no
        // memory.
        line.clear();
        if std::io::Read::take(&mut reader, 160).read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        let ended = line.ends_with(b"\n");
        if line.starts_with(br#"{"type":"event""#) && line.windows(IMPLEMENTATION.len()).any(|w| w == IMPLEMENTATION) {
            if !ended {
                skip_line(&mut reader)?;
            }
            continue;
        }
        if !ended {
            reader.read_until(b'\n', &mut line)?;
        }
        if !line.trim_ascii().is_empty() && take(&line).is_break() {
            return Ok(());
        }
    }
}

const IMPLEMENTATION: &[u8] = br#""kind":"implementation","#;

fn skip_line(reader: &mut impl BufRead) -> std::io::Result<()> {
    loop {
        let buffer = reader.fill_buf()?;
        if buffer.is_empty() {
            return Ok(());
        }
        // `split_inclusive` finds the end of the line in the buffer.
        let part = buffer.split_inclusive(|b| *b == b'\n').next().unwrap_or(buffer);
        let (used, ended) = (part.len(), part.ends_with(b"\n"));
        reader.consume(used);
        if ended {
            return Ok(());
        }
    }
}

/// True when the conversation of a session contains a text. The text is in
/// lower case.
pub fn mentions(path: &Path, text: &str) -> bool {
    let mut found = false;
    let _ = conversation_lines(path, |line| {
        found = String::from_utf8_lossy(line).to_lowercase().contains(text);
        if found { std::ops::ControlFlow::Break(()) } else { std::ops::ControlFlow::Continue(()) }
    });
    found
}

/// A session read back.
pub struct Loaded {
    pub id: String,
    pub root: String,
    pub model: String,
    pub created: String,
    pub conversation: Conversation,
    pub ledger: Ledger,
    pub events: Vec<(String, String)>,
    /// The title that the user gave, if any.
    pub title: Option<String>,
    /// The last manifest.
    pub manifest: Option<Value>,
    /// Lines that did not parse, such as a line that a crash cut.
    pub damaged: usize,
}

/// True when the provider of a manifest can read the signed reasoning of an
/// earlier one. Each Anthropic service reads that of the others.
// piton: ChatProviders.inference
pub fn reads_reasoning_of(now: &Value, before: &Value) -> bool {
    let same = |key: &str| now.get(key) == before.get(key);
    let anthropic = now.get("provider_kind").and_then(Value::as_str) == Some("anthropic");
    same("provider_kind") && (anthropic || same("provider"))
}

pub fn load(path: &Path) -> Result<Loaded, String> {
    read(path, false)
}

/// Reads a session. A brief read leaves out what a summary does not need.
fn read(path: &Path, brief: bool) -> Result<Loaded, String> {
    let mut loaded = Loaded {
        id: String::new(),
        root: String::new(),
        model: String::new(),
        created: String::new(),
        conversation: Conversation::default(),
        ledger: Ledger::default(),
        events: Vec::new(),
        title: None,
        manifest: None,
        damaged: 0,
    };
    let lines = conversation_lines(path, |line| {
        if brief && line.starts_with(br#"{"type":"result""#) {
            return std::ops::ControlFlow::Continue(());
        }
        match serde_json::from_slice::<Entry>(line) {
            Ok(Entry::Header { id, root, created, model, .. }) => {
                loaded.id = id;
                loaded.root = root;
                loaded.created = created;
                loaded.model = model;
            }
            Ok(Entry::Message { message }) => loaded.conversation.push(message),
            Ok(Entry::Result { tool_use_id, info }) => {
                loaded.conversation.results.insert(tool_use_id, info);
            }
            Ok(Entry::Usage { record }) => {
                loaded.model = record.model.clone();
                loaded.ledger.push(record);
            }
            Ok(Entry::Compaction { mut snapshot, partial, .. }) | Ok(Entry::Renewal { mut snapshot, partial, .. }) => {
                if partial {
                    let mut results = std::mem::take(&mut loaded.conversation.results);
                    for (id, mut info) in std::mem::take(&mut snapshot.results) {
                        if let Some(earlier) = results.get_mut(&id).filter(|_| info.full.is_empty()) {
                            info.full = std::mem::take(&mut earlier.full);
                        }
                        results.insert(id, info);
                    }
                    snapshot.results = results;
                }
                loaded.conversation = snapshot;
            }
            Ok(Entry::Manifest { manifest, .. }) => {
                // The file keeps the reasoning that a change of the model took
                // out of the conversation.
                if loaded.manifest.as_ref().is_some_and(|before| !reads_reasoning_of(&manifest, before)) {
                    loaded.conversation.strip_reasoning(true);
                }
                loaded.manifest = Some(manifest);
            }
            Ok(Entry::Event { kind, detail, .. }) => {
                if kind == "model" {
                    if let Some(model) = detail.as_str() {
                        loaded.model = model.to_string();
                    }
                }
                if kind == "title" {
                    loaded.title = detail.as_str().map(str::to_string).filter(|t| !t.is_empty());
                }
                if !brief {
                    loaded.events.push((kind, detail.to_string()));
                }
            }
            Err(_) => loaded.damaged += 1,
        }
        std::ops::ControlFlow::Continue(())
    });
    lines.map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    if loaded.id.is_empty() {
        return Err(format!("{} is not a Piton Chat session", path.display()));
    }
    // A crash can leave a call without a result.
    loaded.conversation.close_open_calls("the session ended before this call finished");
    // The file records each result before a later result supersedes it.
    loaded.conversation.rebuild();
    Ok(loaded)
}

#[derive(Debug, Clone)]
pub struct Summary {
    pub id: String,
    pub path: PathBuf,
    pub created: String,
    pub modified: std::time::SystemTime,
    pub model: String,
    pub first: String,
    pub messages: usize,
    pub title: Option<String>,
    /// The project root that the session belongs to.
    pub root: String,
    pub profile: Option<String>,
}

impl Summary {
    /// The title, or the first request, or a mark for an empty session.
    pub fn label(&self) -> &str {
        match self.title.as_deref() {
            Some(title) => title,
            None if self.first.trim().is_empty() => "(no messages)",
            None => &self.first,
        }
    }
}

/// The sessions of a project, newest first.
pub fn list(root: &Path) -> Vec<Summary> {
    list_dir(&project_dir(root))
}

/// The sessions of all projects, newest first.
pub fn list_all() -> Vec<Summary> {
    let Ok(entries) = std::fs::read_dir(data_dir().join("sessions")) else { return Vec::new() };
    let mut out: Vec<Summary> = entries.flatten().filter(|e| e.path().is_dir()).flat_map(|e| list_dir(&e.path())).collect();
    out.sort_by_key(|s| std::cmp::Reverse(s.modified));
    out
}

/// The roots of the projects that have sessions, newest first. It reads only
/// the first line of one file for each, because a session can be very large.
// piton: CodebaseImport.interface
pub fn projects() -> Vec<PathBuf> {
    use std::io::BufRead;
    let Ok(entries) = std::fs::read_dir(data_dir().join("sessions")) else { return Vec::new() };
    let mut newest: Vec<_> = entries.flatten().filter_map(|e| files(&e.path()).into_iter().next()).collect();
    newest.sort_by_key(|(time, _)| std::cmp::Reverse(*time));
    newest
        .into_iter()
        .filter_map(|(_, path)| {
            let mut line = String::new();
            std::io::BufReader::new(std::fs::File::open(path).ok()?).read_line(&mut line).ok()?;
            match serde_json::from_str(&line).ok()? {
                Entry::Header { root, .. } => Some(PathBuf::from(root)),
                _ => None,
            }
        })
        .collect()
}

/// Gives a session a title. The title is an event at the end of the file.
pub fn rename(path: &Path, title: &str) -> Result<(), String> {
    let mut writer = Writer::append(path, Vec::new())?;
    writer.write(&Entry::Event { at: now(), kind: "title".into(), detail: Value::String(title.trim().to_string()) })
}

/// Deletes a session file. The path must be a session file below the data
/// directory.
pub fn delete(path: &Path) -> Result<(), String> {
    let sessions = data_dir().join("sessions");
    let canonical = piton_compile::paths::canonicalize(&path).map_err(|e| format!("cannot find {}: {e}", path.display()))?;
    let base = piton_compile::paths::canonicalize(&sessions).map_err(|e| e.to_string())?;
    if !canonical.starts_with(&base) || canonical.extension().and_then(|e| e.to_str()) != Some("jsonl") {
        return Err(format!("{} is not a session file", path.display()));
    }
    std::fs::remove_file(&canonical).map_err(|e| format!("cannot delete {}: {e}", path.display()))?;
    let _ = std::fs::remove_file(canonical.with_extension("jsonl.lock"));
    Ok(())
}

/// The session files of a directory with their times, newest first.
fn files(dir: &Path) -> Vec<(std::time::SystemTime, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<_> = entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "jsonl"))
        .map(|e| (e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), e.path()))
        .collect();
    out.sort_by_key(|(time, _)| std::cmp::Reverse(*time));
    out
}

fn list_dir(dir: &Path) -> Vec<Summary> {
    files(dir).into_iter().filter_map(|(_, path)| summary(&path)).collect()
}

/// The summary of a session file. A file that did not change is not read
/// again. The lock also prevents two reads of one file at the same time.
fn summary(path: &Path) -> Option<Summary> {
    static KNOWN: std::sync::Mutex<std::collections::BTreeMap<PathBuf, (u64, Summary)>> = std::sync::Mutex::new(std::collections::BTreeMap::new());
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, summary)) = known.get(path).filter(|(size, s)| *size == meta.len() && s.modified == modified) {
        return Some(summary.clone());
    }
    let loaded = read(path, true).ok()?;
    let first = loaded
        .conversation
        .messages
        .iter()
        .find(|m| m.role == crate::provider::Role::User && !m.user_text().is_empty())
        .map(|m| m.user_text().lines().next().unwrap_or("").chars().take(80).collect())
        .unwrap_or_default();
    let summary = Summary {
        id: loaded.id,
        modified,
        path: path.to_path_buf(),
        created: loaded.created,
        model: loaded.model,
        first,
        messages: loaded.conversation.messages.len(),
        title: loaded.title,
        root: loaded.root,
        profile: loaded.manifest.as_ref().and_then(|m| m.get("profile")).and_then(Value::as_str).map(str::to_string),
    };
    known.insert(path.to_path_buf(), (meta.len(), summary.clone()));
    Some(summary)
}

/// Finds a session of the project by id, id prefix, or `last`.
pub fn find(root: &Path, id: &str) -> Result<Summary, String> {
    // The name of a file is its id, so only the files that match are read.
    let files = files(&project_dir(root));
    if id == "last" || id.is_empty() {
        return files.iter().find_map(|(_, path)| summary(path)).ok_or_else(|| "this project has no sessions".to_string());
    }
    let named = |path: &Path| path.file_stem().is_some_and(|s| s.to_string_lossy().starts_with(id));
    let matching: Vec<Summary> = files.iter().filter(|(_, path)| named(path)).filter_map(|(_, path)| summary(path)).collect();
    match matching.len() {
        0 => Err(format!("no session `{id}` for this project; `piton chat --sessions` lists them")),
        1 => Ok(matching.into_iter().next().unwrap()),
        n => Err(format!("`{id}` matches {n} sessions; give more of the id")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::{Block, Role};

    #[test]
    fn write_and_resume_without_secrets() {
        let data = std::env::temp_dir().join(format!("piton-chat-session-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        // Only this test of the crate reads the variable.
        std::env::set_var("PITON_CHAT_DATA", &data);
        let root = data.join("project");
        std::fs::create_dir_all(&root).unwrap();
        let mut writer = Writer::create(&root, "opus", vec!["supersecretvalue123".into()]).unwrap();
        writer.write(&Entry::Message { message: Message::user("use key supersecretvalue123 please") }).unwrap();
        writer
            .write(&Entry::Message { message: Message { role: Role::Assistant, content: vec![Block::ToolUse { id: "t".into(), name: "run".into(), input: serde_json::json!({}) }] } })
            .unwrap();
        // A crash cut the last line.
        std::fs::OpenOptions::new().append(true).open(&writer.path).unwrap().write_all(b"{\"type\":\"mess").unwrap();
        let text = std::fs::read_to_string(&writer.path).unwrap();
        assert!(!text.contains("supersecretvalue123"));
        let loaded = load(&writer.path).unwrap();
        assert_eq!(loaded.damaged, 1);
        assert_eq!(loaded.conversation.messages.len(), 3, "an open call gets a result");
        let found = find(&root, "last").unwrap();
        assert_eq!(found.id, writer.id);
        assert!(found.first.contains("[REDACTED]"));
        assert!(find(&data.join("other"), "last").is_err());
        rename(&writer.path, "Parser work").unwrap();
        assert_eq!(find(&root, "last").unwrap().label(), "Parser work");
        assert_eq!(list_all().len(), 1);
        // piton: Chat.permissions
        // A directory keeps the mode that the user chose in the interface.
        let start = |remember_mode, mode| {
            let options = crate::setup::Options { root: root.clone(), ephemeral: true, remember_mode, mode, ..Default::default() };
            crate::setup::start(&options, Some(std::sync::Arc::new(crate::provider::mock::Mock::new(Vec::new())))).unwrap().0
        };
        use crate::permissions::Mode;
        let first = start(true, None).policy.mode;
        assert_ne!(first, Mode::ReadOnly);
        start(false, None).set_mode(Mode::ReadOnly);
        assert_eq!(start(true, None).policy.mode, first, "a run without the interface keeps nothing");
        start(true, None).set_mode(Mode::ReadOnly);
        assert_eq!(start(true, None).policy.mode, Mode::ReadOnly);
        assert_eq!(start(true, Some(Mode::Ask)).policy.mode, Mode::Ask);
        assert_eq!(start(true, None).policy.mode, Mode::ReadOnly, "the argument is for one session");
        assert_eq!(start(false, None).policy.mode, first);
        assert_eq!(projects(), [PathBuf::from(&list_all()[0].root)]);
        delete(&writer.path).unwrap();
        assert!(find(&root, "last").is_err());
    }

    // piton: Chat.sessions
    /// A second instance cannot write a session that one instance writes.
    /// The same process can open it again, as a reload does.
    #[test]
    fn another_instance_cannot_write_an_open_session() {
        let dir = std::env::temp_dir().join(format!("piton-chat-lock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("locked.jsonl");
        // The lock of another process: a separate open of the lock file.
        let other = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(path.with_extension("jsonl.lock")).unwrap();
        other.try_lock().unwrap();
        let refused = Writer::append(&path, Vec::new()).err().unwrap();
        assert!(refused.contains("open in another Piton Chat instance"), "{refused}");
        other.unlock().unwrap();
        drop(other);
        let first = Writer::append(&path, Vec::new()).unwrap();
        let again = Writer::append(&path, Vec::new()).unwrap();
        let probe = std::fs::OpenOptions::new().write(true).open(path.with_extension("jsonl.lock")).unwrap();
        assert!(probe.try_lock().is_err(), "the session stays locked");
        drop((first, again));
        assert!(probe.try_lock().is_ok(), "the last writer releases the lock");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // piton: Chat.sessions
    /// Each snapshot adds only what changed, and a load gives the same
    /// conversation, also after a resume and after a result left it.
    #[test]
    fn a_snapshot_does_not_repeat_the_results() {
        let dir = std::env::temp_dir().join(format!("piton-chat-snapshots-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.jsonl");
        let _ = std::fs::remove_file(&path);
        let mut writer = Writer::append(&path, Vec::new()).unwrap();
        writer.write(&Entry::Header { id: "s".into(), root: "/p".into(), created: now(), model: "m".into(), version: "0".into() }).unwrap();
        let mut conversation = Conversation::default();
        let report: CompactionReport = serde_json::from_value(serde_json::json!({"reason": "r", "before_tokens": 1, "after_tokens": 1, "stubbed": 0, "summarized_messages": 0})).unwrap();
        let snapshot = |c: &Conversation| Entry::Compaction { report: report.clone(), snapshot: c.clone(), partial: false };
        let same = |c: &Conversation| assert_eq!(serde_json::to_value(&load(&path).unwrap().conversation.results).unwrap(), serde_json::to_value(&c.results).unwrap());
        for n in 0..20 {
            let id = format!("t{n}");
            conversation.record(&id, "read", "read", &format!("{n} {}", "x".repeat(50_000)), Vec::new());
            writer.write(&Entry::Result { tool_use_id: id.clone(), info: conversation.results[&id].clone() }).unwrap();
            conversation.results.get_mut(&id).unwrap().stubbed = true;
            writer.write(&snapshot(&conversation)).unwrap();
        }
        assert!(std::fs::metadata(&path).unwrap().len() < 1_100_000, "the file holds each text once");
        same(&conversation);
        let mut writer = Writer::append(&path, Vec::new()).unwrap();
        writer.knows(&load(&path).unwrap().conversation.results);
        let before = std::fs::metadata(&path).unwrap().len();
        conversation.results.get_mut("t3").unwrap().full = "changed".into();
        writer.write(&snapshot(&conversation)).unwrap();
        assert!(std::fs::metadata(&path).unwrap().len() < before + 2_000);
        same(&conversation);
        conversation.results.get_mut("t4").unwrap().full.clear();
        writer.write(&snapshot(&conversation)).unwrap();
        same(&conversation);
        conversation.results.remove("t5");
        writer.write(&snapshot(&conversation)).unwrap();
        same(&conversation);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // piton: Chat.sessions
    /// A load, a summary and a search skip the record of an implementation,
    /// also when it is larger than the read buffer or the file ends in it.
    #[test]
    fn the_implementation_record_is_not_loaded() {
        let dir = std::env::temp_dir().join(format!("piton-chat-record-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("large.jsonl");
        let _ = std::fs::remove_file(&path);
        let mut writer = Writer::append(&path, Vec::new()).unwrap();
        let event = |kind: &str, detail: &str| Entry::Event { at: now(), kind: kind.into(), detail: Value::String(detail.into()) };
        let message = |text: &str| Entry::Message { message: Message { role: Role::User, content: vec![Block::Text { text: text.into() }] } };
        writer.write(&Entry::Header { id: "large".into(), root: "/p".into(), created: now(), model: "m".into(), version: "0".into() }).unwrap();
        writer.write(&message("Build the editor. \"kind\":\"implementation\",")).unwrap();
        writer.write(&event("implementation", &"needle ".repeat(400_000))).unwrap();
        writer.write(&event("implementation_end", "kept")).unwrap();
        writer.write(&message("Add undo.")).unwrap();
        writer.write(&event("implementation", "x")).unwrap();
        let loaded = load(&path).unwrap();
        assert_eq!((loaded.conversation.messages.len(), loaded.damaged), (2, 0));
        assert_eq!(loaded.events.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), ["implementation_end"]);
        assert!(mentions(&path, "add undo") && !mentions(&path, "needle"));
        let found = summary(&path).unwrap();
        assert!(found.messages == 2 && found.first.starts_with("Build the editor."));
        // A changed file is read again, and a cut line gets its end.
        writer.file.write_all(b"{\"type\":\"event\",\"at\":\"\",\"kind\":\"implementation\",").unwrap();
        Writer::append(&path, Vec::new()).unwrap().write(&message("Third.")).unwrap();
        assert_eq!(summary(&path).unwrap().messages, 3);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // piton: ChatProviders.inference
    #[test]
    fn signed_reasoning_stays_with_the_provider_that_can_read_it() {
        let of = |provider: &str, kind: &str| serde_json::json!({"provider": provider, "provider_kind": kind});
        assert!(reads_reasoning_of(&of("bedrock", "anthropic"), &of("anthropic", "anthropic")));
        assert!(!reads_reasoning_of(&of("xai", "xai"), &of("openai", "openai")));
        let path = std::env::temp_dir().join(format!("piton-chat-reasoning-{}.jsonl", std::process::id()));
        let signed = |s: &str| Entry::Message {
            message: Message { role: Role::Assistant, content: vec![Block::Thinking { text: s.into(), signature: Some(s.into()) }, Block::Text { text: s.into() }] },
        };
        let entries = [
            Entry::Header { id: "x".into(), root: "/".into(), created: String::new(), model: String::new(), version: String::new() },
            Entry::Manifest { at: String::new(), manifest: of("openai", "openai") },
            signed("old"),
            Entry::Manifest { at: String::new(), manifest: of("xai", "xai") },
            signed("new"),
        ];
        std::fs::write(&path, entries.iter().map(|e| serde_json::to_string(e).unwrap() + "\n").collect::<String>()).unwrap();
        let loaded = load(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let blocks: Vec<usize> = loaded.conversation.messages.iter().map(|m| m.content.len()).collect();
        assert_eq!(blocks, [1, 2], "the old provider's reasoning is gone, the new one's stays");
    }
}
