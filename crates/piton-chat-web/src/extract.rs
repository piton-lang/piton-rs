//! Turns retrieved content into Markdown for the model.
//!
//! HTML goes through htmd. The converter keeps the main or article element
//! when the page has one, and removes the chrome of the page. Links get
//! absolute URLs. Code blocks keep their language.

use htmd::element_handler::{Element, HandlerResult, Handlers};
use htmd::node::Node;
use htmd::HtmlToMarkdown;

/// The kind of a retrieved document. A later kind, such as a PDF, adds an
/// extractor here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Html,
    Markdown,
    Text,
    Json,
}

impl Kind {
    /// The kind for a content type, or `None` for a type that has no
    /// extractor.
    pub fn from_content_type(content_type: &str, url: &str) -> Option<Kind> {
        let essence = content_type.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
        let path = url.split(['?', '#']).next().unwrap_or(url).to_ascii_lowercase();
        match essence.as_str() {
            "text/html" | "application/xhtml+xml" => Some(Kind::Html),
            "text/markdown" | "text/x-markdown" => Some(Kind::Markdown),
            "application/json" | "application/ld+json" | "application/problem+json" => Some(Kind::Json),
            _ if essence.ends_with("+json") => Some(Kind::Json),
            // Raw files of code hosts often come as text/plain.
            "text/plain" | "" if path.ends_with(".md") || path.ends_with(".markdown") => Some(Kind::Markdown),
            "" if path.ends_with(".json") => Some(Kind::Json),
            "" => Some(Kind::Html),
            _ if essence.starts_with("text/") => Some(Kind::Text),
            "application/xml" | "application/javascript" | "application/toml" | "application/x-yaml" | "application/yaml" => Some(Kind::Text),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Html => "HTML",
            Kind::Markdown => "Markdown",
            Kind::Text => "text",
            Kind::Json => "JSON",
        }
    }
}

/// The text of a document and its title.
pub struct Extracted {
    pub title: Option<String>,
    pub text: String,
}

/// Extracts the readable content.
pub fn extract(kind: Kind, body: &str, base: &url::Url) -> Extracted {
    match kind {
        Kind::Html => html(body, base),
        Kind::Json => {
            let text = serde_json::from_str::<serde_json::Value>(body)
                .ok()
                .and_then(|value| serde_json::to_string_pretty(&value).ok())
                .unwrap_or_else(|| body.to_string());
            Extracted { title: None, text: format!("```json\n{text}\n```") }
        }
        Kind::Markdown => Extracted { title: body.lines().find_map(|l| l.strip_prefix("# ")).map(|t| t.trim().to_string()), text: body.trim().to_string() },
        Kind::Text => Extracted { title: None, text: body.trim().to_string() },
    }
}

/// Elements that are chrome, not content.
const SKIP: &[&str] = &[
    "script", "style", "noscript", "template", "nav", "header", "footer", "aside", "form", "button", "input", "select", "textarea", "dialog", "iframe",
    "svg", "canvas", "video", "audio", "img", "picture", "object", "embed", "link", "meta",
    // The toolbar and search of rustdoc.
    "rustdoc-toolbar", "rustdoc-search",
];

fn html(body: &str, base: &url::Url) -> Extracted {
    let base_for_links = base.clone();
    let converter = HtmlToMarkdown::builder()
        .skip_tags(SKIP.to_vec())
        .options(htmd::options::Options {
            bullet_list_marker: htmd::options::BulletListMarker::Dash,
            ul_bullet_spacing: 1,
            ol_number_spacing: 1,
            pad_table_cells: false,
            bare_pre_as_code_block: true,
            ..Default::default()
        })
        .add_handler(vec!["a"], move |handlers: &dyn Handlers, element: &Element| -> Option<HandlerResult> { Some(link(handlers, element, &base_for_links).into()) })
        .add_handler(vec!["pre"], |handlers: &dyn Handlers, element: &Element| -> Option<HandlerResult> { Some(code_block(handlers, element).into()) })
        .build();
    let Ok(tree) = converter.html_to_tree(body) else {
        return Extracted { title: None, text: String::new() };
    };
    let root = tree.root();
    let title = root.find(|n| n.tag_name() == Some("title")).map(|n| collapse(&text_of(&n))).filter(|t| !t.is_empty());
    // The main content: a main element, else one article, else the role.
    let main = root
        .find(|n| n.tag_name() == Some("main"))
        .or_else(|| root.find(|n| n.attr("role").is_some_and(|role| &*role == "main")))
        .or_else(|| root.find(|n| n.tag_name() == Some("article")));
    let text = match &main {
        Some(node) => converter.convert(node),
        None => converter.convert(&tree),
    }
    .unwrap_or_default();
    // A main element that holds almost nothing is a wrong guess.
    let text = if main.is_some() && text.trim().len() < 200 { converter.convert(&tree).unwrap_or(text) } else { text };
    Extracted { title, text: tidy(&text) }
}

/// A link with an absolute URL. A link inside code, to the same page or to
/// a script becomes its text.
fn link(handlers: &dyn Handlers, element: &Element, base: &url::Url) -> String {
    let text = handlers.walk_children_content(element.node, element.context);
    let label = text.trim();
    // rustdoc marks each heading with a § link.
    if label == "§" {
        return String::new();
    }
    if element.context.literal || label.is_empty() {
        return text;
    }
    let href = element.node.attr("href").map(|h| h.trim().to_string()).unwrap_or_default();
    if href.is_empty() || href.starts_with('#') || href.to_ascii_lowercase().starts_with("javascript:") {
        return text;
    }
    let target = base.join(&href).map(|u| u.to_string()).unwrap_or(href);
    if target.starts_with("http://") || target.starts_with("https://") {
        format!("[{label}]({})", target.replace(' ', "%20").replace(')', "%29"))
    } else {
        text
    }
}

/// A fenced code block with the language from the classes of the block,
/// its code element or its parent.
fn code_block(_handlers: &dyn Handlers, element: &Element) -> String {
    let node = element.node;
    let mut code = String::new();
    collect_code(node, &mut code);
    let code = code.trim_matches('\n');
    if code.trim().is_empty() {
        return String::new();
    }
    let code_child = node.find(|c| c.tag_name() == Some("code"));
    let classes = [Some(node.clone()), code_child, node.parent()]
        .into_iter()
        .flatten()
        .filter_map(|n| n.attr("class").map(|c| c.to_string()).or_else(|| n.attr("data-lang").map(|l| format!("language-{l}"))))
        .collect::<Vec<_>>()
        .join(" ");
    let language = language(&classes).unwrap_or_default();
    let longest = code.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat((longest + 1).max(3));
    format!("\n\n{fence}{language}\n{code}\n{fence}\n\n")
}

/// The language that a class list names, such as `language-rust`,
/// `lang-toml`, `highlight-source-js`, `brush: html` or rustdoc's `rust`.
fn language(classes: &str) -> Option<String> {
    let words: Vec<&str> = classes.split(|c: char| c.is_whitespace() || c == ';').filter(|w| !w.is_empty()).collect();
    for (i, word) in words.iter().enumerate() {
        for prefix in ["language-", "lang-", "highlight-source-", "sourceCode-"] {
            if let Some(name) = word.strip_prefix(prefix) {
                return Some(name.to_ascii_lowercase());
            }
        }
        if *word == "brush:" {
            return words.get(i + 1).map(|w| w.to_ascii_lowercase());
        }
    }
    words.iter().any(|w| *w == "rust" || w.starts_with("rust-")).then(|| "rust".to_string())
}

/// The text of a node and its descendants, with line breaks for `br` and
/// for block elements inside code (some highlighters put a line in a div).
fn collect_code(node: &Node<'_>, out: &mut String) {
    if let Some(text) = node.text() {
        out.push_str(&text);
        return;
    }
    let children = node.children();
    for child in children.iter() {
        match child.tag_name() {
            Some("br") => out.push('\n'),
            Some("div" | "p" | "li" | "tr") => {
                collect_code(&child, out);
                if !out.ends_with('\n') {
                    out.push('\n');
                }
            }
            // Line numbers of a gutter are not code.
            Some(_) if child.attr("class").is_some_and(|c| c.contains("line-number") || c.contains("linenos") || c.contains("gutter")) => {}
            _ => collect_code(&child, out),
        }
    }
}

fn text_of(node: &Node<'_>) -> String {
    let mut out = String::new();
    collect_code(node, &mut out);
    out
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Removes runs of blank lines and trailing spaces outside code blocks.
fn tidy(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut blank = 0;
    let mut fence: Option<String> = None;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if let Some(open) = &fence {
            out.push_str(line);
            out.push('\n');
            if trimmed.starts_with(open.as_str()) && trimmed.trim_end().chars().all(|c| c == '`') {
                fence = None;
            }
            continue;
        }
        if trimmed.starts_with("```") {
            fence = Some(trimmed.chars().take_while(|c| *c == '`').collect());
        }
        let line = line.trim_end();
        if line.is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
        } else {
            blank = 0;
        }
        out.push_str(line);
        out.push('\n');
    }
    out.trim().to_string()
}

/// The headings of Markdown text, outside code blocks, with their byte
/// offsets: (level, text, offset).
pub fn headings(text: &str) -> Vec<(usize, String, usize)> {
    let mut found = Vec::new();
    let mut offset = 0;
    let mut in_code = false;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_code = !in_code;
        } else if !in_code && trimmed.starts_with('#') {
            let level = trimmed.chars().take_while(|c| *c == '#').count();
            let title = trimmed[level..].trim();
            if level <= 6 && !title.is_empty() && trimmed[level..].starts_with(' ') {
                found.push((level, plain(title), offset));
            }
        }
        offset += line.len();
    }
    found
}

/// Markdown inline text as plain text: links become their text, and
/// backslash escapes are removed.
pub fn plain(text: &str) -> String {
    static LINK: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let link = LINK.get_or_init(|| regex::Regex::new(r"\[([^\]]*)\]\([^)]*\)").expect("the pattern is valid"));
    let text = link.replace_all(text, "$1");
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.peek().is_some_and(|n| n.is_ascii_punctuation()) {
            continue;
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn convert(html_text: &str) -> Extracted {
        html(html_text, &url::Url::parse("https://docs.example.org/guide/start.html").unwrap())
    }

    #[test]
    fn main_content_keeps_structure_and_drops_chrome() {
        let page = r##"<html><head><title>Start | Example</title><style>p{}</style></head><body>
            <nav><a href="/">Home</a><a href="/blog">Blog</a></nav>
            <main>
              <h1>Getting started</h1>
              <p>Read the <a href="../api/index.html">API reference</a> and the <a href="#install">install</a> notes.</p>
              <h2 id="install">Install</h2>
              <pre><code class="language-rust">fn main() {
    println!("hi &lt;3");
}</code></pre>
              <div class="highlight highlight-source-toml"><pre>[dependencies]
egui = "0.38"</pre></div>
              <table><thead><tr><th>Option</th><th>Default</th></tr></thead><tbody><tr><td>vsync</td><td>true</td></tr></tbody></table>
              <ul><li>one</li><li>two</li></ul>
            </main>
            <footer>Copyright</footer><script>alert(1)</script></body></html>"##;
        let out = convert(page);
        assert_eq!(out.title.as_deref(), Some("Start | Example"));
        let text = out.text;
        assert!(text.contains("# Getting started"), "{text}");
        assert!(text.contains("[API reference](https://docs.example.org/api/index.html)"), "{text}");
        assert!(text.contains("the install notes"), "a link to the same page is its text: {text}");
        assert!(text.contains("```rust\nfn main() {\n    println!(\"hi <3\");\n}\n```"), "{text}");
        assert!(text.contains("```toml\n[dependencies]\negui = \"0.38\"\n```"), "{text}");
        assert!(text.contains("| Option | Default |") && text.contains("| vsync | true |"), "{text}");
        assert!(text.contains("- one\n- two"), "{text}");
        for chrome in ["Home", "Blog", "Copyright", "alert", "p{}"] {
            assert!(!text.contains(chrome), "{chrome} is chrome: {text}");
        }
    }

    #[test]
    fn links_inside_code_are_text_and_languages_are_found() {
        let out = convert(r#"<main><pre class="rust item-decl"><code>pub trait <a href="trait.Send.html">Send</a> {}</code></pre><p>Enough text so that the main element is not a wrong guess, with some more words here to pass the bound of two hundred characters for the main content check of the extractor.</p></main>"#);
        assert!(out.text.contains("```rust\npub trait Send {}\n```"), "{}", out.text);
        assert_eq!(language("brush: html notranslate"), Some("html".into()));
        assert_eq!(language("example-wrap"), None);
    }

    #[test]
    fn headings_skip_code_and_give_offsets() {
        let text = "# A\ntext\n```\n# not a heading\n```\n## B\n";
        let found = headings(text);
        assert_eq!(found.len(), 2);
        assert_eq!((found[1].0, found[1].1.as_str()), (2, "B"));
        assert_eq!(plain("impl\\<T> [Vec](https://doc.rust-lang.org/vec)\\<T>"), "impl<T> Vec<T>");
        assert_eq!(&text[found[1].2..found[1].2 + 4], "## B");
    }

    #[test]
    fn kinds_follow_the_content_type() {
        assert_eq!(Kind::from_content_type("text/html; charset=utf-8", "https://a/b"), Some(Kind::Html));
        assert_eq!(Kind::from_content_type("application/json", "https://a/b"), Some(Kind::Json));
        assert_eq!(Kind::from_content_type("text/plain", "https://raw.example/README.md"), Some(Kind::Markdown));
        assert_eq!(Kind::from_content_type("application/pdf", "https://a/b.pdf"), None);
        let json = extract(Kind::Json, "{\"a\":1}", &url::Url::parse("https://a/").unwrap());
        assert!(json.text.starts_with("```json\n{\n  \"a\": 1\n}"));
    }
}
