//! Credentials stay out of tool output, transcripts and logs.

use std::collections::BTreeSet;

/// The names of environment variables that hold credentials. Commands run
/// without them.
pub fn credential_vars(configured: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut names: BTreeSet<String> = configured.into_iter().filter(|name| !name.is_empty()).collect();
    for (name, _) in std::env::vars_os() {
        let Some(name) = name.to_str() else { continue };
        let upper = name.to_ascii_uppercase();
        let suspicious = ["API_KEY", "_TOKEN", "SECRET", "PASSWORD", "ACCESS_KEY", "PRIVATE_KEY", "CREDENTIAL"]
            .iter()
            .any(|part| upper.contains(part));
        if suspicious {
            names.insert(name.to_string());
        }
    }
    names.into_iter().collect()
}

/// True for a word that looks like a key. Such a word has a known prefix
/// and a long tail. Or it is a long run of mixed letters and digits.
pub fn looks_like_key(word: &str) -> bool {
    const PREFIXES: &[&str] = &["sk-", "sk_", "ghp_", "gho_", "github_pat_", "xoxb-", "xoxp-", "AKIA", "AIza", "glpat-", "hf_"];
    let word = word.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_');
    if PREFIXES.iter().any(|prefix| word.starts_with(prefix)) && word.len() >= 20 {
        return true;
    }
    if word.len() < 32 || !word.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return false;
    }
    let digits = word.chars().filter(char::is_ascii_digit).count();
    let upper = word.chars().filter(char::is_ascii_uppercase).count();
    let lower = word.chars().filter(char::is_ascii_lowercase).count();
    // A hex digest or a path segment is common in output and is not a key.
    let hex = word.chars().all(|c| c.is_ascii_hexdigit());
    !hex && digits >= 4 && upper >= 4 && lower >= 4
}

/// Replaces the values of the credentials in `known` and each word that
/// looks like a key.
pub fn redact(text: &str, known: &[String]) -> String {
    let mut out = text.to_string();
    for value in known.iter().filter(|value| value.len() >= 8) {
        if out.contains(value.as_str()) {
            out = out.replace(value.as_str(), "[REDACTED]");
        }
    }
    if !out.split(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == '=').any(looks_like_key) {
        return out;
    }
    let mut result = String::with_capacity(out.len());
    let mut word = String::new();
    let flush = |word: &mut String, result: &mut String| {
        if looks_like_key(word) {
            result.push_str("[REDACTED]");
        } else {
            result.push_str(word);
        }
        word.clear();
    };
    for c in out.chars() {
        if c.is_whitespace() || c == '"' || c == '\'' || c == '=' {
            flush(&mut word, &mut result);
            result.push(c);
        } else {
            word.push(c);
        }
    }
    flush(&mut word, &mut result);
    result
}

/// The values of the credential variables, for [`redact`].
pub fn credential_values(names: &[String]) -> Vec<String> {
    names.iter().filter_map(|name| std::env::var(name).ok()).filter(|value| value.len() >= 8).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_keys_but_not_digests() {
        let text = "key=sk-ant-api03-abcdefghijklmnopqrstuv and sha 3f786850e387550fdab836ed7e6dc881de23001b";
        let out = redact(text, &[]);
        assert!(out.contains("key=[REDACTED]"), "{out}");
        assert!(out.contains("3f786850e387550fdab836ed7e6dc881de23001b"));
        assert_eq!(redact("token hunter2hunter2 here", &["hunter2hunter2".into()]), "token [REDACTED] here");
    }
}
