//! API keys.
//!
//! A key comes from one of four sources. The first source that has a key
//! for the provider wins:
//!
//! 1. the session: a key that the user entered for this run only;
//! 2. the system keyring, through the Secret Service (`secret-tool`);
//! 3. the credential file `credentials.toml`, only when the user chose it;
//! 4. the environment variable of the provider.
//!
//! The user file records which store holds the key of a provider, in its
//! `[credentials]` table. It never holds a key. A project file cannot have
//! that table.
//!
//! Each stored key is bound to the endpoint of its provider. When the
//! endpoint changes, the stored key does not apply. Thus a changed URL
//! cannot send the key to another server.
//!
//! A key never goes into the environment of a command, a session file, a
//! manifest or a request log. Tool output that holds a key is redacted.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use crate::config::ProviderConfig;

/// Where a key is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Store {
    Keyring,
    File,
}

impl Store {
    pub fn as_str(self) -> &'static str {
        match self {
            Store::Keyring => "keyring",
            Store::File => "file",
        }
    }

    pub fn parse(text: &str) -> Option<Store> {
        match text {
            "keyring" => Some(Store::Keyring),
            "file" => Some(Store::File),
            _ => None,
        }
    }
}

/// Where the key in use came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Session,
    Keyring,
    File,
    Env(String),
}

impl Source {
    pub fn label(&self) -> String {
        match self {
            Source::Session => "entered for this session".into(),
            Source::Keyring => "system keyring".into(),
            Source::File => "credential file".into(),
            Source::Env(name) => format!("environment variable {name}"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Resolved {
    pub key: String,
    pub source: Source,
    /// True for an Anthropic token that goes in an Authorization header.
    pub bearer: bool,
}

/// Keys of this session, by provider: the endpoint and the key.
static SESSION: Mutex<BTreeMap<String, (String, String)>> = Mutex::new(BTreeMap::new());
/// Keys read from a store, by provider and endpoint. A lookup in the
/// keyring runs a program, so each one runs once.
static CACHE: Mutex<BTreeMap<(String, String), Option<String>>> = Mutex::new(BTreeMap::new());

/// The credential file, next to the user configuration.
pub fn file_path() -> PathBuf {
    crate::config::user_path().with_file_name("credentials.toml")
}

/// True when the system keyring can store a key.
// piton: ChatProviders.credentials
pub fn keyring_available() -> bool {
    static AVAILABLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        if cfg!(not(target_os = "linux")) || std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
            return false;
        }
        if !std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join("secret-tool").is_file())) {
            return false;
        }
        // A program on the bus must answer for the Secret Service. The lookup
        // of an entry that does not exist fails with no message. Without a
        // service, secret-tool fails with a message.
        keyring_answers(secret_tool(&["lookup", "service", "piton-chat", "probe", "none"], None))
    })
}

/// True when the result of a probe lookup shows a Secret Service.
fn keyring_answers(result: Result<String, String>) -> bool {
    match result {
        Ok(_) => true,
        Err(error) => error == "secret-tool failed: ",
    }
}

/// Runs `secret-tool` with a time limit. A locked keyring can ask for a
/// password, and the harness must not wait for it without end.
fn secret_tool(args: &[&str], input: Option<&str>) -> Result<String, String> {
    use std::io::Write;
    let mut child = std::process::Command::new("secret-tool")
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|error| format!("cannot start secret-tool: {error}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        // The key goes through standard input, never through an argument.
        let _ = stdin.write_all(input.unwrap_or("").as_bytes());
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if std::time::Instant::now() < deadline => std::thread::sleep(std::time::Duration::from_millis(20)),
            Ok(None) => {
                let _ = child.kill();
                return Err("the keyring did not answer in 15 seconds (is it locked?)".into());
            }
            Err(error) => return Err(error.to_string()),
        }
    }
    let output = child.wait_with_output().map_err(|error| error.to_string())?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    } else {
        Err(format!("secret-tool failed: {}", String::from_utf8_lossy(&output.stderr).trim()))
    }
}

fn keyring_attributes<'a>(name: &'a str, endpoint: &'a str) -> Vec<&'a str> {
    vec!["service", "piton-chat", "provider", name, "endpoint", endpoint]
}

fn read_file() -> BTreeMap<String, BTreeMap<String, String>> {
    std::fs::read_to_string(file_path()).ok().and_then(|text| toml::from_str(&text).ok()).unwrap_or_default()
}

fn write_file(entries: &BTreeMap<String, BTreeMap<String, String>>) -> Result<(), String> {
    let path = file_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    let text = format!(
        "# Piton Chat API keys, in plain text. Only your user can read this file.\n# Any program that runs as you can read it, and a backup can copy it.\n{}",
        toml::to_string(entries).map_err(|error| error.to_string())?
    );
    let staging = path.with_extension(format!("toml.piton-{}", std::process::id()));
    {
        use std::io::Write;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            // The mode applies at creation, so the key is never readable
            // by others, also not for a moment.
            options.mode(0o600);
        }
        let mut file = options.open(&staging).map_err(|error| format!("cannot write {}: {error}", staging.display()))?;
        file.write_all(text.as_bytes()).map_err(|error| error.to_string())?;
    }
    std::fs::rename(&staging, &path).map_err(|error| {
        let _ = std::fs::remove_file(&staging);
        format!("cannot replace {}: {error}", path.display())
    })
}

fn lookup(name: &str, provider: &ProviderConfig, store: Store) -> Option<String> {
    let id = (format!("{}:{name}", store.as_str()), provider.base_url.clone());
    if let Some(found) = CACHE.lock().unwrap().get(&id) {
        return found.clone();
    }
    let found = match store {
        Store::Keyring if keyring_available() => {
            secret_tool(&[&["lookup"][..], &keyring_attributes(name, &provider.base_url)].concat(), None).ok().map(|text| text.trim().to_string()).filter(|key| !key.is_empty())
        }
        Store::Keyring => None,
        Store::File => read_file()
            .get(name)
            .filter(|entry| entry.get("endpoint") == Some(&provider.base_url))
            .and_then(|entry| entry.get("key").cloned())
            .filter(|key| !key.is_empty()),
    };
    CACHE.lock().unwrap().insert(id, found.clone());
    found
}

/// The key of a provider and its source, or `None`.
pub fn resolve(name: &str, provider: &ProviderConfig, store: Option<Store>) -> Option<Resolved> {
    let anthropic = provider.protocol == "anthropic";
    if let Some((endpoint, key)) = SESSION.lock().unwrap().get(name) {
        if *endpoint == provider.base_url {
            return Some(Resolved { key: key.clone(), source: Source::Session, bearer: false });
        }
    }
    if let Some(store) = store {
        if let Some(key) = lookup(name, provider, store) {
            let source = if store == Store::Keyring { Source::Keyring } else { Source::File };
            return Some(Resolved { key, source, bearer: false });
        }
    }
    let env = |var: &str| std::env::var(var).ok().filter(|v| !v.is_empty());
    if !provider.api_key_env.is_empty() {
        if let Some(key) = env(&provider.api_key_env) {
            return Some(Resolved { key, source: Source::Env(provider.api_key_env.clone()), bearer: false });
        }
        if anthropic && provider.api_key_env == "ANTHROPIC_API_KEY" {
            if let Some(token) = env("ANTHROPIC_AUTH_TOKEN") {
                return Some(Resolved { key: token, source: Source::Env("ANTHROPIC_AUTH_TOKEN".into()), bearer: true });
            }
        }
    }
    None
}

/// Where a new key goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Session,
    Keyring,
    File,
}

/// Keeps a key. A session key is in memory only. A key in a store also
/// needs its store in the `[credentials]` table, which the caller writes.
pub fn save(name: &str, provider: &ProviderConfig, key: &str, target: Target) -> Result<(), String> {
    let key = key.trim();
    if key.is_empty() {
        return Err("the key is empty".into());
    }
    match target {
        Target::Session => {
            SESSION.lock().unwrap().insert(name.to_string(), (provider.base_url.clone(), key.to_string()));
        }
        Target::Keyring => {
            if !keyring_available() {
                return Err("no system keyring is available".into());
            }
            let label = format!("--label=Piton Chat: {name}");
            let args = [&["store", label.as_str()][..], &keyring_attributes(name, &provider.base_url)].concat();
            secret_tool(&args, Some(key))?;
            // The key is in the keyring now, so this session does not
            // need a copy of its own.
            SESSION.lock().unwrap().remove(name);
        }
        Target::File => {
            let mut entries = read_file();
            entries.insert(name.to_string(), BTreeMap::from([("endpoint".to_string(), provider.base_url.clone()), ("key".to_string(), key.to_string())]));
            write_file(&entries)?;
            SESSION.lock().unwrap().remove(name);
        }
    }
    forget(name);
    Ok(())
}

/// Removes the key of a provider from the session, the keyring and the
/// file. The environment variable stays: the harness cannot change it.
pub fn remove(name: &str) -> Result<(), String> {
    SESSION.lock().unwrap().remove(name);
    let mut problems = Vec::new();
    if keyring_available() {
        // secret-tool clear fails with no message when no entry matches.
        // That is not a problem: the keyring then has no key to remove.
        match secret_tool(&["clear", "service", "piton-chat", "provider", name], None) {
            Err(error) if error != "secret-tool failed: " => problems.push(error),
            _ => {}
        }
    }
    let mut entries = read_file();
    if entries.remove(name).is_some() {
        if let Err(error) = write_file(&entries) {
            problems.push(error);
        }
    }
    forget(name);
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("; "))
    }
}

/// Keeps a key in a store and removes the other copies of the provider.
/// A failure to remove an old copy does not stop the save. The result then
/// holds a warning. A session key does not remove the stored copies.
// piton: ChatProviders.credentials
pub fn replace(name: &str, provider: &ProviderConfig, key: &str, target: Target) -> Result<Option<String>, String> {
    let warning = match target {
        Target::Session => None,
        Target::Keyring | Target::File => remove(name).err(),
    };
    save(name, provider, key, target)?;
    Ok(warning.map(|problem| format!("an old copy of the key stays: {problem}")))
}

/// Forgets the cached lookups of a provider, so the next lookup reads the
/// store again.
fn forget(name: &str) {
    CACHE.lock().unwrap().retain(|(id, _), _| id.split_once(':').map(|(_, n)| n) != Some(name));
}

/// A short view of a key that shows only its end: `••••3f9a`.
pub fn masked(key: &str) -> String {
    let tail: String = key.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
    format!("••••{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keyring_is_available_only_when_a_secret_service_answers() {
        assert!(keyring_answers(Ok(String::new())), "a found entry shows a service");
        assert!(keyring_answers(Err("secret-tool failed: ".into())), "no entry and no message shows a service");
        assert!(!keyring_answers(Err("secret-tool failed: secret-tool: The name is not activatable".into())));
        assert!(!keyring_answers(Err("cannot start secret-tool: not found".into())));
        assert!(!keyring_answers(Err("the keyring did not answer in 15 seconds (is it locked?)".into())));
    }

    #[test]
    fn session_keys_are_bound_to_the_endpoint() {
        let mut provider = ProviderConfig { protocol: "openai".into(), base_url: "https://a.example/v1".into(), api_key_env: String::new(), headers: Default::default(), kind: None };
        save("bound-test", &provider, " sk-test-1234 \n", Target::Session).unwrap();
        let found = resolve("bound-test", &provider, None).unwrap();
        assert_eq!((found.key.as_str(), found.source), ("sk-test-1234", Source::Session));
        provider.base_url = "https://b.example/v1".into();
        assert!(resolve("bound-test", &provider, None).is_none(), "another endpoint gets no key");
        SESSION.lock().unwrap().remove("bound-test");
        assert_eq!(masked("sk-test-1234"), "••••1234");
    }
}
