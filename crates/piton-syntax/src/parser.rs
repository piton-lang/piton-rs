//! The layout parser.
//!
//! Whitespace gives the structure of Piton. Thus, lines and indentation control
//! the outer grammar, not a token stream. This module changes source text into
//! a typed [`SourceFile`] and a lossless rowan tree. [`crate::expr`] parses the
//! inner text of expressions. [`crate::prose`] parses the inner text of prose.

use std::path::{Path, PathBuf};

use piton_core::{Diagnostic, Span};
use rowan::{GreenNode, GreenNodeBuilder};

use crate::ast::*;
use crate::kind::{SyntaxKind, SyntaxNode};
use crate::prose;

/// The parse result of one file.
pub struct Parse {
    pub green: GreenNode,
    pub file: SourceFile,
    pub diagnostics: Vec<Diagnostic>,
}

impl Parse {
    pub fn syntax(&self) -> SyntaxNode {
        SyntaxNode::new_root(self.green.clone())
    }

    pub fn has_errors(&self) -> bool {
        self.diagnostics.iter().any(Diagnostic::is_error)
    }
}

/// Parses a `.pi` source file.
pub fn parse(source: &str, path: &Path) -> Parse {
    let lines = scan_lines(source, path);
    let mut parser = Parser {
        source,
        file: path.to_path_buf(),
        lines: lines.lines,
        pos: 0,
        depth: 0,
        events: Vec::new(),
        diagnostics: lines.diagnostics,
    };
    let file = parser.parse_file();
    let events = std::mem::take(&mut parser.events);
    let mut diagnostics = std::mem::take(&mut parser.diagnostics);
    let green = build_green(source, &events, &mut diagnostics);
    Parse {
        green,
        file,
        diagnostics,
    }
}

// ---------------------------------------------------------------------------
// The line scanner
// ---------------------------------------------------------------------------

/// The role of a line in relation to multi-line escape blocks.
///
/// A line that contains only a run of backslashes is a delimiter of a block.
/// The content of that block is literal. The delimiters are syntax, and the
/// parser consumes them. A run in a line of text keeps the inline sense.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EscapeRole {
    None,
    /// The first line. It holds the length of the backslash run.
    Open(usize),
    /// Literal content.
    Body,
    /// The last line.
    Close,
}

#[derive(Debug, Clone)]
pub(crate) struct Line {
    pub(crate) indent: usize,
    /// The offset of the first character that is not whitespace.
    pub(crate) content_start: usize,
    /// The offset directly after the last character. It does not include the
    /// line terminator.
    pub(crate) end: usize,
    /// The offset of the start of the line. It includes the indentation.
    pub(crate) start: usize,
    /// The source text without indentation and without a comment at the end.
    pub(crate) code: String,
    /// The span of `code` in the file.
    pub(crate) code_span: Span,
    pub(crate) blank: bool,
    pub(crate) escape: EscapeRole,
}

impl Line {
    fn span(&self) -> Span {
        Span::new(self.start, self.end)
    }
}

pub(crate) struct ScannedLines {
    pub(crate) lines: Vec<Line>,
    pub(crate) diagnostics: Vec<Diagnostic>,
}

pub(crate) fn scan_lines(source: &str, path: &Path) -> ScannedLines {
    let mut lines = Vec::new();
    let mut diagnostics = Vec::new();

    // piton: FilesAndModules.SourceFilesAndModules
    // A byte order mark at the start of the file is not content. The spans
    // keep the offsets of the file, so they start after the mark.
    let bom = if source.starts_with('\u{FEFF}') { '\u{FEFF}'.len_utf8() } else { 0 };
    let mut offset = bom;
    let mut raw: Vec<(usize, &str)> = Vec::new();
    for line in source[bom..].split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\n', '\r']);
        raw.push((offset, trimmed));
        offset += line.len();
    }
    if source[bom..].is_empty() {
        raw.push((bom, ""));
    }

    // piton: Escaping.multiLine
    // Pass one finds multi-line escape blocks. A block opens and closes on a
    // line that contains only a backslash run. The content of the block is
    // literal. The parser consumes the delimiters and does not emit them.
    //
    // piton: Strings.codeBlocks
    // Code fences are not special. To Piton, they are only text. Thus, the
    // parser parses all the text in them. To keep an example literal, put an
    // escape block in its fence.
    let mut escape_roles = vec![EscapeRole::None; raw.len()];
    let mut escape: Option<(usize, usize)> = None; // (line, run length)

    for (index, (_, text)) in raw.iter().enumerate() {
        let run = backslash_run(text.trim());
        if let Some((_, opener_run)) = escape {
            if run == Some(opener_run) {
                escape_roles[index] = EscapeRole::Close;
                escape = None;
            } else {
                escape_roles[index] = EscapeRole::Body;
            }
            continue;
        }
        if let Some(length) = run {
            escape_roles[index] = EscapeRole::Open(length);
            escape = Some((index, length));
        }
    }
    if let Some((start, length)) = escape {
        diagnostics.push(Diagnostic::warning(
            "unterminated-escape-block",
            format!(
                "multi-line escape block is never closed; it needs a line of {length} backslashes"
            ),
            path,
            Span::new(raw[start].0, raw[start].0 + raw[start].1.len()),
        ));
    }

    // piton: Whitespace.whitespaceAndStructure
    // Pass two makes the line records. It also makes sure that the indentation
    // is consistent.
    let mut indent_char: Option<char> = None;
    let mut mixed_reported = false;
    for (index, (start, text)) in raw.iter().copied().enumerate() {
        let indent_text: String = text.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
        let indent = indent_text.chars().count();
        let content_start = start + indent_text.len();
        let body = &text[indent_text.len()..];
        let escape = escape_roles[index];
        let verbatim = escape != EscapeRole::None;

        if !verbatim && !body.trim().is_empty() {
            if let Some(first) = indent_text.chars().next() {
                match indent_char {
                    None => indent_char = Some(first),
                    Some(expected) => {
                        if indent_text.chars().any(|c| c != expected) && !mixed_reported {
                            mixed_reported = true;
                            diagnostics.push(Diagnostic::error(
                                "inconsistent-indentation",
                                "indentation mixes tabs and spaces; a file must use one or the other",
                                path,
                                Span::new(start, content_start),
                            ));
                        }
                    }
                }
            }
        }

        // Comments are lexical. Thus, this pass removes them before it
        // classifies the line. The green tree recovers them from the gaps
        // between significant tokens. Thus, the CST stays lossless. Verbatim
        // content keeps all text. This includes text that looks like a comment.
        let code_text = if verbatim {
            body
        } else {
            prose::split_comment(body).0
        };

        let code_trimmed = code_text.trim_end();
        lines.push(Line {
            indent,
            content_start,
            start,
            end: start + text.len(),
            code: code_trimmed.to_string(),
            code_span: Span::new(content_start, content_start + code_trimmed.len()),
            blank: code_trimmed.trim().is_empty() && !verbatim,
            escape,
        });
    }

    ScannedLines { lines, diagnostics }
}

// ---------------------------------------------------------------------------
// Events for the lossless tree
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum Event {
    Enter(SyntaxKind, usize),
    Leave(usize),
    Token(SyntaxKind, Span),
}

// ---------------------------------------------------------------------------
// Parser
// ---------------------------------------------------------------------------

/// The largest number of levels that blocks and lists on one line can nest.
/// Each level goes down the stack, here and in each later walk of the tree.
// piton: Whitespace.depth
const MAX_DEPTH: usize = 100;

struct Parser<'a> {
    source: &'a str,
    file: PathBuf,
    lines: Vec<Line>,
    pos: usize,
    /// The number of open blocks and lists on one line.
    depth: usize,
    events: Vec<Event>,
    diagnostics: Vec<Diagnostic>,
}

impl<'a> Parser<'a> {
    fn eof(&self) -> bool {
        self.pos >= self.lines.len()
    }

    fn peek(&self) -> Option<&Line> {
        self.lines.get(self.pos)
    }

    fn advance(&mut self) -> Option<Line> {
        let line = self.lines.get(self.pos).cloned();
        self.pos += 1;
        line
    }

    fn error(&mut self, code: &str, message: impl Into<String>, span: Span) {
        self.diagnostics
            .push(Diagnostic::error(code, message, &self.file, span));
    }

    fn enter(&mut self, kind: SyntaxKind, at: usize) {
        self.events.push(Event::Enter(kind, at));
    }

    fn leave(&mut self, at: usize) {
        self.events.push(Event::Leave(at));
    }

    fn token(&mut self, kind: SyntaxKind, span: Span) {
        if !span.is_empty() {
            self.events.push(Event::Token(kind, span));
        }
    }

    /// True when a deeper line that is not blank is still part of the current
    /// block.
    fn more_below(&self, parent_indent: usize) -> bool {
        self.lines[self.pos..]
            .iter()
            .find(|line| !line.blank)
            .is_some_and(|line| line.indent > parent_indent)
    }

    // -- file -----------------------------------------------------------

    fn parse_file(&mut self) -> SourceFile {
        let end = self.source.len();
        self.enter(SyntaxKind::SOURCE_FILE, 0);
        let mut items = Vec::new();
        while !self.eof() {
            let line = self.peek().expect("not at end").clone();
            if line.blank {
                self.pos += 1;
                continue;
            }
            if line.indent > 0 {
                self.error(
                    "unexpected-indentation",
                    "declaration is indented but has no parent",
                    line.span(),
                );
                self.pos += 1;
                continue;
            }
            match self.parse_item() {
                Some(item) => items.push(item),
                None => {}
            }
        }
        self.leave(end);
        SourceFile {
            span: Span::new(0, end),
            items,
        }
    }

    fn parse_item(&mut self) -> Option<Item> {
        let line = self.peek()?.clone();
        let code = line.code.trim_start().to_string();

        if code.starts_with("use ") || code == "use" {
            return self.parse_use(&line);
        }
        if code.starts_with("from ") {
            return self.parse_from(&line);
        }

        let (exported, rest_offset) = if code == "export" || code.starts_with("export ") {
            (true, leading_len(&line.code) + "export".len())
        } else {
            (false, leading_len(&line.code))
        };
        let rest = line.code[rest_offset..].trim_start();
        let rest_start = line.content_start + rest_offset
            + (line.code[rest_offset..].len() - rest.len());

        // piton: VariablesOverview.overview
        // At the top level, a line with the shape of a property is a variable
        // declaration.
        if let Some(header) = parse_property_header(rest, rest_start) {
            return Some(Item::Variable(self.parse_variable(&line, exported, header)));
        }
        if let Some(header) = parse_declaration_header(rest, rest_start) {
            return Some(Item::Anchor(self.parse_anchor(&line, exported, header)));
        }
        if exported && is_identifier(rest) {
            self.pos += 1;
            self.enter(SyntaxKind::REEXPORT_DECL, line.start);
            self.token(
                SyntaxKind::KW_EXPORT,
                Span::new(line.content_start, line.content_start + "export".len()),
            );
            self.token(SyntaxKind::IDENT, Span::new(rest_start, rest_start + rest.len()));
            self.leave(line.end);
            return Some(Item::ReExport(ReExportDecl {
                span: line.span(),
                name: rest.to_string(),
                name_span: Span::new(rest_start, rest_start + rest.len()),
            }));
        }

        if misspaced_constraint(rest) {
            self.error(
                "constraint-spacing",
                "a type constraint needs a space after `::` and after `:`, like `name:: number: 42`",
                line.span(),
            );
        } else {
            self.error(
                "invalid-declaration",
                "expected a declaration, an import, or a variable",
                line.span(),
            );
        }
        self.pos += 1;
        // The tree keeps the line as an error. It also keeps the body below the
        // line. An anchor with an incomplete header still has properties. An
        // editor can fold, select and complete them. Only the tree keeps them.
        // The program does not keep them. Thus, the error does not cause more errors.
        self.enter(SyntaxKind::ERROR, line.start);
        if self.more_below(line.indent) {
            let reported = self.diagnostics.len();
            let _ = self.parse_block(line.indent);
            self.diagnostics.truncate(reported);
        }
        let end = self.lines[..self.pos].last().map_or(line.end, |last| last.end);
        self.leave(end.max(line.end));
        None
    }

    // piton: Use.description
    fn parse_use(&mut self, line: &Line) -> Option<Item> {
        self.pos += 1;
        let code = line.code.trim_start();
        let path_text = code["use".len()..].trim();
        let path_start = line.content_start
            + leading_len(&line.code)
            + "use".len()
            + (code["use".len()..].len() - code["use".len()..].trim_start().len());
        self.enter(SyntaxKind::USE_DECL, line.start);
        self.token(
            SyntaxKind::KW_USE,
            Span::new(line.content_start, line.content_start + "use".len()),
        );
        let path_span = Span::new(path_start, path_start + path_text.len());
        self.token(SyntaxKind::PATH, path_span);
        self.leave(line.end);

        if path_text.is_empty() {
            self.error("missing-module-path", "`use` needs a module path", line.span());
            return None;
        }
        Some(Item::Use(UseDecl {
            span: line.span(),
            path: ModulePath {
                span: path_span,
                text: path_text.to_string(),
            },
        }))
    }

    /// Parses `from <path> import ...` / `from <path> export ...`. It joins
    /// all indented continuation lines.
    // piton: ImportExport.description
    fn parse_from(&mut self, line: &Line) -> Option<Item> {
        let start_line = line.clone();
        self.pos += 1;
        // piton: ImportLineBreaks.description
        // The parser reads the lines as one line, with a space between them.
        // Each piece records its start in the joined text and in the file.
        // Thus, the parser can change a position in one into the other.
        let first = start_line.code.trim_start().to_string();
        let mut joined = first.clone();
        let mut pieces = vec![(0usize, start_line.content_start + leading_len(&start_line.code))];
        let mut end = start_line.end;
        while let Some(next) = self.peek() {
            if next.blank || next.indent == 0 {
                break;
            }
            let next = self.advance().expect("peeked");
            joined.push(' ');
            let code = next.code.trim();
            pieces.push((joined.len(), next.code_span.start + leading_len(&next.code)));
            joined.push_str(code);
            end = next.end;
        }
        let at = |offset: usize| -> usize {
            let (joined_start, file_start) = pieces
                .iter()
                .rev()
                .find(|(joined_start, _)| *joined_start <= offset)
                .copied()
                .unwrap_or((0, start_line.content_start));
            file_start + (offset - joined_start)
        };
        let span_of = |from: usize, to: usize| Span::new(at(from), at(from) + (to - from));

        self.enter(SyntaxKind::FROM_DECL, start_line.start);
        self.token(SyntaxKind::KW_FROM, span_of(0, "from".len()));

        let span = Span::new(start_line.start, end);
        let invalid = |parser: &mut Parser<'_>| {
            parser.leave(end);
            parser.error(
                "invalid-import",
                "expected `import` or `export` after the module path",
                span,
            );
            None
        };

        let path_start = skip_spaces(&joined, "from".len());
        let path_end = word_end(&joined, path_start);
        let direction_start = skip_spaces(&joined, path_end);
        if path_end == path_start || direction_start == path_end {
            return invalid(self);
        }
        let path_text = joined[path_start..path_end].to_string();
        let path_span = span_of(path_start, path_end);
        self.token(SyntaxKind::PATH, path_span);

        let after_path = &joined[direction_start..];
        let kind = if after_path.starts_with("import") {
            FromKind::Import
        } else if after_path.starts_with("export") {
            FromKind::Export
        } else {
            return invalid(self);
        };
        let direction_end = direction_start + "import".len();
        self.token(
            match kind {
                FromKind::Import => SyntaxKind::KW_IMPORT,
                FromKind::Export => SyntaxKind::KW_EXPORT,
            },
            span_of(direction_start, direction_end),
        );

        let list_start = skip_spaces(&joined, direction_end);
        let list_text = joined[list_start..].trim_end().to_string();
        let mut star = false;
        let mut items = Vec::new();
        if list_text == "*" {
            star = true;
            self.token(SyntaxKind::STAR, span_of(list_start, list_start + 1));
            if kind == FromKind::Import {
                self.error(
                    "invalid-import",
                    "`import *` is not supported; use `from ./module export *` in an index file",
                    span,
                );
            }
        } else if list_text.is_empty() {
            self.error("invalid-import", "import list is empty", span);
        } else {
            self.enter(SyntaxKind::IMPORT_LIST, at(list_start));
            let mut entry_start = list_start;
            for (index, entry) in list_text.split(',').enumerate() {
                if index > 0 {
                    // The comma at the end of the previous entry.
                    self.token(SyntaxKind::COMMA, span_of(entry_start - 1, entry_start));
                }
                let this_start = entry_start;
                entry_start += entry.len() + 1;
                let mut words = Vec::new();
                let mut cursor = this_start;
                loop {
                    let word_start = skip_spaces(&joined, cursor);
                    let word_stop = word_end(&joined, word_start).min(this_start + entry.len());
                    if word_stop <= word_start {
                        break;
                    }
                    words.push((word_start, word_stop));
                    cursor = word_stop;
                }
                let Some(&(name_start, name_end)) = words.first() else {
                    continue;
                };
                if words.len() > 2 {
                    self.error(
                        "invalid-import",
                        format!("`{}` has more than a name and an alias", entry.trim()),
                        span,
                    );
                }
                let name_span = span_of(name_start, name_end);
                let alias = words
                    .get(1)
                    .map(|&(from, to)| Spanned::new(span_of(from, to), joined[from..to].to_string()));
                let item_end = alias.as_ref().map_or(name_span.end, |alias| alias.span.end);
                self.enter(SyntaxKind::IMPORT_ITEM, name_span.start);
                self.token(SyntaxKind::IDENT, name_span);
                if let Some(alias) = &alias {
                    self.token(SyntaxKind::IDENT, alias.span);
                }
                self.leave(item_end);
                items.push(ImportItem {
                    span: Span::new(name_span.start, item_end),
                    name: joined[name_start..name_end].to_string(),
                    name_span,
                    alias,
                });
            }
            self.leave(end);
        }
        self.leave(end);

        Some(Item::From(FromDecl {
            span,
            path: ModulePath {
                span: path_span,
                text: path_text,
            },
            kind,
            star,
            items,
        }))
    }

    fn parse_variable(
        &mut self,
        line: &Line,
        exported: bool,
        header: PropertyHeader,
    ) -> VariableDecl {
        self.enter(SyntaxKind::VARIABLE_DECL, line.start);
        if exported {
            self.token(
                SyntaxKind::KW_EXPORT,
                Span::new(line.content_start, line.content_start + "export".len()),
            );
        }
        let decl = self.finish_property(line, header, SyntaxKind::VARIABLE_DECL);
        self.leave(decl.span.end);
        VariableDecl {
            span: Span::new(line.start, decl.span.end),
            exported,
            name: decl.name,
            name_span: decl.name_span,
            constraints: decl.constraints,
            value: decl.value,
        }
    }

    // piton: Anchors.description
    fn parse_anchor(
        &mut self,
        line: &Line,
        exported: bool,
        header: DeclarationHeader,
    ) -> AnchorDecl {
        self.pos += 1;
        self.enter(SyntaxKind::ANCHOR_DECL, line.start);
        if exported {
            self.token(
                SyntaxKind::KW_EXPORT,
                Span::new(line.content_start, line.content_start + "export".len()),
            );
        }
        let header_start = header
            .abstract_span
            .map_or(header.keyword_span.start, |span| span.start);
        self.enter(SyntaxKind::ANCHOR_HEADER, header_start);
        if let Some(span) = header.abstract_span {
            self.token(SyntaxKind::KW_ABSTRACT, span);
        }
        self.token(
            if header.keyword == "anchor" {
                SyntaxKind::KW_ANCHOR
            } else {
                SyntaxKind::IDENT
            },
            header.keyword_span,
        );
        self.token(SyntaxKind::IDENT, header.name_span);

        // `as` and `extends` can come in any order. The tree must follow
        // the source.
        let mut cursor = header.name_span.end;
        let alias_start = header.alias.as_ref().map(|alias| alias.span.start);
        let extends_start = header.extends.first().map(|base| base.span.start);
        let mut parts: Vec<usize> = alias_start.into_iter().chain(extends_start).collect();
        parts.sort_unstable();
        for part in parts {
            self.gap(cursor, part);
            if Some(part) == alias_start {
                let alias = header.alias.as_ref().expect("alias");
                self.enter(SyntaxKind::KEYWORD_ALIAS, alias.span.start);
                self.token(SyntaxKind::IDENT, alias.span);
                self.leave(alias.span.end);
                cursor = alias.span.end;
            } else {
                let end = header.extends.last().expect("non-empty").span.end;
                self.enter(SyntaxKind::EXTENDS_CLAUSE, part);
                let mut previous = part;
                for base in &header.extends {
                    self.gap(previous, base.span.start);
                    self.token(SyntaxKind::IDENT, base.span);
                    previous = base.span.end;
                }
                self.leave(end);
                cursor = end;
            }
        }
        let colon = self.source[..line.code_span.end]
            .rfind(':')
            .unwrap_or(line.code_span.end);
        self.gap(cursor, colon);
        self.token(SyntaxKind::COLON, Span::new(colon, colon + 1));
        self.leave(line.end);

        let body = self.parse_block(line.indent);
        let end = body.span.end.max(line.end);
        self.leave(end);

        // piton: ReservedWords.pass
        if body.items.is_empty() {
            self.diagnostics.push(
                Diagnostic::error(
                    "empty-anchor",
                    format!("`{}` has nothing indented under it", header.name),
                    &self.file,
                    header.name_span,
                )
                .with_help("an anchor always needs something indented under it; write `pass` if it has no properties of its own"),
            );
        }

        // piton: UserDefinedKeywords.description
        if let Some(alias) = &header.alias {
            if piton_core::names::is_reserved(&alias.value) {
                self.diagnostics.push(Diagnostic::error(
                    "reserved-keyword",
                    format!("`{}` is a reserved word, so it can't be used as a keyword", alias.value),
                    &self.file,
                    alias.span,
                ));
            } else if !piton_core::names::is_valid_keyword(&alias.value) {
                self.diagnostics.push(Diagnostic::error(
                    "invalid-keyword",
                    format!(
                        "`{}` is not a valid keyword; keywords are lowercase and may be kebab-case",
                        alias.value
                    ),
                    &self.file,
                    alias.span,
                ));
            }
        }

        AnchorDecl {
            span: Span::new(line.start, end),
            exported,
            is_abstract: header.abstract_span.is_some(),
            keyword: header.keyword,
            keyword_span: header.keyword_span,
            name: header.name,
            name_span: header.name_span,
            alias: header.alias,
            extends: header.extends,
            body,
        }
    }

    // -- blocks ---------------------------------------------------------

    /// Reports text that nests too deep.
    fn too_deep(&mut self, span: Span) {
        self.diagnostics.push(
            Diagnostic::error("too-deep", format!("this nests more than {MAX_DEPTH} levels deep"), &self.file, span)
                .with_help("move the inner part to a variable or an anchor of its own"),
        );
    }

    /// Parses each line that has more indentation than `parent_indent`. At the
    /// limit of the depth, it reports the block and skips it. The tree keeps
    /// the text as an error.
    fn parse_block(&mut self, parent_indent: usize) -> Block {
        if self.depth < MAX_DEPTH {
            self.depth += 1;
            let block = self.parse_block_lines(parent_indent);
            self.depth -= 1;
            return block;
        }
        while self.peek().is_some_and(|line| line.blank) {
            self.pos += 1;
        }
        let Some(first) = self.peek().cloned() else {
            return Block { span: Span::new(self.source.len(), self.source.len()), items: Vec::new() };
        };
        self.too_deep(first.code_span);
        self.enter(SyntaxKind::ERROR, first.start);
        let mut end = first.end;
        while let Some(line) = self.peek() {
            let literal = matches!(line.escape, EscapeRole::Body | EscapeRole::Close);
            let inside = if line.blank { self.more_below(parent_indent) } else { line.indent > parent_indent };
            if !literal && !inside {
                break;
            }
            end = line.end;
            self.pos += 1;
        }
        self.leave(end);
        Block { span: Span::new(first.start, end), items: Vec::new() }
    }

    fn parse_block_lines(&mut self, parent_indent: usize) -> Block {
        let start = self.peek().map(|l| l.start).unwrap_or(self.source.len());
        let mut items: Vec<BlockItem> = Vec::new();
        let mut paragraph: Vec<ProseLine> = Vec::new();
        let mut paragraph_span: Option<Span> = None;
        let mut end = start;
        let mut entered = false;

        macro_rules! flush {
            () => {
                if !paragraph.is_empty() {
                    let span = paragraph_span.take().unwrap_or_default();
                    items.push(BlockItem::Prose(Paragraph {
                        span,
                        lines: std::mem::take(&mut paragraph),
                    }));
                }
            };
        }

        loop {
            let Some(line) = self.peek().cloned() else { break };
            if line.blank {
                if !self.more_below(parent_indent) {
                    break;
                }
                // piton: Strings.lineBreaks
                // In the language, a blank line is a hard break.
                flush!();
                self.pos += 1;
                continue;
            }
            if line.indent <= parent_indent {
                break;
            }
            if !entered {
                entered = true;
                self.enter(SyntaxKind::BLOCK, line.start);
            }

            if let EscapeRole::Open(run) = line.escape {
                flush!();
                let block = self.parse_escape_block(&line, run);
                end = block.span.end;
                items.push(BlockItem::Escape(block));
                continue;
            }

            let code = line.code.trim_start();
            // piton: ReservedWords.pass
            if code == "pass" {
                flush!();
                self.pos += 1;
                self.token(SyntaxKind::KW_PASS, line.code_span);
                items.push(BlockItem::Pass(line.span()));
                end = line.end;
                continue;
            }

            if let Some(rest_offset) = list_marker(code) {
                flush!();
                let item = self.parse_list_item(&line, rest_offset);
                end = item.span.end;
                items.push(BlockItem::ListItem(item));
                continue;
            }

            if let Some((op, rest_offset)) = merge_marker(code) {
                flush!();
                let item = self.parse_merge_item(&line, op, rest_offset);
                end = item.span.end;
                items.push(BlockItem::Merge(item));
                continue;
            }

            let code_start = line.content_start + leading_len(&line.code);
            if let Some(header) = parse_property_header(code, code_start) {
                flush!();
                if let Some(first) = items.iter().find_map(|item| match item {
                    BlockItem::Property(existing) if existing.name == header.name => Some(existing.name_span),
                    _ => None,
                }) {
                    self.diagnostics.push(
                        Diagnostic::error(
                            "duplicate-key",
                            format!("`{}` is already defined in this block", header.name),
                            &self.file,
                            header.name_span,
                        )
                        .with_label(piton_core::Label::new(
                            self.file.clone(),
                            first,
                            "first defined here".to_string(),
                        )),
                    );
                }
                self.enter(SyntaxKind::PROPERTY, line.start);
                let property = self.finish_property(&line, header, SyntaxKind::PROPERTY);
                self.leave(property.span.end);
                end = property.span.end;
                items.push(BlockItem::Property(property));
                continue;
            }

            if misspaced_constraint(code) {
                self.error(
                    "constraint-spacing",
                    "a type constraint needs a space after `::` and after `:`, like `name:: number: 42`",
                    line.code_span,
                );
            }

            // All other text is prose.
            self.pos += 1;
            let (prose_line, mut diagnostics) =
                prose::scan_line(&line.code[leading_len(&line.code)..], code_start, &self.file);
            self.diagnostics.append(&mut diagnostics);
            self.enter(SyntaxKind::PROSE_LINE, line.code_span.start);
            self.emit_prose_tokens(&prose_line);
            self.leave(line.code_span.end);
            paragraph_span = Some(match paragraph_span {
                Some(existing) => existing.cover(prose_line.span),
                None => prose_line.span,
            });
            paragraph.push(prose_line);
            end = line.end;
        }
        flush!();
        if entered {
            self.leave(end);
        }

        Block {
            span: Span::new(start.min(end), end),
            items,
        }
    }

    /// Parses a multi-line escape block. It consumes the delimiters of the
    /// block.
    // piton: Escaping.multiLine
    fn parse_escape_block(&mut self, open: &Line, run: usize) -> EscapeBlock {
        let start = open.start;
        let base_indent = open.indent;
        self.enter(SyntaxKind::ESCAPE_BLOCK, start);
        self.token(SyntaxKind::ESCAPE_MARK, open.code_span);
        self.pos += 1;

        let mut lines = Vec::new();
        let mut end = open.end;
        while let Some(line) = self.peek().cloned() {
            match line.escape {
                EscapeRole::Body => {
                    self.pos += 1;
                    let text = &self.source[line.start..line.end];
                    lines.push(strip_indent(text, base_indent));
                    // The indentation of the block is layout. The text after
                    // it is the literal text.
                    let indent: usize = text
                        .chars()
                        .take(base_indent)
                        .take_while(|c| *c == ' ' || *c == '\t')
                        .map(char::len_utf8)
                        .sum();
                    self.token(
                        SyntaxKind::ESCAPE_TEXT,
                        Span::new(line.start + indent, line.end),
                    );
                    end = line.end;
                }
                EscapeRole::Close => {
                    self.pos += 1;
                    self.token(SyntaxKind::ESCAPE_MARK, line.code_span);
                    end = line.end;
                    break;
                }
                _ => break,
            }
        }
        self.leave(end);
        EscapeBlock {
            span: Span::new(start, end),
            lines,
            run,
        }
    }

    // piton: Lists.description
    fn parse_list_item(&mut self, line: &Line, rest_offset: usize) -> ListItem {
        self.pos += 1;
        let leading = leading_len(&line.code);
        let marker_start = line.content_start + leading;
        self.enter(SyntaxKind::LIST_ITEM, line.start);
        self.token(
            SyntaxKind::DASH,
            Span::new(marker_start, marker_start + 1),
        );
        let inline_text = &line.code[leading + rest_offset..];
        let inline_start = marker_start + rest_offset;
        let value = self.parse_value(line, inline_text, inline_start);
        let end = value.span.end.max(line.end);
        self.leave(end);
        ListItem {
            span: Span::new(line.start, end),
            value,
        }
    }

    // piton: SuperOnLists.description
    fn parse_merge_item(&mut self, line: &Line, op: MergeOp, rest_offset: usize) -> MergeItem {
        self.pos += 1;
        let leading = leading_len(&line.code);
        let marker_start = line.content_start + leading;
        self.enter(SyntaxKind::MERGE_ITEM, line.start);
        self.token(
            match op {
                MergeOp::Merge => SyntaxKind::PLUS,
                MergeOp::Concat => SyntaxKind::PLUS_PLUS,
            },
            Span::new(marker_start, marker_start + rest_offset.min(2)),
        );
        let operand = &line.code[leading + rest_offset..];
        let text = operand.trim();
        // The spans of the operand count from its first character. `trim`
        // removes the space after the operator. Thus, the parser must count
        // that space.
        let text_start = marker_start + rest_offset + leading_len(operand);
        let (prose_line, mut diagnostics) = prose::scan_line(text, text_start, &self.file);
        self.diagnostics.append(&mut diagnostics);
        self.emit_prose_tokens(&prose_line);
        self.leave(line.end);
        MergeItem {
            span: line.span(),
            op,
            op_span: Span::new(marker_start, marker_start + rest_offset.min(2)),
            value: prose_line,
        }
    }

    /// Completes a property or variable after the parser recognizes its header.
    fn finish_property(
        &mut self,
        line: &Line,
        header: PropertyHeader,
        _kind: SyntaxKind,
    ) -> Property {
        self.pos += 1;
        self.token(SyntaxKind::IDENT, header.name_span);
        let mut cursor = header.name_span.end;
        for constraint in &header.constraints {
            let marker = self.source[cursor..constraint.span.start]
                .find("::")
                .map_or(constraint.span.start, |at| cursor + at);
            self.enter(SyntaxKind::TYPE_CONSTRAINT, marker);
            self.token(SyntaxKind::COLON_COLON, Span::new(marker, marker + 2));
            self.constraint_tokens(constraint.span);
            self.leave(constraint.span.end);
            cursor = constraint.span.end;
        }

        let value = if header.has_value_colon {
            self.token(
                SyntaxKind::COLON,
                Span::new(header.value_start - 1, header.value_start),
            );
            // `value_offset` is relative to the header text. The header text
            // can start in the middle of the line (after `export`). Thus, the
            // index starts at the start of the line.
            let offset = header.value_start - line.content_start;
            let inline = &line.code[offset..];
            self.parse_value(line, inline, header.value_start)
        } else {
            // A declaration with only constraints still takes an indented
            // block, if one follows. Thus, `supportedOperators:: Operator[]`
            // has its list.
            let block = if self.more_below(line.indent) {
                Some(self.parse_block(line.indent))
            } else {
                None
            };
            let end = block.as_ref().map_or(line.end, |b| b.span.end);
            let declared = block.is_some();
            ValueNode {
                span: Span::new(line.code_span.end, end),
                inline: None,
                inline_list: None,
                block,
                declared,
            }
        };

        let end = value.span.end.max(line.end);
        Property {
            span: Span::new(line.start, end),
            name: header.name,
            name_span: header.name_span,
            constraints: header.constraints,
            value,
        }
    }

    /// Parses a value. The value is the text after the key on the same line.
    /// It also includes the indented block below it, if there is one.
    fn parse_value(&mut self, line: &Line, inline_text: &str, inline_start: usize) -> ValueNode {
        self.enter(SyntaxKind::VALUE, inline_start);
        let trimmed_start = inline_start + (inline_text.len() - inline_text.trim_start().len());
        let trimmed = inline_text.trim();

        let mut inline = None;
        let mut inline_list = None;

        if trimmed.starts_with('[') && trimmed.ends_with(']') && trimmed.len() >= 2 {
            let items = self.parse_inline_list(trimmed, trimmed_start);
            inline_list = Some(items);
        } else if !trimmed.is_empty() {
            let (prose_line, mut diagnostics) =
                prose::scan_line(trimmed, trimmed_start, &self.file);
            self.diagnostics.append(&mut diagnostics);
            self.enter(SyntaxKind::PROSE_LINE, prose_line.span.start);
            // A value that is exactly `42`, `true` or `null` is that value. It
            // is not a sentence. The evaluator also reads it in this way.
            let plain = prose_line.escapes.is_empty()
                && matches!(prose_line.segments.as_slice(), [ProseSegment::Text(_)]);
            match crate::literal::whole_value_kind(trimmed) {
                Some(kind) if plain => self.token(kind, prose_line.span),
                _ => self.emit_prose_tokens(&prose_line),
            }
            self.leave(prose_line.span.end);
            inline = Some(prose_line);
        }

        let block = if self.more_below(line.indent) {
            Some(self.parse_block(line.indent))
        } else {
            None
        };

        let end = block
            .as_ref()
            .map_or(line.end, |b| b.span.end.max(line.end));
        self.leave(end);
        ValueNode {
            span: Span::new(inline_start, end),
            inline,
            inline_list,
            block,
            declared: true,
        }
    }

    /// Parses `[a, b, [c, d]]` at a value position. Items are values, not
    /// expressions. Thus, bare words stay prose.
    // piton: Lists.description
    fn parse_inline_list(&mut self, text: &str, start: usize) -> Vec<ValueNode> {
        self.enter(SyntaxKind::INLINE_LIST, start);
        self.token(SyntaxKind::L_BRACKET, Span::new(start, start + 1));
        let inner = &text[1..text.len() - 1];
        let inner_start = start + 1;
        let mut items = Vec::new();
        // An inner list at the limit of the depth stays empty.
        let deep = self.depth >= MAX_DEPTH;
        if deep {
            self.too_deep(Span::new(start, start + text.len()));
        }
        self.depth += 1;
        for (piece, offset) in split_top_level(if deep { "" } else { inner }) {
            let piece_trimmed = piece.trim();
            if piece_trimmed.is_empty() {
                continue;
            }
            let at = inner_start
                + offset
                + (piece.len() - piece.trim_start().len());
            // piton: Lists.nestedLists
            if piece_trimmed.starts_with('[') && piece_trimmed.ends_with(']') {
                let nested = self.parse_inline_list(piece_trimmed, at);
                items.push(ValueNode {
                    span: Span::new(at, at + piece_trimmed.len()),
                    inline: None,
                    inline_list: Some(nested),
                    block: None,
                    declared: true,
                });
            } else {
                let (prose_line, mut diagnostics) =
                    prose::scan_line(piece_trimmed, at, &self.file);
                self.diagnostics.append(&mut diagnostics);
                self.enter(SyntaxKind::PROSE_LINE, prose_line.span.start);
                self.emit_prose_tokens(&prose_line);
                self.leave(prose_line.span.end);
                items.push(ValueNode {
                    span: prose_line.span,
                    inline: Some(prose_line),
                    inline_list: None,
                    block: None,
                    declared: true,
                });
            }
        }
        self.depth -= 1;
        let end = start + text.len();
        self.token(SyntaxKind::R_BRACKET, Span::new(end - 1, end));
        self.leave(end);
        items
    }

    fn emit_prose_tokens(&mut self, line: &ProseLine) {
        // These items interrupt the text, in this order: escape delimiters and
        // interpolations. All the text between them is prose.
        enum Mark<'a> {
            Escape(Span),
            Interpolation(&'a Interpolation),
        }
        let mut marks: Vec<(usize, Mark<'_>)> = line
            .escapes
            .iter()
            .map(|span| (span.start, Mark::Escape(*span)))
            .collect();
        for segment in &line.segments {
            if let ProseSegment::Interpolation(interpolation) = segment {
                marks.push((interpolation.span.start, Mark::Interpolation(interpolation)));
            }
        }
        marks.sort_by_key(|(start, _)| *start);

        let mut cursor = line.span.start;
        for (start, mark) in marks {
            if start > cursor {
                self.token(SyntaxKind::PROSE, Span::new(cursor, start));
            }
            match mark {
                Mark::Escape(span) => {
                    self.token(SyntaxKind::BACKSLASH, span);
                    cursor = span.end;
                }
                Mark::Interpolation(interpolation) => {
                    self.emit_interpolation(interpolation);
                    cursor = interpolation.span.end;
                }
            }
        }
        if cursor < line.span.end {
            self.token(SyntaxKind::PROSE, Span::new(cursor, line.span.end));
        }
    }

    /// The sigil, each token of the expression, and the brace at the end.
    fn emit_interpolation(&mut self, interpolation: &Interpolation) {
        let span = interpolation.span;
        let open = interpolation.sigil.prefix().len();
        self.enter(SyntaxKind::INTERPOLATION, span.start);
        self.token(
            match interpolation.sigil {
                Sigil::Standard => SyntaxKind::L_CURLY,
                Sigil::Stringify => SyntaxKind::DOLLAR_CURLY,
                Sigil::Numeric => SyntaxKind::HASH_CURLY,
                Sigil::Reference => SyntaxKind::AT_CURLY,
            },
            Span::new(span.start, span.start + open),
        );
        let inner = &self.source[span.start + open..span.end - 1];
        let (tokens, _) = crate::expr::lex(inner, span.start + open);
        for (token, range) in tokens {
            self.token(expression_kind(&token), Span::new(range.start, range.end));
        }
        self.token(SyntaxKind::R_CURLY, Span::new(span.end - 1, span.end));
        self.leave(span.end);
    }

    /// The tokens between two known tokens on a header or import line. These
    /// are the keywords and punctuation that join the names. The trivia pass
    /// takes all other words, and makes them prose.
    fn gap(&mut self, from: usize, to: usize) {
        if to <= from {
            return;
        }
        let text = &self.source[from..to];
        let mut index = 0;
        while index < text.len() {
            let rest = &text[index..];
            let ch = rest.chars().next().expect("non-empty");
            let (kind, len) = if ch.is_whitespace() {
                (None, ch.len_utf8())
            } else if rest.starts_with("::") {
                (Some(SyntaxKind::COLON_COLON), 2)
            } else {
                match ch {
                    ',' => (Some(SyntaxKind::COMMA), 1),
                    ':' => (Some(SyntaxKind::COLON), 1),
                    '*' => (Some(SyntaxKind::STAR), 1),
                    '[' => (Some(SyntaxKind::L_BRACKET), 1),
                    ']' => (Some(SyntaxKind::R_BRACKET), 1),
                    _ => {
                        let len = rest
                            .find(|c: char| c.is_whitespace() || ",:*[]".contains(c))
                            .unwrap_or(rest.len());
                        let kind = match &rest[..len] {
                            "as" => Some(SyntaxKind::KW_AS),
                            "extends" => Some(SyntaxKind::KW_EXTENDS),
                            "import" => Some(SyntaxKind::KW_IMPORT),
                            "export" => Some(SyntaxKind::KW_EXPORT),
                            _ => None,
                        };
                        (kind, len)
                    }
                }
            };
            if let Some(kind) = kind {
                self.token(kind, Span::new(from + index, from + index + len));
            }
            index += len;
        }
    }

    /// `extends Name[]` after a `::`: the keyword, the type, the brackets.
    fn constraint_tokens(&mut self, span: Span) {
        let raw = &self.source[span.start..span.end];
        let mut at = 0;
        if let Some(rest) = raw.strip_prefix("extends") {
            if rest.starts_with(char::is_whitespace) {
                self.token(SyntaxKind::KW_EXTENDS, Span::new(span.start, span.start + 7));
                at = 7 + (rest.len() - rest.trim_start().len());
            }
        }
        let body = &raw[at..];
        let name_len = body
            .find(|c: char| c.is_whitespace() || c == '[')
            .unwrap_or(body.len());
        self.token(
            SyntaxKind::IDENT,
            Span::new(span.start + at, span.start + at + name_len),
        );
        let after = span.start + at + name_len;
        self.gap(after, span.end);
    }
}

/// The syntax kind of one token of an expression.
fn expression_kind(token: &crate::expr::ExprToken) -> SyntaxKind {
    use crate::expr::ExprTokenKind as T;
    match token.kind {
        T::Ident => match token.text.as_str() {
            "true" => SyntaxKind::KW_TRUE,
            "false" => SyntaxKind::KW_FALSE,
            "null" => SyntaxKind::KW_NULL,
            "this" => SyntaxKind::KW_THIS,
            "self" => SyntaxKind::KW_SELF,
            "super" => SyntaxKind::KW_SUPER,
            _ => SyntaxKind::IDENT,
        },
        T::Number => SyntaxKind::NUMBER,
        T::Quoted => SyntaxKind::QUOTED_STRING,
        T::Dot => SyntaxKind::DOT,
        T::Comma => SyntaxKind::COMMA,
        T::Plus => SyntaxKind::PLUS,
        T::PlusPlus => SyntaxKind::PLUS_PLUS,
        T::Minus => SyntaxKind::DASH,
        T::Star => SyntaxKind::STAR,
        T::Slash => SyntaxKind::SLASH,
        T::Percent => SyntaxKind::PERCENT,
        T::Bang => SyntaxKind::BANG,
        T::Question => SyntaxKind::QUESTION,
        T::Colon => SyntaxKind::COLON,
        T::EqEq => SyntaxKind::EQ_EQ,
        T::BangEq => SyntaxKind::BANG_EQ,
        T::Lt => SyntaxKind::LT,
        T::LtEq => SyntaxKind::LT_EQ,
        T::Gt => SyntaxKind::GT,
        T::GtEq => SyntaxKind::GT_EQ,
        T::AmpAmp => SyntaxKind::AMP_AMP,
        T::PipePipe => SyntaxKind::PIPE_PIPE,
        T::LParen => SyntaxKind::L_PAREN,
        T::RParen => SyntaxKind::R_PAREN,
        T::LBracket => SyntaxKind::L_BRACKET,
        T::RBracket => SyntaxKind::R_BRACKET,
        T::DollarBrace => SyntaxKind::DOLLAR_CURLY,
        T::HashBrace => SyntaxKind::HASH_CURLY,
        T::AtBrace => SyntaxKind::AT_CURLY,
        T::RBrace => SyntaxKind::R_CURLY,
        T::Unknown => SyntaxKind::ERROR,
    }
}

// ---------------------------------------------------------------------------
// Header recognition
// ---------------------------------------------------------------------------

pub(crate) struct PropertyHeader {
    pub(crate) name: String,
    pub(crate) name_span: Span,
    pub(crate) constraints: Vec<TypeConstraint>,
    pub(crate) has_value_colon: bool,
    /// The absolute offset of the value text.
    pub(crate) value_start: usize,
}

struct DeclarationHeader {
    abstract_span: Option<Span>,
    keyword: String,
    keyword_span: Span,
    name: String,
    name_span: Span,
    alias: Option<Spanned<String>>,
    extends: Vec<Spanned<String>>,
}

/// Recognizes `name`, `name:: type`, `name: value`, and combinations.
///
/// `text` must not have indentation. `start` is its absolute offset.
///
/// A key is a value that coerces to a string and has no spaces. Thus,
/// `thisIsAKey`, `123`, `foo-bar`, `false`, and `null` are all keys. A word
/// that is a keyword in other positions is a key here. The colon, not the word,
/// makes `anchor MyAnchor:` a declaration and `anchor: a description` a
/// property. Only a `-` or `+` at the start cannot start a key. These characters
/// open a list item and a merge.
// piton: Dictionaries.validKeys
pub(crate) fn parse_property_header(text: &str, start: usize) -> Option<PropertyHeader> {
    let name_len = text
        .char_indices()
        .take_while(|(i, c)| {
            c.is_alphanumeric() || *c == '_' || (*c == '-' && *i > 0)
        })
        .map(|(i, c)| i + c.len_utf8())
        .last()
        .unwrap_or(0);
    if name_len == 0 {
        return None;
    }
    let name = &text[..name_len];

    let mut cursor = name_len;
    let mut constraints = Vec::new();
    loop {
        let rest = &text[cursor..];
        if let Some(after) = rest.strip_prefix("::") {
            if !after.starts_with(' ') && !after.is_empty() {
                // piton: TypeAnnotationOperator.description
                // A space must follow `::` for it to be a constraint.
                return None;
            }
            let type_text_start = cursor + 2;
            let type_len = constraint_length(&text[type_text_start..]);
            let raw = text[type_text_start..type_text_start + type_len].trim();
            if raw.is_empty() {
                return None;
            }
            let offset = type_text_start
                + (text[type_text_start..type_text_start + type_len].len()
                    - text[type_text_start..type_text_start + type_len]
                        .trim_start()
                        .len());
            constraints.push(parse_constraint(raw, start + offset));
            cursor = type_text_start + type_len;
            continue;
        }
        break;
    }

    let rest = &text[cursor..];
    if let Some(after) = rest.strip_prefix(':') {
        if !after.is_empty() && !after.starts_with(' ') {
            // piton: AssignmentOperator.description
            // `key:value` is not a property. The space is part of the syntax.
            return None;
        }
        return Some(PropertyHeader {
            name: name.to_string(),
            name_span: Span::new(start, start + name_len),
            constraints,
            has_value_colon: true,
            value_start: start + cursor + 1,
        });
    }

    if constraints.is_empty() || !rest.trim().is_empty() {
        return None;
    }
    Some(PropertyHeader {
        name: name.to_string(),
        name_span: Span::new(start, start + name_len),
        constraints,
        has_value_colon: false,
        value_start: start + cursor,
    })
}

/// True for a line that starts like a typed property but has incorrect
/// spaces, such as `myVariable::number:42`. The whitespace after `::` and
/// after `:` is part of the syntax.
// piton: TypeConstraints.typeConstraints
pub(crate) fn misspaced_constraint(text: &str) -> bool {
    let name_len = text
        .char_indices()
        .take_while(|(i, c)| c.is_alphanumeric() || *c == '_' || (*c == '-' && *i > 0))
        .map(|(i, c)| i + c.len_utf8())
        .last()
        .unwrap_or(0);
    name_len > 0
        && text[name_len..].starts_with("::")
        && parse_property_header(text, 0).is_none()
}

/// The length of a type constraint that starts at `text`. The constraint ends
/// at the next `::`, or at a `:` before a space or the end of the line.
fn constraint_length(text: &str) -> usize {
    let bytes: Vec<(usize, char)> = text.char_indices().collect();
    let mut i = 0;
    while i < bytes.len() {
        let (offset, ch) = bytes[i];
        if ch == ':' {
            if bytes.get(i + 1).map(|(_, c)| *c) == Some(':') {
                return offset;
            }
            let next = bytes.get(i + 1).map(|(_, c)| *c);
            if next.is_none() || next == Some(' ') {
                return offset;
            }
        }
        i += 1;
    }
    text.len()
}

// piton: SpecialTypeConstraints.specialTypeConstraints
// piton: ListTypeConstraints.listTypeConstraints
fn parse_constraint(raw: &str, start: usize) -> TypeConstraint {
    let span = Span::new(start, start + raw.len());
    let (extends, body) = match raw.strip_prefix("extends ") {
        Some(rest) => (true, rest.trim()),
        None => (false, raw),
    };
    let (list, body) = match body.strip_suffix("[]") {
        Some(rest) => (true, rest.trim()),
        None => (false, body),
    };
    TypeConstraint {
        span,
        extends,
        name: TypeName::from_ident(body),
        list,
    }
}

/// Recognizes `[abstract] <keyword> <Name> [as <kw>] [extends A, B]:`.
// piton: UserDefinedKeywords.description
fn parse_declaration_header(text: &str, start: usize) -> Option<DeclarationHeader> {
    let body = text.strip_suffix(':')?;
    let mut cursor = 0usize;
    let mut abstract_span = None;

    let take_word = |cursor: &mut usize| -> Option<(String, Span)> {
        let rest = &body[*cursor..];
        let lead = rest.len() - rest.trim_start().len();
        let rest = rest.trim_start();
        if rest.is_empty() {
            return None;
        }
        let len = rest
            .char_indices()
            .take_while(|(_, c)| !c.is_whitespace() && *c != ',')
            .map(|(i, c)| i + c.len_utf8())
            .last()
            .unwrap_or(0);
        let at = *cursor + lead;
        *cursor = at + len;
        Some((rest[..len].to_string(), Span::new(start + at, start + at + len)))
    };

    let (first, first_span) = take_word(&mut cursor)?;
    let (keyword, keyword_span) = if first == "abstract" {
        abstract_span = Some(first_span);
        take_word(&mut cursor)?
    } else {
        (first, first_span)
    };
    if !piton_core::names::is_valid_keyword(&keyword) {
        return None;
    }
    let (name, name_span) = take_word(&mut cursor)?;
    if !name.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_') {
        return None;
    }

    let mut alias = None;
    let mut extends = Vec::new();
    while let Some((word, span)) = take_word(&mut cursor) {
        match word.as_str() {
            "as" => {
                let (value, value_span) = take_word(&mut cursor)?;
                alias = Some(Spanned::new(value_span, value));
            }
            "extends" => loop {
                let Some((base, base_span)) = take_word(&mut cursor) else {
                    break;
                };
                let trimmed = base.trim_end_matches(',');
                extends.push(Spanned::new(
                    Span::new(base_span.start, base_span.start + trimmed.len()),
                    trimmed.to_string(),
                ));
                // Commas separate bases. A comma can touch the base before it or
                // the base after it.
                let rest = body[cursor..].trim_start();
                if !rest.starts_with(',') {
                    if base.ends_with(',') {
                        continue;
                    }
                    break;
                }
                cursor = body[..cursor].len() + (body[cursor..].len() - rest.len()) + 1;
            },
            _ => {
                let _ = span;
                return None;
            }
        }
    }

    Some(DeclarationHeader {
        abstract_span,
        keyword,
        keyword_span,
        name,
        name_span,
        alias,
        extends,
    })
}

// ---------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------

/// The length of a backslash run when `text` contains only backslashes.
pub(crate) fn backslash_run(text: &str) -> Option<usize> {
    if text.is_empty() || !text.chars().all(|c| c == '\\') {
        return None;
    }
    Some(text.chars().count())
}

/// The first offset at or after `from` that is not a space.
fn skip_spaces(text: &str, from: usize) -> usize {
    from + (text[from..].len() - text[from..].trim_start().len())
}

/// Where the word that starts at `from` ends: at whitespace or a comma.
fn word_end(text: &str, from: usize) -> usize {
    text[from..]
        .find(|c: char| c.is_whitespace() || c == ',')
        .map_or(text.len(), |at| from + at)
}

fn leading_len(text: &str) -> usize {
    text.len() - text.trim_start().len()
}

fn is_identifier(text: &str) -> bool {
    !text.is_empty()
        && text.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && text
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
}

/// Returns the offset of the item text after a `- ` marker.
// piton: Numbers.representation
pub(crate) fn list_marker(code: &str) -> Option<usize> {
    if code == "-" {
        return Some(1);
    }
    if let Some(rest) = code.strip_prefix('-') {
        if rest.starts_with(' ') {
            return Some(1);
        }
    }
    None
}

/// Returns the merge operator and the offset of its operand.
pub(crate) fn merge_marker(code: &str) -> Option<(MergeOp, usize)> {
    if let Some(rest) = code.strip_prefix("++") {
        if rest.is_empty() || rest.starts_with(' ') {
            return Some((MergeOp::Concat, 2));
        }
        return None;
    }
    if let Some(rest) = code.strip_prefix('+') {
        if rest.is_empty() || rest.starts_with(' ') {
            return Some((MergeOp::Merge, 1));
        }
    }
    None
}

/// Splits on commas that are not in brackets, braces, or quotes.
fn split_top_level(text: &str) -> Vec<(&str, usize)> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut quoted = false;
    let mut start = 0usize;
    for (offset, ch) in text.char_indices() {
        match ch {
            '"' => quoted = !quoted,
            '[' | '{' | '(' if !quoted => depth += 1,
            ']' | '}' | ')' if !quoted => depth -= 1,
            ',' if !quoted && depth == 0 => {
                parts.push((&text[start..offset], start));
                start = offset + 1;
            }
            _ => {}
        }
    }
    parts.push((&text[start..], start));
    parts
}

/// Removes a maximum of `indent` whitespace characters from the start.
fn strip_indent(text: &str, indent: usize) -> String {
    let mut removed = 0;
    let mut chars = text.char_indices();
    let mut offset = 0;
    while removed < indent {
        match chars.next() {
            Some((i, c)) if c == ' ' || c == '\t' => {
                removed += 1;
                offset = i + c.len_utf8();
            }
            _ => break,
        }
    }
    text[offset..].trim_end_matches(['\n', '\r']).to_string()
}

// ---------------------------------------------------------------------------
// Green tree construction
// ---------------------------------------------------------------------------

/// Replays the events of the parser into a rowan green tree. It fills each gap
/// with trivia. Thus, the tree has the same bytes as the source.
fn build_green(source: &str, events: &[Event], diagnostics: &mut Vec<Diagnostic>) -> GreenNode {
    let mut builder = GreenNodeBuilder::new();
    let mut cursor = 0usize;
    let mut depth = 0usize;

    let emit_trivia = |builder: &mut GreenNodeBuilder<'static>, cursor: &mut usize, to: usize| {
        if to <= *cursor {
            return;
        }
        let text = &source[*cursor..to];
        for whole in split_trivia(text) {
            // Indentation is whitespace, for all text that follows it on the line.
            let content = whole.trim_start_matches([' ', '\t']);
            let indent = &whole[..whole.len() - content.len()];
            if !indent.is_empty() {
                builder.token(SyntaxKind::WHITESPACE.into(), indent);
            }
            if content.is_empty() {
                continue;
            }
            let body = content.trim_end_matches([' ', '\t']);
            let kind = match content.chars().next() {
                Some('\n') | Some('\r') => SyntaxKind::NEWLINE,
                _ if body.starts_with("//") => SyntaxKind::COMMENT,
                _ if body.trim().is_empty() => SyntaxKind::WHITESPACE,
                _ => SyntaxKind::PROSE,
            };
            builder.token(kind.into(), body);
            if body.len() < content.len() {
                builder.token(SyntaxKind::WHITESPACE.into(), &content[body.len()..]);
            }
        }
        *cursor = to;
    };

    for event in events {
        match event {
            Event::Enter(kind, at) => {
                if depth > 0 {
                    emit_trivia(&mut builder, &mut cursor, (*at).min(source.len()));
                }
                builder.start_node((*kind).into());
                depth += 1;
            }
            Event::Leave(at) => {
                emit_trivia(&mut builder, &mut cursor, (*at).min(source.len()));
                builder.finish_node();
                depth = depth.saturating_sub(1);
            }
            Event::Token(kind, span) => {
                let start = span.start.min(source.len());
                let end = span.end.min(source.len());
                if start < cursor {
                    // Overlapped spans corrupt the tree. Ignore this span and
                    // record it.
                    continue;
                }
                emit_trivia(&mut builder, &mut cursor, start);
                if end > start {
                    builder.token((*kind).into(), &source[start..end]);
                    cursor = end;
                }
            }
        }
    }

    if depth == 0 && cursor < source.len() {
        // The root node closed, but some source remained.
        diagnostics.push(Diagnostic::warning(
            "internal-tree",
            "syntax tree closed before the end of the file",
            Path::new(""),
            Span::new(cursor, source.len()),
        ));
    }
    builder.finish()
}

/// Splits trivia text into newline, whitespace, and comment runs.
fn split_trivia(text: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut start = 0usize;
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\n' {
            if i > start {
                pieces.push(&text[start..i]);
            }
            pieces.push(&text[i..i + 1]);
            i += 1;
            start = i;
            continue;
        }
        i += 1;
    }
    if start < text.len() {
        pieces.push(&text[start..]);
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_str(source: &str) -> Parse {
        parse(source, Path::new("test.pi"))
    }

    fn assert_clean(parse: &Parse) {
        let errors: Vec<_> = parse.diagnostics.iter().filter(|d| d.is_error()).collect();
        assert!(errors.is_empty(), "{errors:#?}");
    }

    #[test]
    fn green_tree_reproduces_the_source() {
        let source = "// leading\nexport anchor Foo:\n    description: Hello\n\n    items:\n        - a\n        - b\n";
        let parse = parse_str(source);
        assert_clean(&parse);
        assert_eq!(parse.syntax().text().to_string(), source);
    }

    // piton: Whitespace.depth
    #[test]
    fn deep_blocks_are_an_error_and_not_a_crash() {
        // The size of the stack of the threads that parse a project.
        let result = std::thread::Builder::new()
            .stack_size(2 * 1024 * 1024)
            .spawn(|| {
                let nested = |line: &str, levels: usize| -> String {
                    let lines: String = (1..=levels).map(|level| format!("{}{line}\n", " ".repeat(level))).collect();
                    format!("deep:\n{lines}after: yes\n")
                };
                for line in ["- item", "-", "key:"] {
                    let source = nested(line, 1_000);
                    let parse = parse_str(&source);
                    let deep: Vec<_> = parse.diagnostics.iter().filter(|d| d.code == "too-deep").collect();
                    assert_eq!(deep.len(), 1, "{line}");
                    assert_eq!(parse.syntax().text().to_string(), source, "the tree keeps the text");
                    assert_eq!(parse.file.items.len(), 2, "{line}: the parser goes on after the block");
                }
                let list = format!("deep: {}x{}\n", "[".repeat(5_000), "]".repeat(5_000));
                let parse = parse_str(&list);
                assert_eq!(parse.diagnostics.iter().filter(|d| d.code == "too-deep").count(), 1);
                assert_eq!(parse.syntax().text().to_string(), list);
                assert_clean(&parse_str(&nested("- item", MAX_DEPTH)));
                assert!(!parse_str(&nested("- item", MAX_DEPTH + 1)).diagnostics.is_empty());
            })
            .expect("thread")
            .join();
        assert!(result.is_ok());
    }

    #[test]
    fn anchor_header_variants() {
        let parse = parse_str("export abstract anchor Type as type:\n    description:: string\n");
        assert_clean(&parse);
        let anchor = parse.file.anchors().next().expect("anchor");
        assert!(anchor.exported);
        assert!(anchor.is_abstract);
        assert_eq!(anchor.keyword, "anchor");
        assert_eq!(anchor.name, "Type");
        assert_eq!(anchor.alias.as_ref().unwrap().value, "type");
    }

    #[test]
    fn user_keyword_declarations_parse() {
        let parse = parse_str("export arithmetic-operator AdditionOperator:\n    symbol: +\n");
        assert_clean(&parse);
        let anchor = parse.file.anchors().next().expect("anchor");
        assert_eq!(anchor.keyword, "arithmetic-operator");
        assert_eq!(anchor.name, "AdditionOperator");
    }

    #[test]
    fn multiple_bases_parse_in_order() {
        let parse = parse_str("anchor Child extends First, Second:\n    a: 1\n");
        assert_clean(&parse);
        let anchor = parse.file.anchors().next().expect("anchor");
        let names: Vec<_> = anchor.extends.iter().map(|b| b.value.as_str()).collect();
        assert_eq!(names, vec!["First", "Second"]);
    }

    #[test]
    fn keyword_with_extends_combines_both() {
        let parse = parse_str("my-anchor ChildAnchor extends OtherBase:\n    a: 1\n");
        assert_clean(&parse);
        let anchor = parse.file.anchors().next().expect("anchor");
        assert_eq!(anchor.keyword, "my-anchor");
        assert_eq!(anchor.extends.len(), 1);
    }

    #[test]
    fn any_space_free_key_is_a_property() {
        // A key is a value that coerces to a string without spaces. This
        // includes keywords and numbers.
        let parse = parse_str(
            "anchor A:\n    null: The absence of a value\n    anchor: core\n    string: A unicode string\n    123: numeric\n    foo-bar: hyphenated\n    false: boolean-looking\n",
        );
        assert_clean(&parse);
        let anchor = parse.file.anchors().next().expect("anchor");
        let names: Vec<_> = anchor.body.properties().map(|p| p.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["null", "anchor", "string", "123", "foo-bar", "false"]
        );
    }

    #[test]
    fn a_keyword_followed_by_a_space_is_still_a_declaration() {
        // The colon makes the two meanings different.
        let parse = parse_str("anchor MyAnchor:\n    v: 1\n");
        assert_clean(&parse);
        assert_eq!(parse.file.anchors().next().expect("anchor").name, "MyAnchor");

        let parse = parse_str("use ./lib/Type\n\nanchor A:\n    use: a property named use\n");
        assert_clean(&parse);
        assert!(matches!(parse.file.items[0], Item::Use(_)));
        let names: Vec<_> = parse
            .file
            .anchors()
            .next()
            .expect("anchor")
            .body
            .properties()
            .map(|p| p.name.as_str())
            .collect();
        assert_eq!(names, vec!["use"]);
    }

    #[test]
    fn constraints_parse_with_and_without_values() {
        let parse = parse_str(
            "anchor A:\n    a:: string: 42\n    b:: extends Operator[]:: null\n    c:: dictionary:: null: null\n",
        );
        assert_clean(&parse);
        let anchor = parse.file.anchors().next().expect("anchor");
        let props: Vec<_> = anchor.body.properties().collect();
        assert_eq!(props[0].constraints.len(), 1);
        assert_eq!(props[0].constraints[0].name, TypeName::String);

        assert_eq!(props[1].constraints.len(), 2);
        assert!(props[1].constraints[0].extends);
        assert!(props[1].constraints[0].list);
        assert!(props[1].value.is_empty());

        assert_eq!(props[2].constraints.len(), 2);
        assert!(!props[2].value.is_empty());
    }

    #[test]
    fn imports_join_continuation_lines() {
        let parse = parse_str("from ./file import\n    FirstThing,\n    SecondThing,\n    ThirdThing\n");
        assert_clean(&parse);
        match &parse.file.items[0] {
            Item::From(decl) => {
                assert_eq!(decl.path.text, "./file");
                assert_eq!(decl.kind, FromKind::Import);
                let names: Vec<_> = decl.items.iter().map(|i| i.name.as_str()).collect();
                assert_eq!(names, vec!["FirstThing", "SecondThing", "ThirdThing"]);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn import_aliases_bind_the_alias() {
        let parse = parse_str("from ./FirstFile import pi SliceOf, MyAnchor MyAliasedAnchor\n");
        assert_clean(&parse);
        match &parse.file.items[0] {
            Item::From(decl) => {
                assert_eq!(decl.items[0].local_name(), "SliceOf");
                assert_eq!(decl.items[1].local_name(), "MyAliasedAnchor");
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn star_reexport_parses() {
        let parse = parse_str("from ./MyAnchor export *\n");
        assert_clean(&parse);
        match &parse.file.items[0] {
            Item::From(decl) => {
                assert!(decl.star);
                assert_eq!(decl.kind, FromKind::Export);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn code_fences_are_ordinary_text() {
        // Code blocks are not escapes. The parser parses their content like
        // all other text.
        let source = "anchor A:\n    body:\n        text\n\n        ```piton\n        key: value\n        - a list item\n        ```\n";
        let parse = parse_str(source);
        assert_clean(&parse);
        assert_eq!(parse.syntax().text().to_string(), source);
        let anchor = parse.file.anchors().next().expect("anchor");
        let body = &anchor.body.properties().next().expect("property").value;
        let block = body.block.as_ref().expect("block");
        assert!(block.items.iter().any(|item| matches!(item, BlockItem::Property(p) if p.name == "key")));
        assert!(block.items.iter().any(|item| matches!(item, BlockItem::ListItem(_))));
    }

    #[test]
    fn an_escape_block_consumes_its_delimiters() {
        let source = "anchor A:\n    body:\n        \\\\\\\n        key: not a property\n        // not a comment\n        {not an expression}\n        \\\\\\\n";
        let parse = parse_str(source);
        assert_clean(&parse);
        assert_eq!(parse.syntax().text().to_string(), source, "still lossless");

        let anchor = parse.file.anchors().next().expect("anchor");
        let block = anchor
            .body
            .properties()
            .next()
            .expect("property")
            .value
            .block
            .as_ref()
            .expect("block");
        let escape = block
            .items
            .iter()
            .find_map(|item| match item {
                BlockItem::Escape(escape) => Some(escape),
                _ => None,
            })
            .expect("escape block");
        assert_eq!(escape.run, 3);
        assert_eq!(
            escape.lines,
            vec!["key: not a property", "// not a comment", "{not an expression}"]
        );
        assert_eq!(block.items.len(), 1, "the delimiters produce nothing");
    }

    #[test]
    fn an_escape_block_inside_a_fence_keeps_only_its_contents() {
        let source = "anchor A:\n    body:\n        ```piton\n        \\\\\\\n        anchor B:\n            v: ${super.x}\n        \\\\\\\n        ```\n";
        let parse = parse_str(source);
        assert_clean(&parse);
        assert_eq!(parse.syntax().text().to_string(), source);

        let anchor = parse.file.anchors().next().expect("anchor");
        let block = anchor
            .body
            .properties()
            .next()
            .expect("property")
            .value
            .block
            .as_ref()
            .expect("block");
        let escape = block
            .items
            .iter()
            .find_map(|item| match item {
                BlockItem::Escape(escape) => Some(escape),
                _ => None,
            })
            .expect("escape block");
        assert_eq!(escape.lines, vec!["anchor B:", "    v: ${super.x}"]);
    }

    #[test]
    fn only_a_matching_run_closes_an_escape_block() {
        // A longer or shorter run is content. Thus, a block can quote the
        // delimiters of another block.
        let source = "anchor A:\n    body:\n        \\\\\n        \\\\\\\n        inner\n        \\\\\n";
        let parse = parse_str(source);
        let anchor = parse.file.anchors().next().expect("anchor");
        let block = anchor
            .body
            .properties()
            .next()
            .expect("property")
            .value
            .block
            .as_ref()
            .expect("block");
        let escape = block
            .items
            .iter()
            .find_map(|item| match item {
                BlockItem::Escape(escape) => Some(escape),
                _ => None,
            })
            .expect("escape block");
        assert_eq!(escape.run, 2);
        assert_eq!(escape.lines, vec!["\\\\\\", "inner"]);
    }

    #[test]
    fn an_unterminated_escape_block_is_reported() {
        let parse = parse_str("anchor A:\n    body:\n        \\\\\\\n        never closed\n");
        assert!(parse
            .diagnostics
            .iter()
            .any(|d| d.code == "unterminated-escape-block"));
    }

    #[test]
    fn a_backslash_run_inside_a_line_keeps_its_inline_meaning() {
        // Only a line with *only* backslashes is a delimiter of a block.
        let parse = parse_str("anchor A:\n    body: so \\ x \\ ends here\n");
        assert_clean(&parse);
        let anchor = parse.file.anchors().next().expect("anchor");
        let property = anchor.body.properties().next().expect("property");
        assert!(property.value.inline.is_some(), "still an ordinary prose line");
    }

    #[test]
    fn nested_lists_and_inline_lists() {
        let parse = parse_str(
            "anchor A:\n    nested:\n        - Level 1\n            - Level 2\n    inline: [a, b, [c, d]]\n",
        );
        assert_clean(&parse);
        let anchor = parse.file.anchors().next().expect("anchor");
        let props: Vec<_> = anchor.body.properties().collect();
        let nested_block = props[0].value.block.as_ref().expect("block");
        assert_eq!(nested_block.items.len(), 1);
        let inline = props[1].value.inline_list.as_ref().expect("inline list");
        assert_eq!(inline.len(), 3);
        assert!(inline[2].inline_list.is_some());
    }

    #[test]
    fn pass_marks_an_empty_body() {
        let parse = parse_str("abstract anchor Command extends Construct as command:\n    pass\n");
        assert_clean(&parse);
        let anchor = parse.file.anchors().next().expect("anchor");
        assert!(matches!(anchor.body.items[0], BlockItem::Pass(_)));
    }

    #[test]
    fn merge_items_record_their_operator() {
        let parse = parse_str("anchor A:\n    items:\n        + {super.items}\n        ++ {other}\n");
        assert_clean(&parse);
        let anchor = parse.file.anchors().next().expect("anchor");
        let block = anchor
            .body
            .properties()
            .next()
            .expect("property")
            .value
            .block
            .as_ref()
            .expect("block");
        let ops: Vec<_> = block
            .items
            .iter()
            .filter_map(|item| match item {
                BlockItem::Merge(merge) => Some(merge.op),
                _ => None,
            })
            .collect();
        assert_eq!(ops, vec![MergeOp::Merge, MergeOp::Concat]);
    }

    /// The kind and text of each token that is not whitespace.
    fn tokens(source: &str) -> Vec<(SyntaxKind, String)> {
        parse_str(source)
            .syntax()
            .descendants_with_tokens()
            .filter_map(|element| element.into_token())
            .filter(|token| !matches!(token.kind(), SyntaxKind::WHITESPACE | SyntaxKind::NEWLINE))
            .map(|token| (token.kind(), token.text().to_string()))
            .collect()
    }

    fn kind_of(source: &str, text: &str) -> Vec<SyntaxKind> {
        tokens(source)
            .into_iter()
            .filter(|(_, written)| written == text)
            .map(|(kind, _)| kind)
            .collect()
    }

    #[test]
    fn import_names_are_found_after_the_keyword() {
        let parse = parse_str("from ./Base import Base, helper
from ./a/b import b B2
");
        let spans: Vec<(usize, usize)> = parse
            .file
            .items
            .iter()
            .filter_map(|item| match item {
                Item::From(from) => Some(from),
                _ => None,
            })
            .flat_map(|from| {
                from.items.iter().flat_map(|import| {
                    std::iter::once(import.name_span)
                        .chain(import.alias.iter().map(|alias| alias.span))
                })
            })
            .map(|span| (span.start, span.end))
            .collect();
        assert_eq!(spans, vec![(19, 23), (25, 31), (50, 51), (52, 54)]);
    }

    #[test]
    fn a_continued_import_places_each_name_on_its_line() {
        let source = "from ./x import\n    First,\n    Second\n";
        let parse = parse_str(source);
        assert_clean(&parse);
        let Item::From(from) = &parse.file.items[0] else {
            panic!("expected an import")
        };
        let names: Vec<&str> = from
            .items
            .iter()
            .map(|import| &source[import.name_span.start..import.name_span.end])
            .collect();
        assert_eq!(names, vec!["First", "Second"]);
        assert_eq!(kind_of(source, ","), vec![SyntaxKind::COMMA]);
    }

    #[test]
    fn header_words_are_keywords() {
        let source = "export abstract anchor Thing extends A, B as thing:\n    pass\n";
        assert_eq!(
            tokens(source)[..12].iter().map(|(kind, _)| *kind).collect::<Vec<_>>(),
            vec![
                SyntaxKind::KW_EXPORT,
                SyntaxKind::KW_ABSTRACT,
                SyntaxKind::KW_ANCHOR,
                SyntaxKind::IDENT,
                SyntaxKind::KW_EXTENDS,
                SyntaxKind::IDENT,
                SyntaxKind::COMMA,
                SyntaxKind::IDENT,
                SyntaxKind::KW_AS,
                SyntaxKind::IDENT,
                SyntaxKind::COLON,
                SyntaxKind::KW_PASS,
            ]
        );
        // The alias can come first. The tree still follows the source.
        let flipped = "anchor T as t extends B:\n    pass\n";
        assert_eq!(kind_of(flipped, "B"), vec![SyntaxKind::IDENT]);
        assert_eq!(kind_of(flipped, "extends"), vec![SyntaxKind::KW_EXTENDS]);
    }

    #[test]
    fn a_constraint_is_punctuation_and_a_type() {
        let source = "abstract anchor A:\n    items:: extends Base[]\n";
        let kinds: Vec<SyntaxKind> = tokens(source)[4..].iter().map(|(kind, _)| *kind).collect();
        assert_eq!(
            kinds,
            vec![
                SyntaxKind::IDENT,
                SyntaxKind::COLON_COLON,
                SyntaxKind::KW_EXTENDS,
                SyntaxKind::IDENT,
                SyntaxKind::L_BRACKET,
                SyntaxKind::R_BRACKET,
            ]
        );
        assert_eq!(kind_of("anchor A:\n    n:: number: 3\n", ":"), vec![
            SyntaxKind::COLON,
            SyntaxKind::COLON,
        ]);
    }

    #[test]
    fn whole_value_literals_are_tokens() {
        let cases = [
            ("n: 3", "3", Some(SyntaxKind::NUMBER)),
            ("n: -1_000.50", "-1_000.50", Some(SyntaxKind::NUMBER)),
            ("flag: true", "true", Some(SyntaxKind::KW_TRUE)),
            ("n: 3 apples", "3 apples", Some(SyntaxKind::PROSE)),
            ("n: .5", ".5", Some(SyntaxKind::PROSE)),
            ("n: 1e3", "1e3", Some(SyntaxKind::PROSE)),
        ];
        for (line, text, kind) in cases {
            let source = format!("anchor A:\n    {line}\n");
            assert_eq!(kind_of(&source, text).first().copied(), kind, "{line}");
        }
        assert_eq!(kind_of("anchor A:\n    l:\n        - null\n", "null"), vec![SyntaxKind::KW_NULL]);
        // An inline list holds prose. A composition line also holds prose.
        assert_eq!(kind_of("anchor A:\n    l: [1, 2]\n", "1"), vec![SyntaxKind::PROSE]);
        assert_eq!(kind_of("anchor A:\n    l:\n        + 3\n", "3"), vec![SyntaxKind::PROSE]);
    }

    #[test]
    fn an_inline_escape_is_backslashes_around_prose() {
        let all = tokens("anchor A:\n    v: a \\ {x} \\ b\n");
        let kinds: Vec<SyntaxKind> = all[5..].iter().map(|(kind, _)| *kind).collect();
        assert_eq!(
            kinds,
            vec![
                SyntaxKind::PROSE,
                SyntaxKind::BACKSLASH,
                SyntaxKind::PROSE,
                SyntaxKind::BACKSLASH,
                SyntaxKind::PROSE,
            ]
        );
        assert!(!all.iter().any(|(kind, _)| *kind == SyntaxKind::L_CURLY));
    }

    #[test]
    fn expressions_are_tokens() {
        let source = "anchor A:\n    v: ${this.count + 1}\n";
        let kinds: Vec<SyntaxKind> = tokens(source)[5..].iter().map(|(kind, _)| *kind).collect();
        assert_eq!(
            kinds,
            vec![
                SyntaxKind::DOLLAR_CURLY,
                SyntaxKind::KW_THIS,
                SyntaxKind::DOT,
                SyntaxKind::IDENT,
                SyntaxKind::PLUS,
                SyntaxKind::NUMBER,
                SyntaxKind::R_CURLY,
            ]
        );
    }

    #[test]
    fn escape_text_starts_past_the_block_indentation() {
        let source = "anchor A:\n    v:\n        \\\\\\\n          kept: {x}\n        \\\\\\\n";
        let text: Vec<String> = parse_str(source)
            .syntax()
            .descendants_with_tokens()
            .filter_map(|element| element.into_token())
            .filter(|token| token.kind() == SyntaxKind::ESCAPE_TEXT)
            .map(|token| token.text().to_string())
            .collect();
        assert_eq!(text, vec!["  kept: {x}"]);
    }

    #[test]
    fn an_indented_comment_is_a_comment() {
        assert_eq!(
            kind_of("anchor A:\n    // note\n    v: 1\n", "// note"),
            vec![SyntaxKind::COMMENT]
        );
    }

    #[test]
    fn a_broken_header_keeps_its_body_in_the_tree() {
        let parse = parse_str("anchor Foo extends\n    title: Hi\n");
        let error = parse
            .syntax()
            .descendants()
            .find(|node| node.kind() == SyntaxKind::ERROR)
            .expect("an error node");
        assert!(error.descendants().any(|node| node.kind() == SyntaxKind::PROPERTY));
        assert!(parse.file.items.is_empty());
        assert_eq!(parse.diagnostics.iter().filter(|d| d.is_error()).count(), 1);
    }

    #[test]
    fn a_merge_operand_keeps_its_own_offsets() {
        let source = "anchor A:\n    items:\n        + {super.items}\n        ++   {other}\n";
        let parse = parse_str(source);
        assert_clean(&parse);
        let anchor = parse.file.anchors().next().expect("anchor");
        let block = anchor.body.properties().next().expect("property").value.block.clone();
        let spans: Vec<&str> = block
            .expect("block")
            .items
            .iter()
            .filter_map(|item| match item {
                BlockItem::Merge(merge) => merge.value.segments.iter().find_map(|segment| {
                    match segment {
                        ProseSegment::Interpolation(interpolation) => {
                            Some(&source[interpolation.span.start..interpolation.span.end])
                        }
                        _ => None,
                    }
                }),
                _ => None,
            })
            .collect();
        assert_eq!(spans, vec!["{super.items}", "{other}"]);
    }

    #[test]
    fn blank_lines_split_paragraphs() {
        let parse = parse_str("anchor A:\n    text:\n        one\n        two\n\n        three\n");
        assert_clean(&parse);
        let anchor = parse.file.anchors().next().expect("anchor");
        let block = anchor
            .body
            .properties()
            .next()
            .expect("property")
            .value
            .block
            .as_ref()
            .expect("block");
        let paragraphs: Vec<_> = block
            .items
            .iter()
            .filter_map(|item| match item {
                BlockItem::Prose(p) => Some(p.lines.len()),
                _ => None,
            })
            .collect();
        assert_eq!(paragraphs, vec![2, 1]);
    }

    #[test]
    fn comments_do_not_reach_the_ast() {
        let parse = parse_str("anchor A:\n    // TODO: not content\n    text: value // not a comment\n");
        assert_clean(&parse);
        let anchor = parse.file.anchors().next().expect("anchor");
        let property = anchor.body.properties().next().expect("property");
        let inline = property.value.inline.as_ref().expect("inline");
        // A comment must be on its own line. After code, `//` is text.
        assert_eq!(
            inline.segments,
            vec![ProseSegment::Text("value // not a comment".to_string())]
        );
        assert_eq!(anchor.body.items.len(), 1);
    }
}
