//! Web research: search, retrieval and search within a page.
//!
//! [`Research`] holds what the web tools of a session share: the settings,
//! the HTTP clients, the cache of documents and search results, the search
//! provider in use and the usage. Both contexts of the workflow use the same
//! instance. The cache has two levels: memory for the session, and a disk
//! [`store::Store`] for the user. It holds documents and results, never
//! messages, so it carries no conversation across the boundary.

// piton: WebResearch

pub mod extract;
pub mod net;
pub mod search;
pub mod store;

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::OnceCell;

use piton_chat_provider::config::ProviderConfig;
pub use extract::Kind;
pub use search::{Failure, Freshness, Problem, Provider, Query, Route};
use store::{now, Store};

/// The longest body of one retrieval.
pub const MAX_BODY: usize = 5 * 1024 * 1024;
/// The time limit of one retrieval.
pub const TIMEOUT: Duration = Duration::from_secs(30);
/// The most redirects of one retrieval.
pub const MAX_REDIRECTS: usize = 5;
/// The most entries of each kind in memory.
const MAX_MEMORY: usize = 200;
/// How long a document that names an exact version stays fresh.
const VERSIONED: u64 = 30 * 86_400;
/// The shortest time that a document stays fresh.
const MIN_FRESH: u64 = 300;

/// Who decides on web research.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// The web tools are absent.
    Off,
    /// The user approves the first search and the first retrieval of each site.
    Ask,
    /// Research runs without a question.
    #[default]
    Auto,
}

impl Mode {
    pub fn parse(text: &str) -> Option<Mode> {
        match text.trim().to_ascii_lowercase().as_str() {
            "off" | "disabled" | "none" => Some(Mode::Off),
            "ask" => Some(Mode::Ask),
            "auto" | "on" => Some(Mode::Auto),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Off => "off",
            Mode::Ask => "ask",
            Mode::Auto => "auto",
        }
    }

    /// The order of permission: a lower rank permits less.
    pub fn rank(self) -> u8 {
        match self {
            Mode::Off => 0,
            Mode::Ask => 1,
            Mode::Auto => 2,
        }
    }
}

/// The `[web]` table of the user file.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct WebConfig {
    pub mode: Option<Mode>,
    /// `auto`, `none` or the name of one provider.
    pub provider: Option<String>,
    /// The order of automatic selection.
    pub priority: Option<Vec<String>>,
    /// A selected provider fails over to the others.
    pub fallback: Option<bool>,
    /// Automatic selection can use providers that charge.
    pub paid: Option<bool>,
    /// The default count of results.
    pub results: Option<usize>,
    /// How long a document without cache headers stays fresh.
    pub cache_hours: Option<u64>,
    /// How long search results stay fresh.
    pub search_cache_minutes: Option<u64>,
    /// The largest size of the disk cache.
    pub cache_mb: Option<u64>,
    /// The cost of one search in US dollars by provider, instead of the
    /// estimate.
    pub cost_per_search: BTreeMap<String, f64>,
    /// Custom base URLs by provider. SearXNG needs one.
    pub endpoints: BTreeMap<String, String>,
}

/// Which provider searches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selection {
    /// The first ready provider of the priority list.
    Auto,
    /// One provider, which the user selected.
    One(Provider),
    /// No search; retrieval still works.
    None,
}

impl Selection {
    pub fn parse(text: &str) -> Option<Selection> {
        match text.trim().to_ascii_lowercase().as_str() {
            "auto" | "automatic" | "" => Some(Selection::Auto),
            "none" | "off" => Some(Selection::None),
            other => Provider::parse(other).map(Selection::One),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Selection::Auto => "auto",
            Selection::None => "none",
            Selection::One(provider) => provider.as_str(),
        }
    }
}

/// The web settings in effect.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub mode: Mode,
    pub selection: Selection,
    pub priority: Vec<Provider>,
    pub fallback: bool,
    pub paid: bool,
    pub results: usize,
    pub document_ttl: Duration,
    pub search_ttl: Duration,
    pub cache_bytes: u64,
    pub costs: BTreeMap<Provider, f64>,
    pub endpoints: BTreeMap<Provider, String>,
    /// The stores of the keys, from the user file.
    pub key_stores: BTreeMap<Provider, piton_chat_provider::credentials::Store>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            mode: Mode::Auto,
            selection: Selection::Auto,
            priority: Provider::ALL.to_vec(),
            fallback: false,
            paid: false,
            results: 5,
            document_ttl: Duration::from_secs(24 * 3600),
            search_ttl: Duration::from_secs(3600),
            cache_bytes: 256 * 1024 * 1024,
            costs: BTreeMap::new(),
            endpoints: BTreeMap::new(),
            key_stores: BTreeMap::new(),
        }
    }
}

/// The state of one provider, for the settings view.
#[derive(Debug, Clone)]
pub struct ProviderState {
    pub provider: Provider,
    /// The key, masked, with its source; `None` without a key.
    pub key: Option<String>,
    pub paid: bool,
    pub cost: Option<f64>,
    /// Why it cannot search now, or `None` when it can.
    pub problem: Option<String>,
    pub cooldown: Option<store::Cooldown>,
    pub current: bool,
}

impl Settings {
    /// The settings from the user file and the project file. A project can
    /// make the mode stricter, never looser. Notes say what was refused.
    pub fn resolve(user: &WebConfig, project_mode: Option<Mode>, stores: &BTreeMap<String, piton_chat_provider::credentials::Store>, notes: &mut Vec<String>) -> Settings {
        let mut settings = Settings { mode: user.mode.unwrap_or_default(), ..Settings::default() };
        if let Some(mode) = project_mode {
            if mode.rank() <= settings.mode.rank() {
                if mode != settings.mode {
                    notes.push(format!("the project sets web research to {}", mode.as_str()));
                }
                settings.mode = mode;
            } else {
                notes.push(format!("the project asks for web research {}, which permits more than the user setting {}; the user setting stays", mode.as_str(), settings.mode.as_str()));
            }
        }
        let names = "auto, none, tinyfish, exa, tavily, brave or searxng";
        if let Some(name) = &user.provider {
            match Selection::parse(name) {
                Some(selection) => settings.selection = selection,
                None => notes.push(format!("web.provider is `{name}`, not {names}; automatic selection applies")),
            }
        }
        if let Some(priority) = &user.priority {
            let mut list = Vec::new();
            for name in priority {
                match Provider::parse(name) {
                    Some(provider) if !list.contains(&provider) => list.push(provider),
                    Some(_) => {}
                    None => notes.push(format!("web.priority names `{name}`, which is not a search provider")),
                }
            }
            settings.priority = list;
        }
        settings.fallback = user.fallback.unwrap_or(false);
        settings.paid = user.paid.unwrap_or(false);
        if let Some(results) = user.results {
            settings.results = results.clamp(1, 20);
        }
        if let Some(hours) = user.cache_hours {
            settings.document_ttl = Duration::from_secs(hours.saturating_mul(3600));
        }
        if let Some(minutes) = user.search_cache_minutes {
            settings.search_ttl = Duration::from_secs(minutes.saturating_mul(60));
        }
        if let Some(mb) = user.cache_mb {
            settings.cache_bytes = mb.saturating_mul(1024 * 1024);
        }
        for (name, cost) in &user.cost_per_search {
            match Provider::parse(name) {
                Some(provider) if *cost >= 0.0 => {
                    settings.costs.insert(provider, *cost);
                }
                _ => notes.push(format!("web.cost_per_search.{name} is not used")),
            }
        }
        for (name, endpoint) in &user.endpoints {
            match Provider::parse(name) {
                Some(provider) if url::Url::parse(endpoint).is_ok() => {
                    settings.endpoints.insert(provider, endpoint.trim().to_string());
                }
                _ => notes.push(format!("web.endpoints.{name} is not a provider with a valid URL")),
            }
        }
        for provider in Provider::ALL {
            if let Some(store) = stores.get(&provider.credential_name()) {
                settings.key_stores.insert(provider, *store);
            }
        }
        if settings.selection == Selection::One(Provider::Searxng) && !settings.endpoints.contains_key(&Provider::Searxng) {
            notes.push("web.provider is searxng, but web.endpoints.searxng names no SearXNG instance".into());
        }
        settings
    }

    /// The endpoint of the keyed API of a provider: the custom one, else
    /// the default.
    pub fn endpoint(&self, provider: Provider) -> Option<String> {
        self.endpoints.get(&provider).cloned().or_else(|| provider.keyed_endpoint().map(str::to_string))
    }

    /// The provider entry for the credential store. The key is bound to
    /// the endpoint, so a changed endpoint does not get the stored key.
    pub fn credential_config(&self, provider: Provider) -> ProviderConfig {
        ProviderConfig {
            protocol: "search".into(),
            base_url: self.endpoint(provider).unwrap_or_default(),
            api_key_env: provider.key_env().unwrap_or("").to_string(),
            headers: Default::default(),
            kind: None,
        }
    }

    /// The key of a provider and its source.
    pub fn key(&self, provider: Provider) -> Option<piton_chat_provider::credentials::Resolved> {
        provider.key_env()?;
        piton_chat_provider::credentials::resolve(&provider.credential_name(), &self.credential_config(provider), self.key_stores.get(&provider).copied())
    }

    /// Where a search of a provider goes, or why it cannot go.
    pub fn route(&self, provider: Provider) -> Result<Route, String> {
        let key = self.key(provider).map(|k| k.key);
        let endpoint = match (key.is_some(), provider.keyless_endpoint()) {
            (true, _) => self.endpoint(provider),
            (false, Some(keyless)) => Some(self.endpoints.get(&provider).cloned().unwrap_or_else(|| keyless.to_string())),
            (false, None) if provider == Provider::Searxng => self.endpoints.get(&provider).cloned(),
            (false, None) => return Err(format!("{} needs a key: /web key {}, or set {}", provider.as_str(), provider.as_str(), provider.key_env().unwrap_or(""))),
        };
        let endpoint = endpoint.ok_or_else(|| format!("{} needs its URL: /web endpoint {} http://host:port", provider.as_str(), provider.as_str()))?;
        Ok(Route { provider, endpoint, key })
    }

    /// True when a search of the provider can cost money.
    pub fn paid(&self, provider: Provider) -> bool {
        provider.paid(self.key(provider).is_some())
    }

    /// The cost of one search: the configured one, else the estimate.
    pub fn cost(&self, provider: Provider) -> Option<f64> {
        self.costs.get(&provider).copied().or_else(|| provider.estimated_cost(self.key(provider).is_some()))
    }

    /// The providers to try, in order, each with the reason when it is
    /// left out. A selected provider is authorized to charge.
    pub fn candidates(&self) -> (Vec<Provider>, Vec<String>) {
        let mut out = Vec::new();
        let mut skipped = Vec::new();
        let (first, others) = match self.selection {
            Selection::None => return (Vec::new(), vec!["web.provider is none".into()]),
            Selection::One(provider) => (Some(provider), self.fallback),
            Selection::Auto => (None, true),
        };
        if let Some(provider) = first {
            match self.route(provider) {
                Ok(_) => out.push(provider),
                Err(problem) => skipped.push(problem),
            }
        }
        if others {
            for &provider in &self.priority {
                if out.contains(&provider) {
                    continue;
                }
                if let Err(problem) = self.route(provider) {
                    if provider.key_env().is_none() || provider.keyless_endpoint().is_some() || self.key(provider).is_some() {
                        skipped.push(problem);
                    }
                    continue;
                }
                if self.paid(provider) && !self.paid {
                    skipped.push(format!("{} can charge for searches; /web paid on lets automatic selection use it", provider.as_str()));
                    continue;
                }
                out.push(provider);
            }
        }
        (out, skipped)
    }
}

/// Where a document came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Origin {
    /// A new download.
    #[default]
    Network,
    /// The memory of the session.
    Memory,
    /// The disk cache, fresh.
    Disk,
    /// The disk cache, confirmed by the server with 304.
    Revalidated,
    /// An expired copy, because the network failed.
    Offline,
}

impl Origin {
    pub fn cached(self) -> bool {
        self != Origin::Network
    }
}

/// A retrieved document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Document {
    /// The URL as requested, normalized.
    pub url: String,
    /// The URL after redirects.
    pub final_url: String,
    pub title: Option<String>,
    pub kind: Kind,
    /// The extracted text, as Markdown.
    pub text: String,
    /// The size of the body that was downloaded.
    pub bytes: usize,
    /// When it was downloaded or confirmed, in seconds since the epoch.
    pub fetched: u64,
    pub fresh_until: u64,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    #[serde(skip)]
    pub origin: Origin,
    /// Why an offline copy is given.
    #[serde(skip)]
    pub offline_reason: Option<String>,
}

impl Document {
    pub fn fresh(&self) -> bool {
        now() < self.fresh_until
    }

    pub fn age(&self) -> Duration {
        Duration::from_secs(now().saturating_sub(self.fetched))
    }
}

/// What the web tools did in this session.
#[derive(Debug, Clone, Default)]
pub struct Usage {
    /// By provider: the count of searches and the summed known cost.
    pub searches: BTreeMap<String, (usize, Option<f64>)>,
    pub search_cache_hits: usize,
    /// Failed searches by provider.
    pub search_failures: BTreeMap<String, usize>,
    pub fetches: usize,
    pub revalidations: usize,
    pub fetch_cache_hits: usize,
    pub offline: usize,
    /// Requests over the network: searches, downloads and revalidations.
    pub requests: usize,
    pub bytes: usize,
}

impl Usage {
    /// One line for the usage report, or `None` without research.
    pub fn text(&self) -> Option<String> {
        if self.requests == 0 && self.fetch_cache_hits == 0 && self.search_cache_hits == 0 {
            return None;
        }
        let mut parts = Vec::new();
        for (provider, (count, cost)) in &self.searches {
            let cost = match cost {
                Some(cost) if *cost == 0.0 => "free".into(),
                Some(cost) => format!("${cost:.3}"),
                None => "cost unknown".into(),
            };
            parts.push(format!("{count} {provider} search{} ({cost})", if *count == 1 { "" } else { "es" }));
        }
        let failures: usize = self.search_failures.values().sum();
        if failures > 0 {
            parts.push(format!("{failures} failed"));
        }
        if self.search_cache_hits > 0 {
            parts.push(format!("{} searches from the cache", self.search_cache_hits));
        }
        parts.push(format!("{} page{} downloaded ({} KB)", self.fetches, if self.fetches == 1 { "" } else { "s" }, self.bytes / 1024));
        if self.fetch_cache_hits > 0 {
            parts.push(format!("{} from the cache", self.fetch_cache_hits));
        }
        if self.revalidations > 0 {
            parts.push(format!("{} revalidated", self.revalidations));
        }
        if self.offline > 0 {
            parts.push(format!("{} offline copies", self.offline));
        }
        parts.push(format!("{} network requests", self.requests));
        Some(format!("web: {}", parts.join(", ")))
    }
}

type Cell<T> = Arc<OnceCell<Result<Arc<T>, String>>>;

/// The memory cache. It shares one request between callers that ask at
/// the same time. A failed or expired entry is replaced on the next
/// request.
struct Cache<T> {
    cells: Mutex<HashMap<String, (u64, Cell<T>)>>,
}

impl<T> Cache<T> {
    fn new() -> Cache<T> {
        Cache { cells: Mutex::new(HashMap::new()) }
    }

    /// The cell of a key, and true when the cell already has or gets a
    /// value from another caller. `valid` decides if a value can serve.
    fn cell(&self, key: &str, fresh: bool, valid: impl Fn(&T) -> bool) -> (Cell<T>, bool) {
        let mut cells = self.cells.lock().unwrap();
        if let Some((_, cell)) = cells.get(key) {
            match cell.get() {
                None => return (cell.clone(), true),
                Some(Ok(value)) if !fresh && valid(value) => return (cell.clone(), true),
                _ => {}
            }
        }
        if cells.len() >= MAX_MEMORY {
            let oldest = cells.iter().filter(|(_, (_, c))| c.get().is_some()).min_by_key(|(_, (made, _))| *made).map(|(k, _)| k.clone());
            if let Some(oldest) = oldest {
                cells.remove(&oldest);
            }
        }
        let cell = Arc::new(OnceCell::new());
        cells.insert(key.to_string(), (now(), cell.clone()));
        (cell, false)
    }

    /// The value of a key, when it is in memory and valid.
    fn get(&self, key: &str, valid: impl Fn(&T) -> bool) -> Option<Arc<T>> {
        let cells = self.cells.lock().unwrap();
        match cells.get(key)?.1.get() {
            Some(Ok(value)) if valid(value) => Some(value.clone()),
            _ => None,
        }
    }

    fn clear(&self) -> usize {
        let mut cells = self.cells.lock().unwrap();
        let count = cells.len();
        cells.clear();
        count
    }

    fn len(&self) -> usize {
        self.cells.lock().unwrap().values().filter(|(_, c)| matches!(c.get(), Some(Ok(_)))).count()
    }
}

/// Search results with the time they stop being fresh.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Found {
    pub results: search::Results,
    pub fresh_until: u64,
}

/// The answer of one search for the tool.
#[derive(Debug, Clone)]
pub struct Answer {
    pub provider: Provider,
    pub results: Arc<Found>,
    pub cached: bool,
    /// The changes of provider in this search: from, to and the reason.
    pub switches: Vec<(Provider, Provider, String)>,
}

/// The web state of a session.
pub struct Research {
    settings: RwLock<Settings>,
    /// The client of public retrieval: public addresses only, no proxy.
    public: reqwest::Client,
    /// The client of the search providers, which the user configures.
    provider: reqwest::Client,
    store: Store,
    /// The cooldowns when the store has no disk.
    cooldowns: Mutex<store::Cooldowns>,
    /// The provider that answered last in this session.
    current: Mutex<Option<Provider>>,
    documents: Cache<Document>,
    searches: Cache<Found>,
    usage: Mutex<Usage>,
    /// False only in tests, whose servers have loopback addresses.
    guarded: bool,
    /// Sites that the user approved in ask mode, and whether a search was
    /// approved.
    pub approved: Mutex<std::collections::BTreeSet<String>>,
}

impl Default for Research {
    /// A session without a disk cache, for tests.
    fn default() -> Research {
        Research::new(Settings::default(), Store::memory())
    }
}

const USER_AGENT: &str = concat!("piton-chat/", env!("CARGO_PKG_VERSION"), " (web research; +https://github.com/piton-lang/piton-rs)");

impl Research {
    pub fn new(settings: Settings, store: Store) -> Research {
        Research::build(settings, store, true)
    }

    /// A session whose retrieval also reaches loopback addresses, for the
    /// mock servers of tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn unguarded(settings: Settings, store: Store) -> Research {
        Research::build(settings, store, false)
    }

    fn build(settings: Settings, store: Store, guarded: bool) -> Research {
        let policy = reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= MAX_REDIRECTS {
                attempt.error(format!("more than {MAX_REDIRECTS} redirects"))
            } else if let Err(problem) = net::check_url(attempt.url()) {
                let target = attempt.url().to_string();
                attempt.error(format!("a redirect to {target} is refused: {problem}"))
            } else {
                attempt.follow()
            }
        });
        let mut public = reqwest::Client::builder();
        if guarded {
            public = public.dns_resolver(Arc::new(net::PublicResolver)).redirect(policy);
        }
        let public = public
            .no_proxy()
            .connect_timeout(Duration::from_secs(10))
            .timeout(TIMEOUT)
            .user_agent(USER_AGENT)
            .build()
            .expect("the web client builds");
        let provider = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(TIMEOUT)
            .user_agent(USER_AGENT)
            .build()
            .expect("the search client builds");
        store.set_limit(settings.cache_bytes);
        Research {
            settings: RwLock::new(settings),
            public,
            provider,
            store,
            cooldowns: Mutex::new(Default::default()),
            current: Mutex::new(None),
            documents: Cache::new(),
            searches: Cache::new(),
            usage: Mutex::new(Usage::default()),
            guarded,
            approved: Mutex::new(Default::default()),
        }
    }

    pub fn settings(&self) -> Settings {
        self.settings.read().unwrap().clone()
    }

    pub fn set_settings(&self, settings: Settings) {
        self.store.set_limit(settings.cache_bytes);
        *self.settings.write().unwrap() = settings;
    }

    pub fn usage(&self) -> Usage {
        self.usage.lock().unwrap().clone()
    }

    /// The directory of the disk cache, when there is one.
    pub fn cache_dir(&self) -> Option<std::path::PathBuf> {
        self.store.dir().map(|d| d.to_path_buf())
    }

    /// The count of documents and results in memory, and the entries and
    /// bytes on disk.
    pub fn cached(&self) -> (usize, usize, usize, u64) {
        let (entries, bytes) = self.store.size();
        (self.documents.len(), self.searches.len(), entries, bytes)
    }

    /// Empties the memory and the disk cache. It returns the count of
    /// removed entries.
    pub fn clear(&self) -> usize {
        self.documents.clear() + self.searches.clear() + self.store.clear()
    }

    /// A cached document that is still fresh, without a request.
    pub fn cached_document(&self, url: &str) -> Option<Arc<Document>> {
        let key = normalize(url).ok()?;
        if let Some(document) = self.documents.get(&key, Document::fresh) {
            return Some(document);
        }
        let entry = self.store.load::<Document>(store::DOCUMENTS, &key)?;
        entry.value.fresh().then(|| Arc::new(Document { origin: Origin::Disk, ..entry.value }))
    }

    /// Retrieves a document: from memory, from the disk cache, with a
    /// conditional request, or with a new download. `fresh` revalidates a
    /// cached copy at once.
    pub async fn fetch(&self, url: &str, fresh: bool, cancel: &piton_source::process::Cancel) -> Result<Arc<Document>, String> {
        let key = normalize(url)?;
        let parsed = url::Url::parse(&key).map_err(|e| e.to_string())?;
        if self.guarded {
            net::check_url(&parsed)?;
        }
        let (cell, shared) = self.documents.cell(&key, fresh, Document::fresh);
        let work = cell.get_or_init(|| async { self.obtain(&parsed, &key, fresh).await.map(Arc::new) });
        let result = tokio::select! {
            result = work => result.clone(),
            _ = cancel.cancelled() => return Err("cancelled".into()),
        };
        let mut document = result?;
        let mut usage = self.usage.lock().unwrap();
        if shared {
            usage.fetch_cache_hits += 1;
            if document.origin != Origin::Memory {
                document = Arc::new(Document { origin: Origin::Memory, ..(*document).clone() });
            }
        } else {
            match document.origin {
                Origin::Network => {
                    usage.fetches += 1;
                    usage.bytes += document.bytes;
                    usage.requests += 1;
                }
                Origin::Revalidated => {
                    usage.revalidations += 1;
                    usage.fetch_cache_hits += 1;
                    usage.requests += 1;
                }
                Origin::Offline => {
                    usage.offline += 1;
                    usage.requests += 1;
                }
                Origin::Disk | Origin::Memory => usage.fetch_cache_hits += 1,
            }
        }
        Ok(document)
    }

    async fn obtain(&self, url: &url::Url, key: &str, fresh: bool) -> Result<Document, String> {
        let stored = self.store.load::<Document>(store::DOCUMENTS, key).map(|entry| entry.value);
        if let Some(document) = &stored {
            if !fresh && document.fresh() {
                return Ok(Document { origin: Origin::Disk, ..document.clone() });
            }
        }
        let ttl = self.settings().document_ttl.as_secs();
        match self.download(url, stored.as_ref(), ttl).await {
            Ok(Downloaded::Full(mut document, storable)) => {
                document.url = key.to_string();
                if storable {
                    self.store.save(store::DOCUMENTS, key, &document, document.fresh_until);
                }
                Ok(document)
            }
            Ok(Downloaded::NotModified(fresh_until)) => {
                let mut document = stored.expect("a conditional request has a stored copy");
                document.fetched = now();
                document.fresh_until = fresh_until;
                self.store.save(store::DOCUMENTS, key, &document, fresh_until);
                document.origin = Origin::Revalidated;
                Ok(document)
            }
            Err(Error::Network(problem)) if stored.is_some() => {
                let mut document = stored.unwrap();
                document.origin = Origin::Offline;
                document.offline_reason = Some(problem);
                Ok(document)
            }
            Err(Error::Network(problem) | Error::Refused(problem)) => Err(problem),
        }
    }

    async fn download(&self, url: &url::Url, stored: Option<&Document>, ttl: u64) -> Result<Downloaded, Error> {
        let mut request = self.public.get(url.clone()).header("Accept", "text/html,application/xhtml+xml,text/markdown,text/plain,application/json;q=0.9,*/*;q=0.5");
        if let Some(stored) = stored {
            if let Some(etag) = &stored.etag {
                request = request.header(reqwest::header::IF_NONE_MATCH, etag);
            }
            if let Some(date) = &stored.last_modified {
                request = request.header(reqwest::header::IF_MODIFIED_SINCE, date);
            }
        }
        let response = request.send().await.map_err(|e| {
            let text = format!("cannot retrieve {url}: {}", search::plain_error(&e));
            // A refused address is not a network failure.
            if text.contains("not a public address") {
                Error::Refused(text)
            } else {
                Error::Network(text)
            }
        })?;
        let final_url = response.url().clone();
        let status = response.status();
        let header = |name: reqwest::header::HeaderName| response.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
        let cache_control = header(reqwest::header::CACHE_CONTROL).unwrap_or_default().to_ascii_lowercase();
        let lifetime = lifetime(&cache_control, final_url.as_str(), ttl);
        if status == reqwest::StatusCode::NOT_MODIFIED && stored.is_some() {
            return Ok(Downloaded::NotModified(now() + lifetime));
        }
        if status.is_server_error() {
            return Err(Error::Network(format!("{final_url} answered {status}")));
        }
        if !status.is_success() {
            return Err(Error::Refused(format!("{final_url} answered {status}")));
        }
        let storable = !(cache_control.contains("no-store") || cache_control.contains("private"));
        let etag = header(reqwest::header::ETAG);
        let last_modified = header(reqwest::header::LAST_MODIFIED);
        let content_type = header(reqwest::header::CONTENT_TYPE).unwrap_or_default();
        let Some(kind) = Kind::from_content_type(&content_type, final_url.as_str()) else {
            return Err(Error::Refused(format!("{final_url} is {content_type}, which web_fetch cannot read yet: it reads HTML, Markdown, plain text and JSON")));
        };
        if response.content_length().is_some_and(|length| length as usize > MAX_BODY) {
            return Err(Error::Refused(format!("{final_url} is larger than {} MB", MAX_BODY / 1024 / 1024)));
        }
        let mut body = Vec::new();
        let mut response = response;
        while let Some(chunk) = response.chunk().await.map_err(|e| Error::Network(format!("the download of {final_url} failed: {}", search::plain_error(&e))))? {
            body.extend_from_slice(&chunk);
            if body.len() > MAX_BODY {
                return Err(Error::Refused(format!("{final_url} is larger than {} MB; the download stopped", MAX_BODY / 1024 / 1024)));
            }
        }
        let text = decode(&body, &content_type);
        let bytes = body.len();
        // HTML conversion takes CPU time; it runs off the async threads.
        let base = final_url.clone();
        let extracted = tokio::task::spawn_blocking(move || extract::extract(kind, &text, &base)).await.map_err(|e| Error::Refused(e.to_string()))?;
        let fetched = now();
        let document = Document {
            url: url.to_string(),
            final_url: final_url.to_string(),
            title: extracted.title,
            kind,
            text: extracted.text,
            bytes,
            fetched,
            fresh_until: fetched + lifetime,
            etag,
            last_modified,
            origin: Origin::Network,
            offline_reason: None,
        };
        Ok(Downloaded::Full(document, storable))
    }

    /// The cooldowns in effect, from the disk when there is one.
    fn cooldowns(&self) -> store::Cooldowns {
        if self.store.dir().is_some() {
            return self.store.cooldowns();
        }
        let mut map = self.cooldowns.lock().unwrap();
        let time = now();
        map.retain(|_, c| c.until > time);
        map.clone()
    }

    fn set_cooldown(&self, provider: Provider, until: Option<u64>, reason: &str) {
        let mut map = self.cooldowns();
        match until {
            Some(until) => {
                map.insert(provider.as_str().into(), store::Cooldown { until, reason: reason.into() });
            }
            None => {
                map.remove(provider.as_str());
            }
        }
        if self.store.dir().is_some() {
            self.store.save_cooldowns(&map);
        } else {
            *self.cooldowns.lock().unwrap() = map;
        }
    }

    /// Ends the cooldown of a provider, such as after a new key.
    pub fn clear_cooldown(&self, provider: Provider) {
        self.set_cooldown(provider, None, "");
    }

    /// The state of each provider, for the settings view.
    pub fn providers(&self) -> Vec<ProviderState> {
        let settings = self.settings();
        let cooldowns = self.cooldowns();
        let current = *self.current.lock().unwrap();
        let (candidates, _) = settings.candidates();
        let mut order: Vec<Provider> = settings.priority.clone();
        order.extend(Provider::ALL.iter().filter(|p| !settings.priority.contains(p)));
        order
            .into_iter()
            .map(|provider| {
                let key = settings.key(provider).map(|k| format!("{} ({})", piton_chat_provider::credentials::masked(&k.key), k.source.label()));
                let problem = match settings.route(provider) {
                    Err(problem) => Some(problem),
                    Ok(_) if !candidates.contains(&provider) => Some(match settings.selection {
                        Selection::One(_) if !settings.fallback => "not selected".to_string(),
                        _ if !settings.priority.contains(&provider) => "not in web.priority".into(),
                        _ if settings.paid(provider) && !settings.paid => "can charge; /web paid on to use it in automatic mode".into(),
                        _ => "not used".into(),
                    }),
                    Ok(_) => None,
                };
                ProviderState {
                    provider,
                    key,
                    paid: settings.paid(provider),
                    cost: settings.cost(provider),
                    problem,
                    cooldown: cooldowns.get(provider.as_str()).cloned(),
                    current: current == Some(provider),
                }
            })
            .collect()
    }

    /// Runs a search with the selected or the first available provider.
    /// A provider that fails waits for its cooldown; in automatic mode and
    /// with fallback the next candidate takes over.
    pub async fn search(&self, query: &Query, cancel: &piton_source::process::Cancel) -> Result<Answer, String> {
        let settings = self.settings();
        let (mut candidates, skipped) = settings.candidates();
        if candidates.is_empty() {
            let mut text = "No search provider can search now.".to_string();
            for reason in &skipped {
                text.push_str(&format!(" {reason}."));
            }
            text.push_str(" web_fetch works without a provider: fetch a known documentation URL instead.");
            return Err(text);
        }
        let current = *self.current.lock().unwrap();
        if let Some(current) = current.filter(|c| candidates.contains(c)) {
            if settings.selection == Selection::Auto {
                candidates.retain(|c| *c != current);
                candidates.insert(0, current);
            }
        }
        let cooldowns = self.cooldowns();
        let mut switches = Vec::new();
        let mut failures = Vec::new();
        let mut from: Option<(Provider, String)> = None;
        for provider in candidates {
            if let Some(cooldown) = cooldowns.get(provider.as_str()) {
                failures.push(format!("{} waits {} ({})", provider.as_str(), store::wait_text(cooldown.until), cooldown.reason));
                if from.is_none() && current == Some(provider) {
                    from = Some((provider, cooldown.reason.clone()));
                }
                continue;
            }
            let route = match settings.route(provider) {
                Ok(route) => route,
                Err(problem) => {
                    failures.push(problem);
                    continue;
                }
            };
            match self.search_with(&settings, &route, query, cancel).await {
                Ok((results, cached)) => {
                    let from = from.or_else(|| current.filter(|c| *c != provider).map(|c| (c, "not available".to_string())));
                    if let Some((from, reason)) = from.filter(|(p, _)| *p != provider) {
                        switches.push((from, provider, reason));
                    }
                    *self.current.lock().unwrap() = Some(provider);
                    return Ok(Answer { provider, results, cached, switches });
                }
                Err(failure) if failure.message == "cancelled" => return Err(failure.message),
                Err(failure) => {
                    *self.usage.lock().unwrap().search_failures.entry(provider.as_str().into()).or_default() += 1;
                    if failure.problem == Problem::Request {
                        return Err(failure.message);
                    }
                    if let Some(wait) = failure.problem.cooldown(now()) {
                        self.set_cooldown(provider, Some(now() + wait.as_secs()), failure.problem.reason());
                    }
                    if from.is_none() {
                        from = Some((provider, failure.problem.reason().to_string()));
                    }
                    failures.push(failure.message);
                }
            }
        }
        let pinned = matches!(settings.selection, Selection::One(_)) && !settings.fallback;
        Err(format!(
            "No search provider is available now: {}.{}",
            failures.join("; "),
            if pinned { " The selected provider does not fail over; /web fallback on lets others take over." } else { " web_fetch still works with a known URL." }
        ))
    }

    /// One search with one provider, through the memory and disk caches.
    async fn search_with(&self, settings: &Settings, route: &Route, query: &Query, cancel: &piton_source::process::Cancel) -> Result<(Arc<Found>, bool), Failure> {
        let key = query.key(route.provider);
        let (cell, shared) = self.searches.cell(&key, false, |found| now() < found.fresh_until);
        let failed = Arc::new(Mutex::new(None));
        let from_disk = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let work = cell.get_or_init(|| {
            let failed = failed.clone();
            let from_disk = from_disk.clone();
            let key = key.clone();
            async move {
                if let Some(entry) = self.store.load::<Found>(store::SEARCHES, &key) {
                    if now() < entry.value.fresh_until {
                        from_disk.store(true, std::sync::atomic::Ordering::Relaxed);
                        return Ok(Arc::new(entry.value));
                    }
                }
                match search::search(&self.provider, route, query).await {
                    Ok(results) => {
                        let found = Found { results, fresh_until: now() + settings.search_ttl.as_secs() };
                        self.store.save(store::SEARCHES, &key, &found, found.fresh_until);
                        Ok(Arc::new(found))
                    }
                    Err(failure) => {
                        let message = failure.message.clone();
                        *failed.lock().unwrap() = Some(failure);
                        Err(message)
                    }
                }
            }
        });
        let result = tokio::select! {
            result = work => result.clone(),
            _ = cancel.cancelled() => return Err(Failure { problem: Problem::Request, message: "cancelled".into() }),
        };
        let found = match result {
            Ok(found) => found,
            Err(message) => {
                let failure = failed.lock().unwrap().take();
                return Err(failure.unwrap_or(Failure { problem: Problem::Service, message }));
            }
        };
        let cached = shared || from_disk.load(std::sync::atomic::Ordering::Relaxed);
        let mut usage = self.usage.lock().unwrap();
        if cached {
            usage.search_cache_hits += 1;
        } else {
            usage.requests += 1;
            let cost = found.results.cost.or_else(|| settings.cost(route.provider));
            let entry = usage.searches.entry(route.provider.as_str().to_string()).or_insert((0, Some(0.0)));
            entry.0 += 1;
            entry.1 = entry.1.zip(cost).map(|(a, b)| a + b);
        }
        Ok((found, cached))
    }

    /// Sends one test search with a provider, or the first candidate, for
    /// /web test. It does not use the cache or the cooldowns, and a
    /// success ends the cooldown.
    pub async fn test(&self, provider: Option<Provider>) -> Result<String, String> {
        let settings = self.settings();
        let provider = match provider {
            Some(provider) => provider,
            None => *settings.candidates().0.first().ok_or("No search provider is ready; /web shows why.")?,
        };
        let route = settings.route(provider)?;
        let query = Query { text: "rust programming language".into(), count: 3, domains: Vec::new(), freshness: None };
        let started = std::time::Instant::now();
        let results = search::search(&self.provider, &route, &query).await.map_err(|f| format!("{} ({})", f.message, f.problem.reason()))?;
        self.clear_cooldown(provider);
        let mut usage = self.usage.lock().unwrap();
        usage.requests += 1;
        let entry = usage.searches.entry(provider.as_str().to_string()).or_insert((0, Some(0.0)));
        entry.0 += 1;
        entry.1 = entry.1.zip(results.cost.or_else(|| settings.cost(provider))).map(|(a, b)| a + b);
        Ok(format!(
            "{} ({}) answered in {} ms with {} results; the first is {}",
            provider.as_str(),
            if route.key.is_some() { "with a key" } else { "without a key" },
            started.elapsed().as_millis(),
            results.hits.len(),
            results.hits.first().map(|h| h.url.as_str()).unwrap_or("none")
        ))
    }
}

enum Downloaded {
    /// A new document, and whether the disk cache can keep it.
    Full(Document, bool),
    /// The stored copy is current; it stays fresh until the time given.
    NotModified(u64),
}

enum Error {
    /// The network or the server failed; an expired copy can serve.
    Network(String),
    /// The request or the answer was refused.
    Refused(String),
}

/// How long a response stays fresh, in seconds: a URL with an exact
/// version 30 days, else its max-age, else the configured time; never
/// less than 5 minutes.
fn lifetime(cache_control: &str, url: &str, ttl: u64) -> u64 {
    if versioned(url) {
        return VERSIONED;
    }
    let max_age = cache_control.split(',').find_map(|d| d.trim().strip_prefix("max-age=")).and_then(|v| v.trim().parse::<u64>().ok());
    max_age.unwrap_or(ttl).clamp(MIN_FRESH, VERSIONED)
}

/// True when a path segment of the URL is an exact version, such as
/// `1.0.210` or `v0.29.0`.
pub fn versioned(url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url) else { return false };
    parsed.path_segments().into_iter().flatten().any(|segment| {
        let core = segment.strip_prefix('v').unwrap_or(segment);
        let core = core.split(['-', '+']).next().unwrap_or("");
        let parts: Vec<&str> = core.split('.').collect();
        parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
    })
}

/// The URL in a canonical form, as the key of the cache. A URL without a
/// scheme gets https. The fragment is removed.
pub fn normalize(url: &str) -> Result<String, String> {
    let text = url.trim();
    let text = if text.contains("://") { text.to_string() } else { format!("https://{text}") };
    let mut parsed = url::Url::parse(&text).map_err(|e| format!("`{url}` is not a valid URL: {e}"))?;
    parsed.set_fragment(None);
    Ok(parsed.to_string())
}

/// The text of a body. UTF-8 is the default; ISO-8859-1 and Windows-1252
/// map byte by byte.
fn decode(body: &[u8], content_type: &str) -> String {
    let charset = content_type.to_ascii_lowercase().split("charset=").nth(1).map(|c| c.trim_matches(['"', ' ', ';']).to_string());
    match charset.as_deref() {
        Some("iso-8859-1" | "latin1" | "windows-1252") => body.iter().map(|b| *b as char).collect(),
        _ => String::from_utf8_lossy(body).into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_cannot_loosen_web_research() {
        let mut notes = Vec::new();
        let user = WebConfig { mode: Some(Mode::Ask), provider: Some("brave".into()), ..Default::default() };
        let settings = Settings::resolve(&user, Some(Mode::Auto), &BTreeMap::new(), &mut notes);
        assert_eq!(settings.mode, Mode::Ask);
        assert!(notes.iter().any(|n| n.contains("permits more")));
        let settings = Settings::resolve(&user, Some(Mode::Off), &BTreeMap::new(), &mut notes);
        assert_eq!(settings.mode, Mode::Off);
        assert_eq!(settings.endpoint(Provider::Brave).as_deref(), Some("https://api.search.brave.com/res/v1/web/search"));
        assert_eq!(settings.cost(Provider::Brave), Some(0.005));
    }

    #[test]
    fn automatic_selection_uses_free_providers_only() {
        let settings = Settings::default();
        let (candidates, skipped) = settings.candidates();
        // Without keys: TinyFish and Exa search keyless; the others are
        // not ready.
        assert_eq!(&candidates[..2], &[Provider::Tinyfish, Provider::Exa]);
        assert!(!candidates.contains(&Provider::Brave) && !candidates.contains(&Provider::Searxng), "{skipped:?}");
        let pinned = Settings { selection: Selection::One(Provider::Exa), ..Settings::default() };
        assert_eq!(pinned.candidates().0, vec![Provider::Exa]);
        let fallback = Settings { fallback: true, ..pinned };
        assert_eq!(fallback.candidates().0[..2], [Provider::Exa, Provider::Tinyfish]);
    }

    #[test]
    fn urls_are_normalized_for_the_cache() {
        assert_eq!(normalize("docs.rs/egui#section").unwrap(), "https://docs.rs/egui");
        assert!(normalize("not a url with spaces://").is_err());
    }

    #[test]
    fn versioned_documents_stay_fresh_longer() {
        assert!(versioned("https://docs.rs/serde/1.0.210/serde/"));
        assert!(versioned("https://github.com/emilk/egui/blob/v0.29.1/README.md"));
        assert!(!versioned("https://docs.rs/serde/latest/serde/"));
        assert_eq!(lifetime("", "https://docs.rs/serde/1.0.210/serde/", 3600), VERSIONED);
        assert_eq!(lifetime("public, max-age=600", "https://example.org/", 3600), 600);
        assert_eq!(lifetime("max-age=0", "https://example.org/", 3600), MIN_FRESH);
        assert_eq!(lifetime("", "https://example.org/", 7200), 7200);
    }

    #[test]
    fn unknown_cost_is_not_zero() {
        let mut usage = Usage { requests: 3, ..Default::default() };
        usage.searches.insert("brave".into(), (2, Some(0.01)));
        usage.searches.insert("tinyfish".into(), (1, None));
        let text = usage.text().unwrap();
        assert!(text.contains("2 brave searches ($0.010)") && text.contains("1 tinyfish search (cost unknown)"), "{text}");
    }

    #[tokio::test]
    async fn concurrent_requests_share_one_cell() {
        let cache: Cache<String> = Cache::new();
        let (first, shared_first) = cache.cell("k", false, |_| true);
        let (second, shared_second) = cache.cell("k", false, |_| true);
        assert!(!shared_first && shared_second && Arc::ptr_eq(&first, &second));
        first.get_or_init(|| async { Ok(Arc::new("v".to_string())) }).await.as_ref().unwrap();
        assert_eq!(cache.get("k", |_| true).unwrap().as_str(), "v");
        let (_, shared_fresh) = cache.cell("k", true, |_| true);
        assert!(!shared_fresh, "a fresh request replaces the entry");
    }

    #[tokio::test]
    async fn private_destinations_are_refused_before_a_request() {
        let research = Research::default();
        let cancel = piton_source::process::Cancel::new();
        for url in ["http://127.0.0.1:9/", "http://localhost/", "http://169.254.169.254/latest/meta-data/", "file:///etc/passwd", "http://[::1]/"] {
            let error = research.fetch(url, false, &cancel).await.unwrap_err();
            assert!(error.contains("not a public") || error.contains("local name") || error.contains("only http"), "{url}: {error}");
        }
        assert_eq!(research.usage().fetches, 0);
    }
}
