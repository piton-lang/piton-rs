//! A component file with markup and scripts: Svelte or Vue.
//!
//! piton: ImportAnalysis.syntax
//!
//! The grammar of the markup finds the scripts and the texts. The scripts keep
//! their place in the file, so a parser gives the lines of the file.

use tree_sitter::Node;

use crate::index::{shown_values, Lang};

/// The attributes whose value a person reads or a screen reader speaks.
pub const SPOKEN: &[&str] = &["aria-label", "aria-description", "aria-placeholder", "aria-roledescription", "alt", "title", "placeholder", "label"];

pub struct Component {
    /// The text with a space in the place of each byte outside the scripts.
    pub scripts: String,
    /// The texts that a person reads, with the line of each.
    pub texts: Vec<(String, usize)>,
}

/// The name of the grammar for the markup of a component.
fn markup(language: Lang) -> Option<&'static str> {
    match language {
        Lang::Svelte => Some("svelte"),
        Lang::Vue => Some("html"),
        _ => None,
    }
}

pub fn read(language: Lang, text: &str) -> Option<Component> {
    let tree = crate::grammars::parse(markup(language)?, text)?;
    let (mut scripts, mut texts) = (Vec::new(), Vec::new());
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        match node.kind() {
            "script_element" => {
                let mut cursor = node.walk();
                scripts.extend(node.children(&mut cursor).filter(|n| n.kind() == "raw_text").map(|n| n.byte_range()));
                continue;
            }
            "style_element" | "comment" => continue,
            "attribute" => {
                attribute(node, text, &mut texts);
                continue;
            }
            _ => {}
        }
        let mut cursor = node.walk();
        let children: Vec<Node> = node.children(&mut cursor).collect();
        // Adjacent texts and values are one text for the person who reads it.
        for run in children.chunk_by(|a, b| inline(a) && inline(b)).filter(|run| inline(&run[0])) {
            let (start, end) = (run[0].start_byte(), run[run.len() - 1].end_byte());
            keep(&mut texts, &text[start..end], run[0].start_position().row + 1);
            for value in run.iter().filter(|n| n.kind() == "expression") {
                expression(*value, text, &mut texts);
            }
        }
        stack.extend(children.into_iter().filter(|n| !inline(n)));
    }
    let mut masked = String::with_capacity(text.len());
    for (at, c) in text.char_indices() {
        if c == '\n' || scripts.iter().any(|r| r.contains(&at)) {
            masked.push(c);
        } else {
            masked.extend(std::iter::repeat_n(' ', c.len_utf8()));
        }
    }
    texts.sort_by_key(|(_, line)| *line);
    Some(Component { scripts: masked, texts })
}

fn inline(node: &Node) -> bool {
    matches!(node.kind(), "text" | "entity" | "expression")
}

/// Adds the texts that are possible values of an expression in braces.
fn expression(node: Node, text: &str, out: &mut Vec<(String, usize)>) {
    let own = &text[node.byte_range()];
    let code = own.strip_prefix('{').and_then(|o| o.strip_suffix('}')).unwrap_or(own);
    for (value, line) in shown_values(code) {
        keep(out, &value, node.start_position().row + line);
    }
}

fn attribute(node: Node, text: &str, out: &mut Vec<(String, usize)>) {
    let mut cursor = node.walk();
    let children: Vec<Node> = node.named_children(&mut cursor).collect();
    let [name, value, ..] = children[..] else { return };
    let name = &text[name.byte_range()];
    // Vue marks a value that is code.
    let plain = name.trim_start_matches("v-bind:").trim_start_matches(':');
    if !SPOKEN.contains(&plain.to_ascii_lowercase().as_str()) {
        return;
    }
    let line = value.start_position().row + 1;
    let own = text[value.byte_range()].trim_matches(['"', '\'']);
    if value.kind() == "expression" {
        expression(value, text, out);
    } else if plain != name {
        for (value, at) in shown_values(own) {
            keep(out, &value, line + at - 1);
        }
    } else {
        keep(out, own, line);
    }
}

/// Adds a text when it has a word. The name of a value is no word.
pub fn keep(out: &mut Vec<(String, usize)>, text: &str, line: usize) {
    let text = text.replace("&nbsp;", " ").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&");
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut depth = 0;
    let words = text.chars().filter(|c| {
        depth += i32::from(*c == '{');
        let outside = depth == 0;
        depth -= i32::from(*c == '}');
        outside && c.is_alphabetic()
    });
    if words.count() > 1 {
        out.push((text, line));
    }
}
