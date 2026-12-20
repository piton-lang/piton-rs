//! The disk cache of web research, shared by the projects, sessions and
//! processes of the user.
//!
//! Each entry is one JSON file below the cache directory of Piton. A write
//! goes to a temporary file first and then replaces the entry, so that a
//! reader never sees half of an entry. A read updates the modification
//! time, and the entries with the oldest time go first when the cache is
//! larger than its limit.

// piton: WebResearch.cache

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// The kinds of entry, each in its own directory.
pub const DOCUMENTS: &str = "documents";
pub const SEARCHES: &str = "searches";

/// The seconds since the Unix epoch.
pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// A disk cache, or a cache without a disk for tests.
pub struct Store {
    dir: Option<PathBuf>,
    limit: AtomicU64,
}

impl Store {
    /// The cache of the user: `$XDG_CACHE_HOME/piton/web`, else
    /// `~/.cache/piton/web`. Without a usable directory, it keeps nothing.
    pub fn open(limit: u64) -> Store {
        let base = std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")));
        let dir = base.map(|b| b.join("piton").join("web")).filter(|dir| make_private_dir(dir).is_ok());
        Store { dir, limit: AtomicU64::new(limit) }
    }

    /// A cache in a given directory.
    pub fn at(dir: &Path, limit: u64) -> Store {
        let dir = make_private_dir(dir).ok().map(|_| dir.to_path_buf());
        Store { dir, limit: AtomicU64::new(limit) }
    }

    /// A cache that keeps nothing.
    pub fn memory() -> Store {
        Store { dir: None, limit: AtomicU64::new(0) }
    }

    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    pub fn set_limit(&self, limit: u64) {
        self.limit.store(limit, Ordering::Relaxed);
    }

    fn path(&self, kind: &str, key: &str) -> Option<PathBuf> {
        Some(self.dir.as_ref()?.join(kind).join(format!("{:016x}.json", fnv(key))))
    }

    /// The entry of a key, when it exists and is valid.
    pub fn load<T: DeserializeOwned>(&self, kind: &str, key: &str) -> Option<Entry<T>> {
        let path = self.path(kind, key)?;
        let bytes = std::fs::read(&path).ok()?;
        let entry: Entry<T> = serde_json::from_slice(&bytes).ok()?;
        if entry.key != key {
            return None;
        }
        if let Ok(file) = std::fs::File::options().write(true).open(&path) {
            let _ = file.set_modified(SystemTime::now());
        }
        Some(entry)
    }

    /// Writes the entry of a key. A failure only loses the entry.
    pub fn save<T: Serialize>(&self, kind: &str, key: &str, value: &T, fresh_until: u64) {
        let Some(path) = self.path(kind, key) else { return };
        let Ok(bytes) = serde_json::to_vec(&EntryRef { key, fresh_until, value }) else { return };
        let Some(parent) = path.parent() else { return };
        if make_private_dir(parent).is_err() {
            return;
        }
        let temporary = parent.join(format!(".{}.{}.tmp", path.file_name().and_then(|n| n.to_str()).unwrap_or("entry"), std::process::id()));
        if std::fs::write(&temporary, &bytes).is_ok() && std::fs::rename(&temporary, &path).is_ok() {
            self.evict();
        } else {
            let _ = std::fs::remove_file(&temporary);
        }
    }

    /// The count and the bytes of the entries.
    pub fn size(&self) -> (usize, u64) {
        let files = self.files();
        (files.len(), files.iter().map(|(_, size, _)| size).sum())
    }

    /// Removes each entry. It returns the count.
    pub fn clear(&self) -> usize {
        let files = self.files();
        files.iter().filter(|(path, _, _)| std::fs::remove_file(path).is_ok()).count()
    }

    fn files(&self) -> Vec<(PathBuf, u64, SystemTime)> {
        let Some(dir) = &self.dir else { return Vec::new() };
        let mut files = Vec::new();
        for kind in [DOCUMENTS, SEARCHES] {
            let Ok(entries) = std::fs::read_dir(dir.join(kind)) else { continue };
            for entry in entries.flatten() {
                let Ok(meta) = entry.metadata() else { continue };
                if meta.is_file() && entry.path().extension().is_some_and(|e| e == "json") {
                    files.push((entry.path(), meta.len(), meta.modified().unwrap_or(UNIX_EPOCH)));
                }
            }
        }
        files
    }

    /// Removes the entries used least recently until the cache fits its
    /// limit.
    fn evict(&self) {
        let limit = self.limit.load(Ordering::Relaxed);
        let mut files = self.files();
        let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
        if total <= limit {
            return;
        }
        files.sort_by_key(|(_, _, modified)| *modified);
        for (path, size, _) in files {
            if total <= limit {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(size);
            }
        }
    }

    /// The cooldowns of the search providers, shared by the processes.
    pub fn cooldowns(&self) -> Cooldowns {
        let mut map = std::collections::BTreeMap::new();
        if let Some(path) = self.cooldown_path() {
            if let Ok(bytes) = std::fs::read(&path) {
                map = serde_json::from_slice(&bytes).unwrap_or_default();
            }
        }
        let now = now();
        map.retain(|_, cooldown: &mut Cooldown| cooldown.until > now);
        map
    }

    /// Writes the cooldowns. A concurrent writer can win; the next failure
    /// records its cooldown again.
    pub fn save_cooldowns(&self, cooldowns: &Cooldowns) {
        let Some(path) = self.cooldown_path() else { return };
        let Ok(bytes) = serde_json::to_vec_pretty(cooldowns) else { return };
        let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
        if std::fs::write(&temporary, bytes).is_err() || std::fs::rename(&temporary, &path).is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
    }

    fn cooldown_path(&self) -> Option<PathBuf> {
        Some(self.dir.as_ref()?.join("providers.json"))
    }
}

/// A stored entry: its key, when it stops being fresh, and its value.
#[derive(Deserialize)]
pub struct Entry<T> {
    pub key: String,
    pub fresh_until: u64,
    pub value: T,
}

#[derive(Serialize)]
struct EntryRef<'a, T> {
    key: &'a str,
    fresh_until: u64,
    value: &'a T,
}

/// When a provider can try again, and why it waits.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Cooldown {
    pub until: u64,
    pub reason: String,
}

/// The cooldowns by provider name.
pub type Cooldowns = std::collections::BTreeMap<String, Cooldown>;

/// A wait as text, such as "in 4 min".
pub fn wait_text(until: u64) -> String {
    let seconds = until.saturating_sub(now());
    match seconds {
        0..=59 => format!("in {seconds} s"),
        60..=5399 => format!("in {} min", seconds.div_ceil(60)),
        _ => format!("in {:.1} h", seconds as f64 / 3600.0),
    }
}

/// A duration as text, such as "3 h".
pub fn age_text(age: Duration) -> String {
    let seconds = age.as_secs();
    match seconds {
        0..=119 => format!("{seconds} s"),
        120..=7199 => format!("{} min", seconds / 60),
        7200..=172_799 => format!("{} h", seconds / 3600),
        _ => format!("{} days", seconds / 86_400),
    }
}

fn make_private_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// The FNV-1a hash of a key, for the file name of its entry. The entry
/// also stores the key, so a collision only misses the cache.
fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporary(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("piton-web-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn entries_survive_and_the_oldest_go_first() {
        let dir = temporary("lru");
        let store = Store::at(&dir, 10_000);
        store.save(DOCUMENTS, "a", &"x".repeat(4000), 1);
        std::thread::sleep(Duration::from_millis(20));
        store.save(DOCUMENTS, "b", &"y".repeat(4000), 2);
        std::thread::sleep(Duration::from_millis(20));
        // A read makes `a` the most recent entry.
        let a: Entry<String> = store.load(DOCUMENTS, "a").unwrap();
        assert_eq!(a.fresh_until, 1);
        std::thread::sleep(Duration::from_millis(20));
        store.save(DOCUMENTS, "c", &"z".repeat(4000), 3);
        assert!(store.load::<String>(DOCUMENTS, "b").is_none(), "the least recently used entry went");
        assert!(store.load::<String>(DOCUMENTS, "a").is_some() && store.load::<String>(DOCUMENTS, "c").is_some());
        // Another process sees the same entries.
        let other = Store::at(&dir, 10_000);
        assert_eq!(other.size().0, 2);
        assert_eq!(other.clear(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cooldowns_are_shared_and_expire() {
        let dir = temporary("cooldowns");
        let store = Store::at(&dir, 1000);
        let mut cooldowns = Cooldowns::new();
        cooldowns.insert("exa".into(), Cooldown { until: now() + 60, reason: "rate limited".into() });
        cooldowns.insert("brave".into(), Cooldown { until: now() - 1, reason: "old".into() });
        store.save_cooldowns(&cooldowns);
        let seen = Store::at(&dir, 1000).cooldowns();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen["exa"].reason, "rate limited");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
