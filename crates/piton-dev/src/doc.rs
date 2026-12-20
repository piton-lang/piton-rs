//! A small writer for output that is Markdown for agents, or plain text
//! for people. Both forms have the same content and the same order.

/// The output forms of the query commands and tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Plain text for a terminal.
    Text,
    /// Markdown, for an agent or a document.
    Markdown,
    /// Structured JSON for tools.
    Json,
}

impl Format {
    pub fn parse(text: &str) -> Option<Format> {
        match text {
            "text" | "human" | "plain" => Some(Format::Text),
            "markdown" | "md" => Some(Format::Markdown),
            "json" => Some(Format::Json),
            _ => None,
        }
    }
}

/// A document under construction.
pub struct Doc {
    pub markdown: bool,
    out: String,
    /// The most bytes before the writer stops. Zero means no limit.
    pub limit: usize,
    /// The headings of the sections that the limit left out.
    pub omitted: Vec<String>,
    /// The count of lines that the limit left out.
    omitted_lines: usize,
    /// Notes that always go at the end, outside the limit.
    notes: Vec<String>,
    full: bool,
}

impl Doc {
    pub fn new(format: Format) -> Doc {
        Doc { markdown: format != Format::Text, out: String::new(), limit: 0, omitted: Vec::new(), omitted_lines: 0, notes: Vec::new(), full: false }
    }

    pub fn with_limit(mut self, limit: usize) -> Doc {
        self.limit = limit;
        self
    }

    /// True when the document reached its limit. A caller then stops and
    /// records what it left out.
    pub fn is_full(&self) -> bool {
        self.full
    }

    fn room(&mut self, text: &str, heading: Option<&str>) -> bool {
        if !self.full && self.limit > 0 && self.out.len() + text.len() > self.limit {
            self.full = true;
        }
        if self.full {
            match heading {
                Some(heading) => self.omitted.push(heading.to_string()),
                None => self.omitted_lines += text.lines().count().max(1),
            }
            return false;
        }
        true
    }

    /// A note that goes at the end of the document also when the document
    /// is full.
    pub fn note(&mut self, text: &str) {
        self.notes.push(text.to_string());
    }

    pub fn heading(&mut self, level: usize, text: &str) {
        let line = if self.markdown {
            format!("{} {text}\n\n", "#".repeat(level.clamp(1, 6)))
        } else if level <= 1 {
            format!("{text}\n{}\n\n", "=".repeat(text.chars().count().min(72)))
        } else if level == 2 {
            format!("{text}\n{}\n\n", "-".repeat(text.chars().count().min(72)))
        } else {
            format!("{text}\n")
        };
        if !self.out.is_empty() && !self.out.ends_with("\n\n") {
            self.out.push('\n');
        }
        if self.room(&line, Some(text)) {
            self.out.push_str(&line);
        }
    }

    pub fn line(&mut self, text: &str) {
        let line = format!("{text}\n");
        if self.room(&line, None) {
            self.out.push_str(&line);
        }
    }

    pub fn blank(&mut self) {
        if !self.out.ends_with("\n\n") && !self.out.is_empty() {
            self.out.push('\n');
        }
    }

    pub fn item(&mut self, text: &str) {
        self.item_at(0, text);
    }

    pub fn item_at(&mut self, depth: usize, text: &str) {
        let bullet = if self.markdown { "- " } else { "• " };
        let indent = "  ".repeat(depth);
        let mut lines = text.lines();
        let mut out = format!("{indent}{bullet}{}\n", lines.next().unwrap_or(""));
        for rest in lines {
            out.push_str(&format!("{indent}  {rest}\n"));
        }
        if self.room(&out, None) {
            self.out.push_str(&out);
        }
    }

    /// A block of text that keeps its lines: a code fence in Markdown, an
    /// indent in plain text.
    pub fn block(&mut self, language: &str, text: &str) {
        let out = if self.markdown {
            let fence = if text.contains("```") { "````" } else { "```" };
            format!("{fence}{language}\n{}\n{fence}\n", text.trim_end_matches('\n'))
        } else {
            text.lines().map(|line| format!("    {line}\n")).collect()
        };
        if self.room(&out, None) {
            self.out.push_str(&out);
        }
    }

    /// Inline code.
    pub fn code(&self, text: &str) -> String {
        if self.markdown {
            format!("`{text}`")
        } else {
            text.to_string()
        }
    }

    pub fn bold(&self, text: &str) -> String {
        if self.markdown {
            format!("**{text}**")
        } else {
            text.to_string()
        }
    }

    /// The document, with a note of what the limit left out.
    pub fn finish(mut self) -> String {
        let mut out = self.out.trim_end().to_string();
        out.push('\n');
        if self.full {
            let mut note = format!("\n[Output limit of {} bytes reached.", self.limit);
            if self.omitted_lines > 0 {
                note.push_str(&format!(" {} more line(s) omitted.", self.omitted_lines));
            }
            if !self.omitted.is_empty() {
                let shown: Vec<String> = self.omitted.iter().take(12).cloned().collect();
                let more = if self.omitted.len() > 12 { format!(" and {} more", self.omitted.len() - 12) } else { String::new() };
                note.push_str(&format!(" Sections not shown: {}{more}.", shown.join("; ")));
            }
            note.push_str(" Ask for a part specifically, or raise the limit.]\n");
            out.push_str(&note);
        }
        for note in self.notes.drain(..) {
            out.push('\n');
            out.push_str(&note);
            out.push('\n');
        }
        out
    }
}
