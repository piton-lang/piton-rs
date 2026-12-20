//! The download of a grammar after the user agreed.
//!
//! piton: SourceGrammars.download

use std::time::Duration;

use futures::StreamExt;
use piton_source::grammars::{install, Entry, LARGEST};

/// The longest time without data. A slow connection can need more in total.
const STALL: Duration = Duration::from_secs(20);

/// The downloads at the same time.
const PARALLEL: usize = 3;

/// The site of a grammar, for the question to the user.
pub fn site(entry: &Entry) -> String {
    url::Url::parse(entry.url).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default()
}

/// The languages and the sites of some grammars, for the display.
pub fn describe(entries: &[&Entry]) -> (String, String) {
    let sites: std::collections::BTreeSet<String> = entries.iter().map(|e| site(e)).collect();
    (entries.iter().map(|e| e.title).collect::<Vec<_>>().join(", "), sites.into_iter().collect::<Vec<_>>().join(", "))
}

/// Downloads one grammar, checks it and keeps it.
async fn download(client: &reqwest::Client, entry: &'static Entry) -> Result<(), String> {
    let fail = |e: reqwest::Error| format!("the grammar for {} did not arrive: {}", entry.title, e.without_url());
    let mut response = client.get(entry.url).send().await.and_then(reqwest::Response::error_for_status).map_err(fail)?;
    let mut module = Vec::new();
    while let Some(part) = response.chunk().await.map_err(fail)? {
        module.extend_from_slice(&part);
        if module.len() > LARGEST {
            return Err(format!("the grammar for {} is larger than the limit", entry.title));
        }
    }
    tokio::task::spawn_blocking(move || install(entry, &module)).await.map_err(|e| e.to_string())?
}

/// Downloads the grammars. Gives one line for each that failed.
pub async fn fetch(entries: &[&'static Entry]) -> Vec<String> {
    let client = match reqwest::Client::builder().https_only(true).connect_timeout(Duration::from_secs(10)).read_timeout(STALL).user_agent(concat!("piton-chat/", env!("CARGO_PKG_VERSION"))).build() {
        Ok(client) => client,
        Err(e) => return vec![e.to_string()],
    };
    let mut requests: Vec<crate::provider::BoxFuture<'_, Result<(), String>>> = Vec::new();
    for entry in entries {
        let client = &client;
        requests.push(Box::pin(async move {
            // A transfer that stopped gets one more attempt.
            match download(client, entry).await {
                Err(_) => download(client, entry).await,
                done => done,
            }
        }));
    }
    futures::stream::iter(requests).buffer_unordered(PARALLEL).filter_map(|r| async move { r.err() }).collect().await
}

#[cfg(test)]
mod tests {
    use piton_source::grammars::CATALOGUE;

    /// Downloads the whole catalogue, so a moved or changed module shows.
    #[tokio::test]
    #[ignore = "uses the network, and PITON_GRAMMARS names an empty directory"]
    async fn each_grammar_of_the_catalogue_arrives() {
        assert!(std::env::var_os("PITON_GRAMMARS").is_some(), "the test does not write into the directory of the user");
        let failed = super::fetch(&CATALOGUE.iter().collect::<Vec<_>>()).await;
        assert!(failed.is_empty(), "{failed:?}");
        assert!(piton_source::grammars::offers(["java", "cpp", "lua"].into_iter()).is_empty());
    }
}
