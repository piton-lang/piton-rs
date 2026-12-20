//! The search providers: TinyFish, Exa, Tavily, Brave and a self-hosted
//! SearXNG.
//!
//! Each provider turns one query into ranked hits. A constraint that a
//! provider cannot apply natively becomes a site: operator, or a note in
//! the result. A failure has a [`Problem`], which decides the cooldown of
//! the provider.

// piton: WebResearch.providers

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// A search provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Provider {
    Tinyfish,
    Exa,
    Tavily,
    Brave,
    Searxng,
}

impl Provider {
    /// The providers in the default order of automatic selection.
    pub const ALL: [Provider; 5] = [Provider::Tinyfish, Provider::Exa, Provider::Tavily, Provider::Brave, Provider::Searxng];

    pub fn parse(text: &str) -> Option<Provider> {
        match text.trim().to_ascii_lowercase().as_str() {
            "tinyfish" | "tinysearch" => Some(Provider::Tinyfish),
            "exa" => Some(Provider::Exa),
            "tavily" => Some(Provider::Tavily),
            "brave" => Some(Provider::Brave),
            "searxng" | "searx" => Some(Provider::Searxng),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Provider::Tinyfish => "tinyfish",
            Provider::Exa => "exa",
            Provider::Tavily => "tavily",
            Provider::Brave => "brave",
            Provider::Searxng => "searxng",
        }
    }

    /// The endpoint of the keyed API when the configuration names none.
    pub fn keyed_endpoint(self) -> Option<&'static str> {
        match self {
            Provider::Tinyfish => Some("https://api.search.tinyfish.ai"),
            Provider::Exa => Some("https://api.exa.ai/search"),
            Provider::Tavily => Some("https://api.tavily.com/search"),
            Provider::Brave => Some("https://api.search.brave.com/res/v1/web/search"),
            Provider::Searxng => None,
        }
    }

    /// The MCP endpoint that searches without a key, for a provider that
    /// has one.
    pub fn keyless_endpoint(self) -> Option<&'static str> {
        match self {
            Provider::Tinyfish => Some("https://agent.tinyfish.ai/mcp"),
            Provider::Exa => Some("https://mcp.exa.ai/mcp"),
            _ => None,
        }
    }

    /// The environment variable of the key, or `None` for a provider
    /// without a key.
    pub fn key_env(self) -> Option<&'static str> {
        match self {
            Provider::Tinyfish => Some("TINYFISH_API_KEY"),
            Provider::Exa => Some("EXA_API_KEY"),
            Provider::Tavily => Some("TAVILY_API_KEY"),
            Provider::Brave => Some("BRAVE_SEARCH_API_KEY"),
            Provider::Searxng => None,
        }
    }

    /// The name of the key in the credential store.
    pub fn credential_name(self) -> String {
        format!("web-{}", self.as_str())
    }

    /// True when a search can cost money: Exa with a key after its free
    /// credit, Tavily and Brave. TinyFish with a key stops at its free
    /// allowance unless the user turned on wallet spending at TinyFish.
    pub fn paid(self, keyed: bool) -> bool {
        match self {
            Provider::Exa => keyed,
            Provider::Tavily | Provider::Brave => true,
            Provider::Tinyfish | Provider::Searxng => false,
        }
    }

    /// The estimated cost of one search in US dollars, when it is known.
    /// TinyFish with a key depends on the plan of the user: unknown.
    pub fn estimated_cost(self, keyed: bool) -> Option<f64> {
        match (self, keyed) {
            (Provider::Tinyfish | Provider::Exa, false) | (Provider::Searxng, _) => Some(0.0),
            (Provider::Tinyfish, true) => None,
            (Provider::Exa, true) => Some(0.004),
            (Provider::Tavily, _) => Some(0.008),
            (Provider::Brave, _) => Some(0.005),
        }
    }

    /// Where to get a key, and the terms, for the settings view.
    pub fn signup(self) -> &'static str {
        match self {
            Provider::Tinyfish => "works without a key; a free key (https://agent.tinyfish.ai) gives 12000 searches a day at 30 a minute",
            Provider::Exa => "works without a key at a low shared rate; a key (https://dashboard.exa.ai/api-keys) gives 10 USD of free credit each month, no card",
            Provider::Tavily => "https://app.tavily.com: 1000 free credits each month, no card",
            Provider::Brave => "https://api-dashboard.search.brave.com: about 5 USD for 1000 searches with a monthly credit; a card is necessary",
            Provider::Searxng => "self-hosted: https://docs.searxng.org, with `json` in search.formats of settings.yml",
        }
    }
}

/// How recent the results must be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freshness {
    Day,
    Week,
    Month,
    Year,
}

impl Freshness {
    pub fn parse(text: &str) -> Option<Freshness> {
        match text.trim().to_ascii_lowercase().as_str() {
            "day" | "d" | "24h" => Some(Freshness::Day),
            "week" | "w" => Some(Freshness::Week),
            "month" | "m" => Some(Freshness::Month),
            "year" | "y" => Some(Freshness::Year),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Freshness::Day => "day",
            Freshness::Week => "week",
            Freshness::Month => "month",
            Freshness::Year => "year",
        }
    }

    pub fn minutes(self) -> u64 {
        match self {
            Freshness::Day => 1440,
            Freshness::Week => 7 * 1440,
            Freshness::Month => 30 * 1440,
            Freshness::Year => 365 * 1440,
        }
    }
}

/// One search.
#[derive(Debug, Clone, PartialEq)]
pub struct Query {
    pub text: String,
    pub count: usize,
    pub domains: Vec<String>,
    pub freshness: Option<Freshness>,
}

impl Query {
    /// The text with site: operators for the domains.
    fn with_sites(&self) -> String {
        match self.domains.as_slice() {
            [] => self.text.clone(),
            [one] => format!("{} site:{one}", self.text),
            many => format!("{} ({})", self.text, many.iter().map(|d| format!("site:{d}")).collect::<Vec<_>>().join(" OR ")),
        }
    }

    /// The key of the cache.
    pub fn key(&self, provider: Provider) -> String {
        format!("{}|{}|{}|{}|{}", provider.as_str(), self.text, self.count, self.domains.join(","), self.freshness.map(Freshness::as_str).unwrap_or(""))
    }
}

/// One ranked result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hit {
    pub title: String,
    pub url: String,
    pub excerpt: String,
    pub date: Option<String>,
}

/// The results of one search.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Results {
    pub hits: Vec<Hit>,
    /// Constraints that did not apply, and other facts for the model.
    pub notes: Vec<String>,
    /// The cost that the provider reported, in US dollars.
    #[serde(default)]
    pub cost: Option<f64>,
}

/// The longest excerpt of one hit, in characters.
pub const EXCERPT: usize = 300;

/// Why a search failed. It decides the cooldown of the provider.
#[derive(Debug, Clone, PartialEq)]
pub enum Problem {
    /// HTTP 429, with the Retry-After time when the provider gave one.
    RateLimited(Option<Duration>),
    /// A used-up quota, allowance or credit.
    Quota,
    /// A used-up daily allowance, which returns at 00:00 UTC.
    Daily,
    /// A refused key.
    Key,
    /// An error of the service, a timeout or a connection failure.
    Service,
    /// A bad request, such as a query that the provider refuses. Another
    /// provider does not help.
    Request,
}

impl Problem {
    /// How long the provider waits before the next attempt, from `now`
    /// in seconds since the Unix epoch.
    pub fn cooldown(&self, now: u64) -> Option<Duration> {
        match self {
            Problem::RateLimited(after) => Some(after.unwrap_or(Duration::from_secs(60))),
            Problem::Quota => Some(Duration::from_secs(15 * 60)),
            Problem::Daily => Some(Duration::from_secs(86_400 - now % 86_400)),
            Problem::Key => Some(Duration::from_secs(3600)),
            Problem::Service => Some(Duration::from_secs(120)),
            Problem::Request => None,
        }
    }

    pub fn reason(&self) -> &'static str {
        match self {
            Problem::RateLimited(_) => "rate limited",
            Problem::Quota => "quota used up",
            Problem::Daily => "daily allowance used up",
            Problem::Key => "key refused",
            Problem::Service => "not available",
            Problem::Request => "request refused",
        }
    }
}

/// A failed search.
#[derive(Debug, Clone)]
pub struct Failure {
    pub problem: Problem,
    pub message: String,
}

impl Failure {
    fn new(problem: Problem, message: impl Into<String>) -> Failure {
        Failure { problem, message: message.into() }
    }
}

/// Where one search goes: a provider, its endpoint and its key.
#[derive(Clone)]
pub struct Route {
    pub provider: Provider,
    pub endpoint: String,
    pub key: Option<String>,
}

impl std::fmt::Debug for Route {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Route").field("provider", &self.provider).field("endpoint", &self.endpoint).field("key", &self.key.as_ref().map(|_| "…")).finish()
    }
}

const CLIENT: &str = "piton-chat";

/// Sends one search.
pub async fn search(client: &reqwest::Client, route: &Route, query: &Query) -> Result<Results, Failure> {
    let provider = route.provider;
    let name = provider.as_str();
    let count = query.count.min(20);
    let mut notes = Vec::new();
    let mut native_domains = false;
    let request = match (provider, route.key.as_deref()) {
        (Provider::Tinyfish, None) => {
            native_domains = true;
            let mut args = json!({"query": query.text});
            if !query.domains.is_empty() {
                args["include_domains"] = json!(query.domains.join(","));
            }
            if let Some(freshness) = query.freshness {
                args["recency_minutes"] = json!(freshness.minutes());
            }
            mcp_request(client, &route.endpoint, "search", args).header("X-TinyFish-Access-Mode", "keyless").header("X-TF-Client-Name", CLIENT)
        }
        (Provider::Tinyfish, Some(key)) => {
            native_domains = true;
            let mut params = vec![("query", query.text.clone())];
            if !query.domains.is_empty() {
                params.push(("include_domains", query.domains.join(",")));
            }
            if let Some(freshness) = query.freshness {
                params.push(("recency_minutes", freshness.minutes().to_string()));
            }
            client.get(&route.endpoint).query(&params).header("Accept", "application/json").header("X-API-Key", key).header("X-TF-Client-Name", CLIENT)
        }
        (Provider::Exa, None) => {
            if query.freshness.is_some() {
                notes.push("Exa without a key cannot restrict by freshness; the results are not filtered by date.".into());
            }
            mcp_request(client, &route.endpoint, "web_search_exa", json!({"query": query.with_sites(), "numResults": count}))
        }
        (Provider::Exa, Some(key)) => {
            native_domains = true;
            let mut body = json!({"query": query.text, "numResults": count, "contents": {"highlights": true}});
            if !query.domains.is_empty() {
                body["includeDomains"] = json!(query.domains);
            }
            if let Some(freshness) = query.freshness {
                body["startPublishedDate"] = json!(format!("{}T00:00:00.000Z", date_days_ago(freshness.minutes() / 1440)));
            }
            client.post(&route.endpoint).header("x-api-key", key).json(&body)
        }
        (Provider::Tavily, key) => {
            let key = key.ok_or_else(|| Failure::new(Problem::Key, "Tavily needs a key"))?;
            native_domains = true;
            let mut body = json!({"query": query.text, "max_results": count, "search_depth": "basic", "topic": "general"});
            if !query.domains.is_empty() {
                body["include_domains"] = json!(query.domains);
            }
            if let Some(freshness) = query.freshness {
                body["time_range"] = json!(freshness.as_str());
            }
            client.post(&route.endpoint).bearer_auth(key).json(&body)
        }
        (Provider::Brave, key) => {
            let key = key.ok_or_else(|| Failure::new(Problem::Key, "the Brave Search API needs a key"))?;
            let mut params = vec![("q", query.with_sites()), ("count", count.to_string())];
            if let Some(freshness) = query.freshness {
                let value = match freshness {
                    Freshness::Day => "pd",
                    Freshness::Week => "pw",
                    Freshness::Month => "pm",
                    Freshness::Year => "py",
                };
                params.push(("freshness", value.into()));
            }
            client.get(&route.endpoint).query(&params).header("Accept", "application/json").header("X-Subscription-Token", key)
        }
        (Provider::Searxng, _) => {
            let url = format!("{}/search", route.endpoint.trim_end_matches('/').trim_end_matches("/search"));
            let mut params = vec![("q", query.with_sites()), ("format", "json".into()), ("categories", "general".into())];
            if let Some(freshness) = query.freshness {
                params.push(("time_range", freshness.as_str().into()));
            }
            client.get(url).query(&params).header("Accept", "application/json")
        }
    };
    let response = request.send().await.map_err(|e| Failure::new(Problem::Service, format!("the request to {name} failed: {}", plain_error(&e))))?;
    let status = response.status();
    let retry_after = response.headers().get(reqwest::header::RETRY_AFTER).and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse::<u64>().ok()).map(Duration::from_secs);
    let text = response.text().await.map_err(|e| Failure::new(Problem::Service, format!("the answer of {name} cannot be read: {}", plain_error(&e))))?;
    if !status.is_success() {
        return Err(classify(provider, status.as_u16(), retry_after, &text));
    }
    let mut results = if provider.keyless_endpoint().is_some() && route.key.is_none() {
        let content = mcp_content(provider, &text)?;
        match provider {
            Provider::Exa => parse_exa_text(&content),
            _ => {
                let value: Value = serde_json::from_str(&content).map_err(|e| Failure::new(Problem::Service, format!("{name} gave results that are not JSON: {e}")))?;
                parse(provider, &value)
            }
        }
    } else {
        let value: Value = serde_json::from_str(&text).map_err(|e| Failure::new(Problem::Service, format!("{name} gave an answer that is not JSON: {e}")))?;
        parse(provider, &value)
    };
    results.hits.truncate(query.count);
    results.notes.splice(0..0, notes);
    if !query.domains.is_empty() && !native_domains {
        results.notes.push("The domains were applied as site: operators.".into());
    }
    Ok(results)
}

/// A JSON-RPC call of an MCP tool, without a session.
fn mcp_request(client: &reqwest::Client, endpoint: &str, tool: &str, arguments: Value) -> reqwest::RequestBuilder {
    client
        .post(endpoint)
        .header("Accept", "application/json, text/event-stream")
        .header("MCP-Protocol-Version", "2025-06-18")
        .json(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": tool, "arguments": arguments}}))
}

/// The text of the result of an MCP call. The body is JSON or a stream of
/// server-sent events. A tool error is classified as an HTTP error is.
fn mcp_content(provider: Provider, body: &str) -> Result<String, Failure> {
    let name = provider.as_str();
    let mut message = None;
    let parse = |payload: &str| serde_json::from_str::<Value>(payload.trim()).ok().filter(|v| v.get("id").is_some() && v.get("method").is_none());
    if let Some(value) = parse(body) {
        message = Some(value);
    } else {
        for line in body.lines() {
            if let Some(value) = line.strip_prefix("data:").and_then(parse) {
                message = Some(value);
                break;
            }
        }
    }
    let message = message.ok_or_else(|| Failure::new(Problem::Service, format!("{name} gave no MCP result")))?;
    if let Some(error) = message.get("error") {
        let text = error.get("message").and_then(Value::as_str).unwrap_or("an MCP error");
        return Err(Failure::new(Problem::Service, format!("{name} answered: {}", clip(text, 300))));
    }
    let result = message.get("result").cloned().unwrap_or_default();
    let text: String = result.get("content").and_then(Value::as_array).into_iter().flatten().filter_map(|c| c.get("text").and_then(Value::as_str)).collect::<Vec<_>>().join("\n");
    if result.get("isError").and_then(Value::as_bool) == Some(true) {
        let limited = result.pointer("/_meta/ai.exa~1rateLimited").and_then(Value::as_bool) == Some(true);
        let lower = text.to_ascii_lowercase();
        let problem = if limited || lower.contains("rate limit") || lower.contains("allowance") || lower.contains("quota") {
            Problem::Quota
        } else if lower.contains("api key") || lower.contains("unauthorized") {
            Problem::Key
        } else {
            Problem::Service
        };
        return Err(Failure::new(problem, format!("{name} answered: {}", clip(&text, 300))));
    }
    Ok(text)
}

/// The failure of an HTTP status.
fn classify(provider: Provider, status: u16, retry_after: Option<Duration>, body: &str) -> Failure {
    let name = provider.as_str();
    let detail = clip(&strip_tags(body), 300);
    let lower = body.to_ascii_lowercase();
    let (problem, hint) = match status {
        429 if lower.contains("free_allowance_exhausted") || lower.contains("daily") => (Problem::Daily, " The daily free allowance is used up."),
        429 if lower.contains("quota") || lower.contains("credit") || lower.contains("usage limit") => (Problem::Quota, " The quota or plan is used up."),
        429 => (Problem::RateLimited(retry_after), " The provider limits the rate."),
        402 => (Problem::Quota, " The free allowance or credit is used up."),
        403 if provider == Provider::Searxng => (Problem::Service, " SearXNG refuses JSON unless `json` is in search.formats of its settings.yml."),
        401 | 403 => (Problem::Key, " Check the key with /web key."),
        400 | 422 => (Problem::Request, ""),
        _ => (Problem::Service, ""),
    };
    Failure::new(problem, format!("{name} answered {status}: {}.{hint}", detail.trim()))
}

/// The date `days` days before today, as YYYY-MM-DD in UTC.
fn date_days_ago(days: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    civil_date(now / 86_400 - days.min(now / 86_400))
}

/// The calendar date of a count of days since 1970-01-01.
pub fn civil_date(days: u64) -> String {
    // The algorithm of Howard Hinnant for days to a civil date.
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// The hits of the JSON answer of a provider.
pub fn parse(provider: Provider, value: &Value) -> Results {
    let s = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_string);
    let items: Vec<&Value> = match provider {
        Provider::Brave => value.pointer("/web/results").and_then(Value::as_array).map(|a| a.iter().collect()).unwrap_or_default(),
        _ => value.get("results").and_then(Value::as_array).map(|a| a.iter().collect()).unwrap_or_default(),
    };
    let mut hits = Vec::new();
    for item in items {
        let Some(url) = s(item, "url") else { continue };
        let excerpt = match provider {
            Provider::Brave => {
                let mut parts = vec![s(item, "description").unwrap_or_default()];
                if let Some(extra) = item.get("extra_snippets").and_then(Value::as_array) {
                    parts.extend(extra.iter().filter_map(Value::as_str).map(str::to_string));
                }
                parts.join(" … ")
            }
            Provider::Tinyfish => s(item, "snippet").unwrap_or_default(),
            Provider::Exa => item.get("highlights").and_then(Value::as_array).map(|h| h.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" … ")).filter(|h| !h.is_empty()).or_else(|| s(item, "text")).unwrap_or_default(),
            _ => s(item, "content").unwrap_or_default(),
        };
        let date = match provider {
            Provider::Brave => s(item, "page_age").or_else(|| s(item, "age")),
            Provider::Tavily => s(item, "published_date"),
            Provider::Searxng | Provider::Exa => s(item, "publishedDate"),
            Provider::Tinyfish => s(item, "date"),
        }
        .map(|d| d.chars().take(10).collect());
        hits.push(Hit { title: clip(&strip_tags(&s(item, "title").unwrap_or_default()), 160), url, excerpt: clip(&strip_tags(&excerpt), EXCERPT), date });
    }
    let mut notes = Vec::new();
    if provider == Provider::Searxng {
        if let Some(engines) = value.get("unresponsive_engines").and_then(Value::as_array).filter(|a| !a.is_empty()) {
            notes.push(format!("{} SearXNG engines did not answer.", engines.len()));
        }
    }
    let cost = value.pointer("/costDollars/total").and_then(Value::as_f64);
    Results { hits, notes, cost }
}

/// The hits of the text answer of the keyless Exa MCP server: blocks of
/// Title, URL, Published and Highlights or Text lines.
pub fn parse_exa_text(text: &str) -> Results {
    let mut hits = Vec::new();
    for block in text.split("\n---\n") {
        let field = |name: &str| block.lines().find_map(|l| l.strip_prefix(name)).map(|v| v.trim().to_string()).filter(|v| !v.is_empty() && v != "N/A");
        let Some(url) = field("URL:") else { continue };
        let excerpt = ["Highlights:", "Text:"]
            .iter()
            .find_map(|label| block.find(label).map(|at| block[at + label.len()..].trim().to_string()))
            .unwrap_or_default();
        hits.push(Hit {
            title: clip(&field("Title:").unwrap_or_default(), 160),
            url,
            excerpt: clip(&excerpt.split_whitespace().collect::<Vec<_>>().join(" "), EXCERPT),
            date: field("Published:").map(|d| d.chars().take(10).collect()),
        });
    }
    Results { hits, notes: Vec::new(), cost: None }
}

/// Text without HTML tags and with the common entities decoded.
pub fn strip_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_tag = false;
    for c in text.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    let out = out
        .replace("&nbsp;", " ")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// At most `limit` characters, with an ellipsis when cut.
pub fn clip(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let mut out: String = text.chars().take(limit.saturating_sub(1)).collect();
    if let Some(space) = out.rfind(' ').filter(|i| *i > limit / 2) {
        out.truncate(space);
    }
    out.push('…');
    out
}

/// The message of a request error with its causes, without the URL, so
/// that no query parameter appears.
pub fn plain_error(error: &reqwest::Error) -> String {
    let mut text = if error.is_timeout() {
        "timed out".to_string()
    } else if error.is_connect() {
        "no connection".to_string()
    } else {
        error.without_url_ref().to_string()
    };
    let mut source = std::error::Error::source(error);
    while let Some(cause) = source {
        let cause_text = cause.to_string();
        if !text.contains(&cause_text) {
            text.push_str(": ");
            text.push_str(&cause_text);
        }
        source = cause.source();
    }
    text
}

trait WithoutUrl {
    fn without_url_ref(&self) -> String;
}

impl WithoutUrl for reqwest::Error {
    fn without_url_ref(&self) -> String {
        let mut text = self.to_string();
        if let Some(url) = self.url() {
            text = text.replace(url.as_str(), "the URL");
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brave_answers_are_parsed() {
        let value = json!({"web": {"results": [
            {"title": "<strong>egui</strong> - Rust", "url": "https://docs.rs/egui", "description": "An easy-to-use <strong>immediate mode</strong> GUI &amp; more", "page_age": "2026-11-02T10:00:00", "extra_snippets": ["Second part."]},
            {"title": "no url"}
        ]}});
        let results = parse(Provider::Brave, &value);
        assert_eq!(results.hits.len(), 1);
        let hit = &results.hits[0];
        assert_eq!(hit.title, "egui - Rust");
        assert_eq!(hit.excerpt, "An easy-to-use immediate mode GUI & more … Second part.");
        assert_eq!(hit.date.as_deref(), Some("2026-11-02"));
    }

    #[test]
    fn tavily_and_searxng_answers_are_parsed() {
        let tavily = parse(Provider::Tavily, &json!({"results": [{"title": "wgpu", "url": "https://wgpu.rs", "content": "x".repeat(900), "score": 0.9}]}));
        assert_eq!(tavily.hits[0].excerpt.chars().count(), EXCERPT);
        let searx = parse(Provider::Searxng, &json!({"results": [{"title": "A", "url": "https://a.org", "content": "text", "publishedDate": "2025-01-02T00:00:00"}], "unresponsive_engines": [["google", "timeout"]]}));
        assert_eq!(searx.hits[0].date.as_deref(), Some("2025-01-02"));
        assert_eq!(searx.notes.len(), 1);
    }

    #[test]
    fn tinyfish_mcp_results_are_parsed() {
        // The shape of a real keyless answer, shortened.
        let body = r#"{"jsonrpc":"2.0","result":{"content":[{"type":"text","text":"{\n  \"query\": \"egui wgpu CallbackTrait\",\n  \"results\": [\n    {\n      \"position\": 1,\n      \"site_name\": \"docs.rs\",\n      \"snippet\": \"// Required method\\nfn paint(\\n&self,\",\n      \"title\": \"CallbackTrait in egui_wgpu - Rust\",\n      \"url\": \"https://docs.rs/egui-wgpu/latest/egui_wgpu/trait.CallbackTrait.html\"\n    }\n  ]\n}"}]},"id":1}"#;
        let text = mcp_content(Provider::Tinyfish, body).unwrap();
        let results = parse(Provider::Tinyfish, &serde_json::from_str(&text).unwrap());
        assert_eq!(results.hits[0].title, "CallbackTrait in egui_wgpu - Rust");
        assert_eq!(results.hits[0].excerpt, "// Required method fn paint( &self,");
    }

    #[test]
    fn exa_rate_limits_in_event_streams_are_quota_problems() {
        let body = "event: message\ndata: {\"result\":{\"_meta\":{\"ai.exa/rateLimited\":true},\"content\":[{\"type\":\"text\",\"text\":\"You've hit Exa's free MCP rate limit.\"}],\"isError\":true},\"jsonrpc\":\"2.0\",\"id\":1}\n\n";
        let failure = mcp_content(Provider::Exa, body).unwrap_err();
        assert_eq!(failure.problem, Problem::Quota);
        let ok = "event: message\ndata: {\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"Title: egui\\nURL: https://docs.rs/egui\\nPublished: 2026-01-02T00:00:00.000Z\\nHighlights:\\nAn immediate mode GUI.\\n\\n---\\n\\nTitle: N/A\\nURL: https://github.com/emilk/egui\\nText: Source.\"}]},\"jsonrpc\":\"2.0\",\"id\":1}\n";
        let results = parse_exa_text(&mcp_content(Provider::Exa, ok).unwrap());
        assert_eq!(results.hits.len(), 2);
        assert_eq!(results.hits[0].date.as_deref(), Some("2026-01-02"));
        assert_eq!(results.hits[1].excerpt, "Source.");
    }

    #[test]
    fn statuses_decide_the_cooldown() {
        assert_eq!(classify(Provider::Brave, 429, Some(Duration::from_secs(7)), "slow down").problem, Problem::RateLimited(Some(Duration::from_secs(7))));
        assert_eq!(classify(Provider::Tinyfish, 429, None, r#"{"error":{"code":"RATE_LIMIT_EXCEEDED","details":{"reason":"free_allowance_exhausted"}}}"#).problem, Problem::Daily);
        assert_eq!(classify(Provider::Tinyfish, 402, None, "INSUFFICIENT_CREDITS").problem, Problem::Quota);
        assert_eq!(classify(Provider::Tavily, 401, None, "").problem, Problem::Key);
        assert_eq!(classify(Provider::Exa, 503, None, "").problem, Problem::Service);
        assert_eq!(classify(Provider::Exa, 400, None, "bad").problem, Problem::Request);
        assert_eq!(Problem::RateLimited(None).cooldown(0), Some(Duration::from_secs(60)));
        assert_eq!(Problem::Daily.cooldown(86_400 + 3600), Some(Duration::from_secs(82_800)), "until 00:00 UTC");
        assert_eq!(Problem::Request.cooldown(0), None);
    }

    #[test]
    fn domains_become_site_operators() {
        let mut query = Query { text: "paint callback".into(), count: 5, domains: vec!["docs.rs".into()], freshness: None };
        assert_eq!(query.with_sites(), "paint callback site:docs.rs");
        query.domains.push("github.com".into());
        assert_eq!(query.with_sites(), "paint callback (site:docs.rs OR site:github.com)");
    }

    #[test]
    fn civil_dates_are_correct() {
        assert_eq!(civil_date(0), "1970-01-01");
        assert_eq!(civil_date(20_804), "2026-12-17");
    }
}
