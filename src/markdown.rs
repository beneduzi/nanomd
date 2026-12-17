//! GitHub-flavoured Markdown preview renderer.
//!
//! Converts Markdown source into styled terminal rows (`PreviewDoc`), including
//! tables, task lists, footnotes, block quotes, fenced code, Mermaid diagrams,
//! KaTeX math and local images.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use pulldown_cmark::{Alignment, BlockQuoteKind, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::image_render;
use crate::math;
use crate::mermaid;
use crate::preview::{ImageMode, Line, PreviewConfig, PreviewDoc, PreviewRow, Span};
use crate::style::{Color, Style};

// ---------------------------------------------------------------------------
// AST

#[derive(Debug, Clone)]
enum Inline {
    Text(String),
    Code(String),
    Emph(Vec<Inline>),
    Strong(Vec<Inline>),
    Strike(Vec<Inline>),
    Sup(Vec<Inline>),
    Sub(Vec<Inline>),
    Link { children: Vec<Inline>, dest: String },
    Image { alt: Vec<Inline>, src: String },
    SoftBreak,
    HardBreak,
    Math { tex: String, display: bool },
    FootnoteRef(String),
    Task(bool),
    Html(String),
}

#[derive(Debug, Clone)]
enum Block {
    Paragraph(Vec<Inline>),
    Heading(u8, Vec<Inline>),
    Code { lang: String, code: String },
    List { start: Option<u64>, items: Vec<Vec<Block>> },
    Quote { kind: Option<BlockQuoteKind>, blocks: Vec<Block> },
    Table { align: Vec<Alignment>, head: Vec<Vec<Inline>>, rows: Vec<Vec<Vec<Inline>>> },
    Rule,
    Html(String),
    FootnoteDef(String, Vec<Block>),
    FrontMatter(String),
}

fn parse_blocks<'a, I>(it: &mut std::iter::Peekable<I>) -> Vec<Block>
where
    I: Iterator<Item = Event<'a>>,
{
    let mut out = Vec::new();
    let mut pending_task: Option<bool> = None;
    while let Some(ev) = it.next() {
        match ev {
            Event::TaskListMarker(c) => {
                pending_task = Some(c);
            }
            Event::End(_) => break,
            Event::Start(Tag::Paragraph) => {
                let mut inlines = parse_inlines(it);
                if let Some(t) = pending_task.take() {
                    inlines.insert(0, Inline::Task(t));
                }
                out.push(Block::Paragraph(inlines));
            }
            Event::Start(Tag::Heading { level, .. }) => {
                let inlines = parse_inlines(it);
                let n = match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    HeadingLevel::H4 => 4,
                    HeadingLevel::H5 => 5,
                    HeadingLevel::H6 => 6,
                };
                out.push(Block::Heading(n, inlines));
            }
            Event::Start(Tag::BlockQuote(kind)) => {
                let blocks = parse_blocks(it);
                out.push(Block::Quote { kind, blocks });
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => info.split_whitespace().next().unwrap_or("").to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                let mut code = String::new();
                while let Some(ev) = it.next() {
                    match ev {
                        Event::Text(t) => code.push_str(&t),
                        Event::End(_) => break,
                        _ => {}
                    }
                }
                out.push(Block::Code { lang, code });
            }
            Event::Start(Tag::HtmlBlock) => {
                let mut raw = String::new();
                while let Some(ev) = it.next() {
                    match ev {
                        Event::Html(t) | Event::Text(t) => raw.push_str(&t),
                        Event::End(_) => break,
                        _ => {}
                    }
                }
                out.push(Block::Html(raw));
            }
            Event::Start(Tag::List(start)) => {
                let mut items = Vec::new();
                while let Some(peek) = it.peek() {
                    match peek {
                        Event::Start(Tag::Item) => {
                            it.next();
                            let blocks = parse_blocks(it);
                            items.push(blocks);
                        }
                        Event::End(_) => {
                            it.next();
                            break;
                        }
                        _ => {
                            it.next();
                        }
                    }
                }
                out.push(Block::List { start, items });
            }
            Event::Start(Tag::Table(align)) => {
                let mut head: Vec<Vec<Inline>> = Vec::new();
                let mut rows: Vec<Vec<Vec<Inline>>> = Vec::new();
                while let Some(ev) = it.next() {
                    match ev {
                        Event::End(pulldown_cmark::TagEnd::Table) => break,
                        Event::Start(Tag::TableHead) => {
                            head = parse_table_row(it);
                        }
                        Event::Start(Tag::TableRow) => {
                            let row = parse_table_row(it);
                            rows.push(row);
                        }
                        _ => {}
                    }
                }
                out.push(Block::Table { align, head, rows });
            }
            Event::Start(Tag::FootnoteDefinition(label)) => {
                let blocks = parse_blocks(it);
                out.push(Block::FootnoteDef(label.into_string(), blocks));
            }
            Event::Start(Tag::MetadataBlock(_)) => {
                let mut raw = String::new();
                while let Some(ev) = it.next() {
                    match ev {
                        Event::Text(t) => raw.push_str(&t),
                        Event::End(_) => break,
                        _ => {}
                    }
                }
                out.push(Block::FrontMatter(raw));
            }
            Event::Start(Tag::DefinitionListTitle) | Event::Start(Tag::DefinitionListDefinition) => {
                let blocks = parse_blocks(it);
                out.extend(blocks);
            }
            Event::Start(Tag::DefinitionList) => {
                let blocks = parse_blocks(it);
                out.extend(blocks);
            }
            Event::Start(_) => {
                // Unknown container at block level: transparently descend.
                let blocks = parse_blocks(it);
                out.extend(blocks);
            }
            Event::Rule => out.push(Block::Rule),
            Event::Html(raw) => out.push(Block::Html(raw.into_string())),
            other => {
                // Tight list items contain inline events without a Paragraph wrapper.
                if let Some(first) = inline_from_event(&other) {
                    let mut inlines = Vec::new();
                    if let Some(t) = pending_task.take() {
                        inlines.push(Inline::Task(t));
                    }
                    inlines.push(first);
                    inlines.extend(parse_inline_run(it));
                    out.push(Block::Paragraph(inlines));
                }
            }
        }
    }
    out
}

fn is_inline_tag(tag: &Tag) -> bool {
    matches!(
        tag,
        Tag::Emphasis | Tag::Strong | Tag::Strikethrough | Tag::Superscript | Tag::Subscript | Tag::Link { .. } | Tag::Image { .. }
    )
}

/// Parse inline events until the next block-level Start or any End, without
/// consuming that terminator. Used for the tight text runs inside list items.
fn parse_inline_run<'a, I>(it: &mut std::iter::Peekable<I>) -> Vec<Inline>
where
    I: Iterator<Item = Event<'a>>,
{
    let mut out = Vec::new();
    loop {
        let stop = match it.peek() {
            None => true,
            Some(Event::End(_)) => true,
            Some(Event::Start(tag)) if !is_inline_tag(tag) => true,
            _ => false,
        };
        if stop {
            break;
        }
        let ev = it.next().unwrap();
        match ev {
            Event::Start(tag) => match tag {
                Tag::Emphasis => out.push(Inline::Emph(parse_inlines(it))),
                Tag::Strong => out.push(Inline::Strong(parse_inlines(it))),
                Tag::Strikethrough => out.push(Inline::Strike(parse_inlines(it))),
                Tag::Superscript => out.push(Inline::Sup(parse_inlines(it))),
                Tag::Subscript => out.push(Inline::Sub(parse_inlines(it))),
                Tag::Link { dest_url, .. } => {
                    let children = parse_inlines(it);
                    out.push(Inline::Link { children, dest: dest_url.into_string() });
                }
                Tag::Image { dest_url, .. } => {
                    let alt = parse_inlines(it);
                    out.push(Inline::Image { alt, src: dest_url.into_string() });
                }
                _ => {}
            },
            other => {
                if let Some(inl) = inline_from_event(&other) {
                    out.push(inl);
                }
            }
        }
    }
    out
}

fn inline_from_event(ev: &Event) -> Option<Inline> {
    Some(match ev {
        Event::Text(t) => Inline::Text(t.clone().into_string()),
        Event::Code(t) => Inline::Code(t.clone().into_string()),
        Event::InlineMath(t) => Inline::Math { tex: t.clone().into_string(), display: false },
        Event::DisplayMath(t) => Inline::Math { tex: t.clone().into_string(), display: true },
        Event::SoftBreak => Inline::SoftBreak,
        Event::HardBreak => Inline::HardBreak,
        Event::FootnoteReference(l) => Inline::FootnoteRef(l.clone().into_string()),
        Event::TaskListMarker(c) => Inline::Task(*c),
        Event::InlineHtml(raw) => Inline::Html(raw.clone().into_string()),
        _ => return None,
    })
}

fn parse_table_row<'a, I>(it: &mut std::iter::Peekable<I>) -> Vec<Vec<Inline>>
where
    I: Iterator<Item = Event<'a>>,
{
    let mut cells = Vec::new();
    while let Some(ev) = it.next() {
        match ev {
            Event::Start(Tag::TableCell) => cells.push(parse_inlines(it)),
            Event::End(_) => break,
            _ => {}
        }
    }
    cells
}

fn parse_inlines<'a, I>(it: &mut std::iter::Peekable<I>) -> Vec<Inline>
where
    I: Iterator<Item = Event<'a>>,
{
    let mut out = Vec::new();
    while let Some(ev) = it.next() {
        match ev {
            Event::End(_) => break,
            Event::Text(t) => out.push(Inline::Text(t.into_string())),
            Event::Code(t) => out.push(Inline::Code(t.into_string())),
            Event::InlineMath(t) => out.push(Inline::Math { tex: t.into_string(), display: false }),
            Event::DisplayMath(t) => out.push(Inline::Math { tex: t.into_string(), display: true }),
            Event::SoftBreak => out.push(Inline::SoftBreak),
            Event::HardBreak => out.push(Inline::HardBreak),
            Event::FootnoteReference(l) => out.push(Inline::FootnoteRef(l.into_string())),
            Event::TaskListMarker(c) => out.push(Inline::Task(c)),
            Event::InlineHtml(raw) => out.push(Inline::Html(raw.into_string())),
            Event::Rule => {}
            Event::Start(tag) => match tag {
                Tag::Emphasis => out.push(Inline::Emph(parse_inlines(it))),
                Tag::Strong => out.push(Inline::Strong(parse_inlines(it))),
                Tag::Strikethrough => out.push(Inline::Strike(parse_inlines(it))),
                Tag::Superscript => out.push(Inline::Sup(parse_inlines(it))),
                Tag::Subscript => out.push(Inline::Sub(parse_inlines(it))),
                Tag::Link { dest_url, .. } => {
                    let children = parse_inlines(it);
                    out.push(Inline::Link { children, dest: dest_url.into_string() });
                }
                Tag::Image { dest_url, .. } => {
                    let alt = parse_inlines(it);
                    out.push(Inline::Image { alt, src: dest_url.into_string() });
                }
                _ => {
                    let children = parse_inlines(it);
                    out.extend(children);
                }
            },
            _ => {}
        }
    }
    out
}

fn inline_plain(inlines: &[Inline]) -> String {
    let mut s = String::new();
    for i in inlines {
        match i {
            Inline::Text(t) | Inline::Code(t) | Inline::Html(t) => s.push_str(t),
            Inline::Emph(c) | Inline::Strong(c) | Inline::Strike(c) | Inline::Sup(c) | Inline::Sub(c) => s.push_str(&inline_plain(c)),
            Inline::Link { children, .. } => s.push_str(&inline_plain(children)),
            Inline::Image { alt, .. } => s.push_str(&inline_plain(alt)),
            Inline::SoftBreak => s.push(' '),
            Inline::HardBreak => s.push('\n'),
            Inline::Math { tex, .. } => s.push_str(tex),
            Inline::FootnoteRef(l) => s.push_str(&format!("[{}]", l)),
            Inline::Task(c) => s.push_str(if *c { "☑ " } else { "☐ " }),
        }
    }
    s
}

fn standalone_image(inlines: &[Inline]) -> Option<(String, String)> {
    let useful: Vec<&Inline> = inlines
        .iter()
        .filter(|i| !matches!(i, Inline::SoftBreak) && !matches!(i, Inline::Text(t) if t.trim().is_empty()))
        .collect();
    if useful.len() != 1 {
        return None;
    }
    match useful[0] {
        Inline::Image { alt, src } => Some((src.clone(), inline_plain(alt))),
        Inline::Link { children, dest } => {
            if children.len() == 1 {
                if let Inline::Image { alt, src } = &children[0] {
                    let _ = dest;
                    return Some((src.clone(), inline_plain(alt)));
                }
            }
            None
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Wrapping helpers

fn style_merge_append(spans: &mut Vec<Span>, text: &str, style: Style) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = spans.last_mut() {
        if last.style == style {
            last.text.push_str(text);
            return;
        }
    }
    spans.push(Span::new(text, style));
}

fn width_of_spans(spans: &[Span]) -> usize {
    spans.iter().map(|s| UnicodeWidthStr::width(s.text.as_str())).sum()
}

fn text_of(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

enum Tok {
    Word(String, Style),
    Space(Style),
    Newline,
}

fn tokenize(spans: &[Span]) -> Vec<Tok> {
    let mut toks = Vec::new();
    for sp in spans {
        let mut word = String::new();
        let mut word_style = sp.style;
        let flush_word = |word: &mut String, toks: &mut Vec<Tok>, st: Style| {
            if !word.is_empty() {
                toks.push(Tok::Word(std::mem::take(word), st));
            }
        };
        for ch in sp.text.chars() {
            if ch == '\n' {
                flush_word(&mut word, &mut toks, word_style);
                toks.push(Tok::Newline);
            } else if ch.is_whitespace() && ch != '\u{a0}' {
                flush_word(&mut word, &mut toks, word_style);
                if !matches!(toks.last(), Some(Tok::Space(_)) | Some(Tok::Newline)) {
                    toks.push(Tok::Space(sp.style));
                }
            } else {
                if word.is_empty() {
                    word_style = sp.style;
                }
                word.push(ch);
            }
        }
        flush_word(&mut word, &mut toks, word_style);
    }
    toks
}

fn split_word_to_width(word: &str, style: Style, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut chunks = Vec::new();
    let mut cur = String::new();
    let mut w = 0usize;
    for g in word.graphemes(true) {
        let gw = UnicodeWidthStr::width(g);
        if w > 0 && w + gw > width {
            chunks.push(std::mem::take(&mut cur));
            w = 0;
        }
        cur.push_str(g);
        w += gw;
    }
    if !cur.is_empty() {
        chunks.push(cur);
    }
    let _ = style;
    chunks
}

/// Wrap styled spans into content lines of at most `width` columns.
/// A newline in the text forces a break; whitespace is collapsed.
pub fn wrap_spans(spans: Vec<Span>, width: usize) -> Vec<Vec<Span>> {
    let width = width.max(1);
    let toks = tokenize(&spans);
    let mut lines: Vec<Vec<Span>> = Vec::new();
    let mut cur: Vec<Span> = Vec::new();
    let mut cur_w = 0usize;
    let mut pending_space: Option<Style> = None;
    let flush = |cur: &mut Vec<Span>, cur_w: &mut usize, lines: &mut Vec<Vec<Span>>| {
        lines.push(std::mem::take(cur));
        *cur_w = 0;
    };
    for tok in toks {
        match tok {
            Tok::Newline => {
                pending_space = None;
                flush(&mut cur, &mut cur_w, &mut lines);
            }
            Tok::Space(st) => {
                if cur_w > 0 {
                    pending_space = Some(st);
                }
            }
            Tok::Word(word, st) => {
                let ww = UnicodeWidthStr::width(word.as_str());
                let needed = ww + if cur_w > 0 { 1 } else { 0 };
                if cur_w > 0 && cur_w + needed > width {
                    flush(&mut cur, &mut cur_w, &mut lines);
                    pending_space = None;
                }
                if cur_w == 0 {
                    if ww > width {
                        let chunks = split_word_to_width(&word, st, width);
                        let n = chunks.len();
                        for (i, chunk) in chunks.into_iter().enumerate() {
                            let cw = UnicodeWidthStr::width(chunk.as_str());
                            style_merge_append(&mut cur, &chunk, st);
                            cur_w += cw;
                            if i + 1 < n {
                                flush(&mut cur, &mut cur_w, &mut lines);
                            }
                        }
                        continue;
                    }
                } else if let Some(ss) = pending_space.take() {
                    style_merge_append(&mut cur, " ", ss);
                    cur_w += 1;
                }
                style_merge_append(&mut cur, &word, st);
                cur_w += ww;
            }
        }
    }
    if !cur.is_empty() || cur_w > 0 || lines.is_empty() {
        lines.push(cur);
    }
    lines
}

fn make_line(prefix: &[Span], content: Vec<Span>) -> Line {
    let mut spans = prefix.to_vec();
    spans.extend(content);
    Line::new(0, spans)
}

fn blank_line() -> Line {
    Line::empty()
}

// ---------------------------------------------------------------------------
// Renderer

#[derive(Clone)]
struct Ctx {
    prefix: Vec<Span>,
    first: Option<Vec<Span>>,
    list_depth: usize,
    quote_depth: usize,
}

impl Ctx {
    fn root() -> Self {
        Self { prefix: Vec::new(), first: None, list_depth: 0, quote_depth: 0 }
    }
    fn take_first(&mut self) -> Vec<Span> {
        self.first.take().unwrap_or_else(|| self.prefix.clone())
    }
}

struct Renderer<'a> {
    cfg: &'a PreviewConfig,
    rows: Vec<PreviewRow>,
    warnings: Vec<String>,
    footnote_numbers: HashMap<String, usize>,
    next_footnote: usize,
    footnotes: Vec<(String, Vec<Block>)>,
}

fn base() -> Style {
    Style::new()
}

fn dim() -> Style {
    Style::new().fg(Color::Ansi(8))
}

impl<'a> Renderer<'a> {
    fn new(cfg: &'a PreviewConfig) -> Self {
        Self {
            cfg,
            rows: Vec::new(),
            warnings: Vec::new(),
            footnote_numbers: HashMap::new(),
            next_footnote: 0,
            footnotes: Vec::new(),
        }
    }

    fn avail_width(&self, prefix: &[Span]) -> usize {
        self.cfg.width.saturating_sub(width_of_spans(prefix)).max(8)
    }

    fn push_row(&mut self, row: PreviewRow) {
        self.rows.push(row);
    }

    fn push_line(&mut self, line: Line) {
        self.rows.push(PreviewRow::Line(line));
    }

    fn ensure_blank(&mut self) {
        let need = match self.rows.last() {
            None => false,
            Some(PreviewRow::Line(l)) => !l.spans.is_empty() || l.indent > 0,
            Some(PreviewRow::Image(_)) => true,
        };
        if need {
            self.push_line(blank_line());
        }
    }

    fn push_blank(&mut self) {
        self.ensure_blank();
        // ensure_blank leaves exactly one blank line when content preceded it.
    }

    fn footnote_number(&mut self, label: &str) -> usize {
        if let Some(n) = self.footnote_numbers.get(label) {
            return *n;
        }
        self.next_footnote += 1;
        let n = self.next_footnote;
        self.footnote_numbers.insert(label.to_string(), n);
        n
    }

    // ----- inline flattening -----

    fn flatten(&mut self, inlines: &[Inline], style: Style) -> Vec<Span> {
        let mut out = Vec::new();
        self.flatten_into(inlines, style, &mut out);
        out
    }

    fn flatten_into(&mut self, inlines: &[Inline], style: Style, out: &mut Vec<Span>) {
        for inl in inlines {
            match inl {
                Inline::Text(t) => style_merge_append(out, t, style),
                Inline::Code(t) => {
                    let st = style.overlay(Style::new().fg(Color::Ansi(11)).bg(Color::Ansi(236)));
                    let safe = t.replace(' ', "\u{a0}");
                    style_merge_append(out, &safe, st);
                }
                Inline::Emph(c) => {
                    let mut st = style;
                    st.italic = true;
                    self.flatten_into(c, st, out);
                }
                Inline::Strong(c) => {
                    let mut st = style;
                    st.bold = true;
                    self.flatten_into(c, st, out);
                }
                Inline::Strike(c) => {
                    let mut st = style;
                    st.strikethrough = true;
                    st.dim = true;
                    self.flatten_into(c, st, out);
                }
                Inline::Sup(c) | Inline::Sub(c) => {
                    self.flatten_into(c, style, out);
                }
                Inline::Link { children, dest } => {
                    let link_style = style.overlay(Style::new().fg(Color::Ansi(12)).underline());
                    let before = out.len();
                    self.flatten_into(children, link_style, out);
                    let label: String = out[before..].iter().map(|s| s.text.as_str()).collect();
                    let dest_clean = dest.trim();
                    if !dest_clean.is_empty()
                        && dest_clean != label.trim()
                        && !(dest_clean.starts_with("mailto:") && &dest_clean[7..] == label.trim())
                        && !label.trim().is_empty()
                    {
                        style_merge_append(out, &format!(" ({})", dest_clean), style.overlay(dim()));
                    } else if label.trim().is_empty() && !dest_clean.is_empty() {
                        style_merge_append(out, dest_clean, link_style);
                    }
                }
                Inline::Image { alt, .. } => {
                    let a = inline_plain(alt);
                    let label = if a.trim().is_empty() { "[image]".to_string() } else { format!("[image: {}]", a.trim()) };
                    style_merge_append(out, &label, style.overlay(dim()).italic());
                }
                Inline::SoftBreak => style_merge_append(out, " ", style),
                Inline::HardBreak => style_merge_append(out, "\n", style),
                Inline::Math { tex, display } => {
                    let mstyle = style.overlay(Style::new().fg(Color::Ansi(13)));
                    match math::render_math(tex, *display, self.cfg.width) {
                        Ok(lines) => {
                            if lines.len() == 1 {
                                let l = &lines[0];
                                for sp in &l.spans {
                                    let st = mstyle.overlay(sp.style);
                                    style_merge_append(out, &sp.text, st);
                                }
                            } else {
                                let joined = lines
                                    .iter()
                                    .map(|l| text_of(&l.spans).trim().to_string())
                                    .filter(|s| !s.is_empty())
                                    .collect::<Vec<_>>()
                                    .join(" / ");
                                style_merge_append(out, &joined, mstyle);
                            }
                        }
                        Err(e) => {
                            style_merge_append(out, &format!("⚠ math error: {}", e), style.overlay(Style::new().fg(Color::Ansi(9)).bold()));
                        }
                    }
                }
                Inline::FootnoteRef(label) => {
                    let n = self.footnote_number(label);
                    style_merge_append(out, &format!("[{}]", n), style.overlay(Style::new().fg(Color::Ansi(12)).bold()));
                }
                Inline::Task(checked) => {
                    let st = if *checked {
                        style.overlay(Style::new().fg(Color::Ansi(10)).bold())
                    } else {
                        style.overlay(dim())
                    };
                    style_merge_append(out, if *checked { "☑ " } else { "☐ " }, st);
                }
                Inline::Html(_) => {}
            }
        }
    }

    // ----- blocks -----

    fn render_blocks(&mut self, blocks: &[Block], ctx: &mut Ctx) {
        for b in blocks {
            self.render_block(b, ctx.clone());
        }
    }

    fn render_block(&mut self, block: &Block, mut ctx: Ctx) {
        match block {
            Block::Paragraph(inlines) => {
                if let Some((src, alt)) = standalone_image(inlines) {
                    self.render_image(&src, &alt, &mut ctx);
                    return;
                }
                let spans = self.flatten(inlines, base());
                let first = ctx.take_first();
                let rest = ctx.prefix.clone();
                let width = self.cfg.width.saturating_sub(width_of_spans(&first).max(width_of_spans(&rest))).max(8);
                let wrapped = wrap_spans(spans, width);
                for (i, content) in wrapped.into_iter().enumerate() {
                    let pref = if i == 0 { &first } else { &rest };
                    self.push_line(make_line(pref, content));
                }
                // Paragraphs inside list items stay compact; top-level paragraphs
                // are separated by one blank line.
                if ctx.list_depth == 0 {
                    self.ensure_blank();
                }
            }
            Block::Heading(level, inlines) => {
                let (color, rule_ch): (u8, char) = match level {
                    1 => (14, '━'),
                    2 => (12, '─'),
                    3 => (11, '\0'),
                    4 => (10, '\0'),
                    5 => (13, '\0'),
                    _ => (8, '\0'),
                };
                let mut st = Style::new().bold().fg(Color::Ansi(color));
                if *level >= 6 {
                    st = st.dim();
                }
                let spans = self.flatten(inlines, st);
                let first = ctx.take_first();
                let rest = ctx.prefix.clone();
                let width = self.cfg.width.saturating_sub(width_of_spans(&first).max(width_of_spans(&rest))).max(8);
                let wrapped = wrap_spans(spans, width);
                for (i, content) in wrapped.into_iter().enumerate() {
                    let pref = if i == 0 { &first } else { &rest };
                    self.push_line(make_line(pref, content));
                }
                if rule_ch != '\0' {
                    let pref = ctx.prefix.clone();
                    let aw = self.avail_width(&pref);
                    let rule: String = std::iter::repeat(rule_ch).take(aw).collect();
                    let rst = if *level == 1 {
                        st
                    } else {
                        Style::new().fg(Color::Ansi(8))
                    };
                    self.push_line(make_line(&pref, vec![Span::new(rule, rst)]));
                }
                self.ensure_blank();
            }
            Block::Code { lang, code } => {
                let l = lang.to_ascii_lowercase();
                if l == "mermaid" {
                    self.ensure_blank();
                    let rows = mermaid::render_mermaid(code, self.cfg);
                    let pref = ctx.take_first();
                    for row in rows {
                        match row {
                            PreviewRow::Image(b) => self.rows.push(PreviewRow::Image(b)),
                            PreviewRow::Line(line) => {
                                let mut spans = pref.clone();
                                spans.extend(line.spans);
                                self.rows.push(PreviewRow::Line(Line::new(line.indent, spans)));
                            }
                        }
                    }
                    self.ensure_blank();
                    return;
                }
                if matches!(l.as_str(), "math" | "katex" | "latex") {
                    self.ensure_blank();
                    self.render_display_math(code, &ctx.prefix);
                    self.ensure_blank();
                    return;
                }
                self.ensure_blank();
                let first = ctx.take_first();
                let rest = ctx.prefix.clone();
                let code_style = Style::new().fg(Color::Ansi(252));
                if !lang.is_empty() {
                    let pref = &first;
                    let label = format!("╭─ {}", lang);
                    self.push_line(make_line(pref, vec![Span::new(label, dim())]));
                } else {
                    let pref = &first;
                    self.push_line(make_line(pref, vec![Span::new("╭─", dim())]));
                }
                let aw = self.cfg.width.saturating_sub(width_of_spans(&rest)).max(8).saturating_sub(2);
                let mut code_lines: Vec<String> = Vec::new();
                for raw in code.lines() {
                    let line = raw.strip_suffix('\r').unwrap_or(raw);
                    if line.is_empty() {
                        code_lines.push(String::new());
                    } else {
                        // Hard-split long code lines by display width.
                        let mut cur = String::new();
                        let mut w = 0usize;
                        for g in line.graphemes(true) {
                            let gw = UnicodeWidthStr::width(g);
                            if w > 0 && w + gw > aw {
                                code_lines.push(std::mem::take(&mut cur));
                                w = 0;
                            }
                            cur.push_str(g);
                            w += gw;
                        }
                        code_lines.push(cur);
                    }
                }
                if code_lines.is_empty() {
                    code_lines.push(String::new());
                }
                for cl in code_lines {
                    self.push_line(make_line(&rest, vec![Span::new("│ ", dim()), Span::new(cl, code_style)]));
                }
                self.push_line(make_line(&rest, vec![Span::new("╰─", dim())]));
                self.ensure_blank();
            }
            Block::List { start, items } => {
                if !items.is_empty() {
                    self.ensure_blank();
                }
                for (i, item) in items.iter().enumerate() {
                    let marker = if let Some(st) = start {
                        format!("{}. ", st + i as u64)
                    } else {
                        match ctx.list_depth % 3 {
                            0 => "• ".to_string(),
                            1 => "◦ ".to_string(),
                            _ => "▪ ".to_string(),
                        }
                    };
                    let mw = UnicodeWidthStr::width(marker.as_str());
                    let bullet_style = Style::new().fg(Color::Ansi(11)).bold();
                    let mut marker_pref = ctx.prefix.clone();
                    marker_pref.push(Span::new(marker, bullet_style));
                    let mut item_ctx = Ctx {
                        prefix: {
                            let mut p = ctx.prefix.clone();
                            p.push(Span::new(" ".repeat(mw), base()));
                            p
                        },
                        first: Some(marker_pref),
                        list_depth: ctx.list_depth + 1,
                        quote_depth: ctx.quote_depth,
                    };
                    for b in item {
                        self.render_block(b, item_ctx.clone());
                    }
                    let _ = &mut item_ctx;
                }
                self.ensure_blank();
            }
            Block::Quote { kind, blocks } => {
                let mut qctx = ctx.clone();
                qctx.quote_depth += 1;
                let bar_style = match kind {
                    Some(BlockQuoteKind::Warning) | Some(BlockQuoteKind::Caution) => Style::new().fg(Color::Ansi(11)).bold(),
                    Some(BlockQuoteKind::Important) => Style::new().fg(Color::Ansi(13)).bold(),
                    _ => Style::new().fg(Color::Ansi(8)),
                };
                let mut bar = qctx.prefix.clone();
                bar.push(Span::new("│ ", bar_style));
                qctx.prefix = bar;
                if ctx.first.is_some() && qctx.first.is_none() {
                    qctx.first = ctx.first.clone();
                }
                self.ensure_blank();
                if let Some(kind) = kind {
                    let (label, color) = match kind {
                        BlockQuoteKind::Note => ("NOTE", 12u8),
                        BlockQuoteKind::Tip => ("TIP", 10),
                        BlockQuoteKind::Important => ("IMPORTANT", 13),
                        BlockQuoteKind::Warning => ("WARNING", 11),
                        BlockQuoteKind::Caution => ("CAUTION", 9),
                    };
                    let pref = qctx.prefix.clone();
                    self.push_line(make_line(&pref, vec![Span::new(format!("ℹ {}", label), Style::new().bold().fg(Color::Ansi(color)))]));
                }
                self.render_blocks(blocks, &mut qctx);
                self.ensure_blank();
            }
            Block::Table { align, head, rows } => {
                self.ensure_blank();
                self.render_table(align, head, rows, &mut ctx);
                self.ensure_blank();
            }
            Block::Rule => {
                self.ensure_blank();
                let pref = ctx.take_first();
                let aw = self.avail_width(&pref);
                self.push_line(make_line(&pref, vec![Span::new("─".repeat(aw), dim())]));
                self.ensure_blank();
            }
            Block::Html(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() || (trimmed.starts_with("<!--") && trimmed.ends_with("-->")) {
                    return;
                }
                let pref = ctx.take_first();
                let aw = self.avail_width(&pref);
                for l in raw.lines() {
                    let l = l.trim_end();
                    if l.trim().is_empty() {
                        continue;
                    }
                    for chunk in split_word_to_width(l.trim_start(), dim(), aw) {
                        self.push_line(make_line(&pref, vec![Span::new(chunk, dim())]));
                    }
                }
                self.ensure_blank();
            }
            Block::FrontMatter(_) => {
                // YAML/TOML metadata is not part of the rendered document body.
            }
            Block::FootnoteDef(label, blocks) => {
                self.footnotes.push((label.clone(), blocks.clone()));
            }
        }
    }

    fn render_display_math(&mut self, tex: &str, prefix: &[Span]) {
        let aw = self.avail_width(prefix);
        match math::render_math(tex, true, aw) {
            Ok(lines) => {
                for l in lines {
                    let w = l.width().min(aw);
                    let pad = aw.saturating_sub(w) / 2;
                    let mut spans: Vec<Span> = prefix.to_vec();
                    if pad > 0 {
                        spans.push(Span::new(" ".repeat(pad), base()));
                    }
                    spans.extend(l.spans.into_iter().map(|s| {
                        let mut st = s.style;
                        st.fg = Some(Color::Ansi(13));
                        Span::new(s.text, st)
                    }));
                    self.push_line(Line::new(0, spans));
                }
            }
            Err(e) => {
                self.push_line(make_line(
                    prefix,
                    vec![Span::new(format!("⚠ math error: {}", e), Style::new().fg(Color::Ansi(9)).bold())],
                ));
            }
        }
    }

    fn render_table(&mut self, align: &[Alignment], head: &[Vec<Inline>], rows: &[Vec<Vec<Inline>>], ctx: &mut Ctx) {
        let ncols = head.len().max(rows.iter().map(|r| r.len()).max().unwrap_or(0));
        if ncols == 0 {
            return;
        }
        let mut head_spans: Vec<Vec<Span>> = Vec::new();
        let head_style = Style::new().bold().fg(Color::Ansi(14));
        for j in 0..ncols {
            let inl = head.get(j).map(|v| v.as_slice()).unwrap_or(&[]);
            head_spans.push(self.flatten(inl, head_style));
        }
        let mut row_spans: Vec<Vec<Vec<Span>>> = Vec::new();
        for r in rows {
            let mut cells = Vec::new();
            for j in 0..ncols {
                let inl = r.get(j).map(|v| v.as_slice()).unwrap_or(&[]);
                cells.push(self.flatten(inl, base()));
            }
            row_spans.push(cells);
        }
        let plain_cell = |spans: &[Span]| -> String {
            text_of(spans).replace('\n', " ").split_whitespace().collect::<Vec<_>>().join(" ")
        };
        let mut widths: Vec<usize> = vec![1; ncols];
        for j in 0..ncols {
            widths[j] = widths[j].max(UnicodeWidthStr::width(plain_cell(&head_spans[j]).as_str()));
            for r in &row_spans {
                widths[j] = widths[j].max(UnicodeWidthStr::width(plain_cell(&r[j]).as_str()));
            }
        }
        let first_pref = ctx.take_first();
        let rest_pref = ctx.prefix.clone();
        let avail_total = self.cfg.width.saturating_sub(width_of_spans(&first_pref).max(width_of_spans(&rest_pref))).max(10);
        let overhead = ncols * 3 + 1;
        let mut budget = avail_total.saturating_sub(overhead);
        // Shrink wide columns until the table fits.
        loop {
            let total: usize = widths.iter().sum();
            if total <= budget {
                break;
            }
            let Some((idx, _)) = widths.iter().enumerate().filter(|(_, w)| **w > 2).max_by_key(|(_, w)| **w) else {
                break;
            };
            widths[idx] -= 1;
        }
        let max_content: usize = budget.max(ncols);
        budget = max_content;
        let _ = budget;
        let border_style = dim();
        let b_top: String = {
            let mut s = String::from("┌");
            for j in 0..ncols {
                s.push_str(&"─".repeat(widths[j] + 2));
                s.push(if j + 1 == ncols { '┐' } else { '┬' });
            }
            s
        };
        let b_mid: String = {
            let mut s = String::from("├");
            for j in 0..ncols {
                s.push_str(&"─".repeat(widths[j] + 2));
                s.push(if j + 1 == ncols { '┤' } else { '┼' });
            }
            s
        };
        let b_bot: String = {
            let mut s = String::from("└");
            for j in 0..ncols {
                s.push_str(&"─".repeat(widths[j] + 2));
                s.push(if j + 1 == ncols { '┘' } else { '┴' });
            }
            s
        };
        let mut out_lines: Vec<Line> = Vec::new();
        out_lines.push(make_line(&first_pref, vec![Span::new(b_top, border_style)]));
        let mut push_row = |cells: &[Vec<Span>], out_lines: &mut Vec<Line>| {
            let mut spans: Vec<Span> = vec![Span::new("│", border_style)];
            for j in 0..ncols {
                let w = widths[j];
                let cell = cells.get(j);
                let raw = cell.map(|c| text_of(c)).unwrap_or_default();
                let raw = raw.replace('\n', " ");
                // Truncate to the column width and pad according to alignment.
                let mut fitted = String::new();
                let mut fw = 0usize;
                for g in raw.graphemes(true) {
                    let gw = UnicodeWidthStr::width(g);
                    if fw + gw > w {
                        break;
                    }
                    fitted.push_str(g);
                    fw += gw;
                }
                let al = align.get(j).copied().unwrap_or(Alignment::None);
                let pad = w - fw;
                let (lp, rp) = match al {
                    Alignment::Right => (pad, 0),
                    Alignment::Center => (pad / 2, pad - pad / 2),
                    _ => (0, pad),
                };
                spans.push(Span::new(" ", base()));
                if lp > 0 {
                    spans.push(Span::new(" ".repeat(lp), base()));
                }
                let st = cell.and_then(|c| c.first().map(|s| s.style)).unwrap_or_default();
                if !fitted.is_empty() {
                    spans.push(Span::new(fitted, st));
                }
                if rp > 0 {
                    spans.push(Span::new(" ".repeat(rp), base()));
                }
                spans.push(Span::new(" ", base()));
                spans.push(Span::new("│", border_style));
            }
            out_lines.push(make_line(&rest_pref, spans));
        };
        push_row(&head_spans, &mut out_lines);
        out_lines.push(make_line(&rest_pref, vec![Span::new(b_mid, border_style)]));
        for r in &row_spans {
            push_row(r, &mut out_lines);
        }
        out_lines.push(make_line(&rest_pref, vec![Span::new(b_bot, border_style)]));
        for l in out_lines {
            self.push_line(l);
        }
    }

    fn render_image(&mut self, src: &str, alt: &str, ctx: &mut Ctx) {
        let pref = ctx.take_first();
        let aw = self.avail_width(&pref);
        let alt_label = if alt.trim().is_empty() { "image".to_string() } else { alt.trim().to_string() };
        let placeholder = |r: &mut Self, msg: String, style: Style| {
            let wrapped = wrap_spans(vec![Span::new(msg, style)], aw);
            for (i, w) in wrapped.into_iter().enumerate() {
                let p = if i == 0 { &pref } else { &ctx.prefix };
                r.push_line(make_line(p, w));
            }
        };
        let src_trim = src.trim();
        if src_trim.is_empty() {
            placeholder(self, format!("[image: {}]", alt_label), dim().italic());
            self.ensure_blank();
            return;
        }
        if src_trim.starts_with("http://") || src_trim.starts_with("https://") || src_trim.starts_with("data:") {
            placeholder(self, format!("[image: {}]({})", alt_label, src_trim), dim().italic());
            self.ensure_blank();
            return;
        }
        if self.cfg.mode == ImageMode::Off {
            placeholder(self, format!("[image: {}]", alt_label), dim().italic());
            self.ensure_blank();
            return;
        }
        let path = resolve_image_path(src_trim, &self.cfg.base_dir);
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                self.warnings.push(format!("image {}: {}", path.display(), e));
                placeholder(self, format!("[image: {} — {} not readable]", alt_label, src_trim), Style::new().fg(Color::Ansi(11)).italic());
                self.ensure_blank();
                return;
            }
        };
        let mut img_cfg = self.cfg.clone();
        img_cfg.width = aw.max(8);
        match image_render::load_image_block(&bytes, &alt_label, &img_cfg) {
            Ok(block) => {
                let use_graphics = matches!(self.cfg.mode, ImageMode::Auto | ImageMode::Graphics) && self.cfg.graphics.is_some();
                if use_graphics {
                    self.rows.push(PreviewRow::Image(block));
                    // Caption line, centred and dim.
                    let cap = format!("▲ {}", alt_label);
                    let cw = UnicodeWidthStr::width(cap.as_str());
                    let pad = aw.saturating_sub(cw) / 2;
                    self.push_line(make_line(&ctx.prefix, vec![Span::new(format!("{}{}", " ".repeat(pad), cap), dim().italic())]));
                } else {
                    let lines = image_render::image_block_halfblock_lines(&block, aw);
                    for l in lines {
                        let mut spans = pref.clone();
                        spans.extend(l.spans);
                        self.push_line(Line::new(l.indent, spans));
                    }
                }
            }
            Err(e) => {
                self.warnings.push(format!("image {}: {}", src_trim, e));
                placeholder(self, format!("[image: {} — {}]", alt_label, e), Style::new().fg(Color::Ansi(9)).italic());
            }
        }
        self.ensure_blank();
    }

    fn render_footnotes(&mut self) {
        if self.footnotes.is_empty() {
            return;
        }
        self.ensure_blank();
        let defs = std::mem::take(&mut self.footnotes);
        for (label, blocks) in defs {
            let n = self.footnote_number(&label);
            let marker = format!("[{}] ", n);
            let mw = UnicodeWidthStr::width(marker.as_str());
            let mut ctx = Ctx {
                prefix: vec![Span::new(" ".repeat(mw), base())],
                first: Some(vec![Span::new(marker, Style::new().fg(Color::Ansi(12)).bold())]),
                list_depth: 0,
                quote_depth: 0,
            };
            self.render_blocks(&blocks, &mut ctx);
        }
    }
}

fn resolve_image_path(src: &str, base_dir: &Path) -> PathBuf {
    let mut s = src.to_string();
    if let Some(rest) = s.strip_prefix("file://") {
        s = rest.to_string();
    }
    if let Some(pos) = s.find(|c| c == '?' || c == '#') {
        s.truncate(pos);
    }
    let s = percent_decode(&s);
    let p = PathBuf::from(&s);
    if p.is_absolute() {
        p
    } else {
        base_dir.join(p)
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hexval(bytes[i + 1]), hexval(bytes[i + 2])) {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hexval(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn trim_trailing_blank_rows(rows: &mut Vec<PreviewRow>) {
    while let Some(PreviewRow::Line(l)) = rows.last() {
        if l.spans.is_empty() && l.indent == 0 {
            rows.pop();
        } else {
            break;
        }
    }
}

/// Render GitHub-flavoured Markdown into preview rows.
pub fn render_markdown(text: &str, cfg: &PreviewConfig) -> PreviewDoc {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_FOOTNOTES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);
    opts.insert(Options::ENABLE_SMART_PUNCTUATION);
    opts.insert(Options::ENABLE_HEADING_ATTRIBUTES);
    opts.insert(Options::ENABLE_MATH);
    opts.insert(Options::ENABLE_GFM);
    opts.insert(Options::ENABLE_YAML_STYLE_METADATA_BLOCKS);
    opts.insert(Options::ENABLE_DEFINITION_LIST);
    let parser = Parser::new_ext(text, opts);
    let mut it = parser.peekable();
    let blocks = parse_blocks(&mut it);
    let mut renderer = Renderer::new(cfg);
    let mut ctx = Ctx::root();
    renderer.render_blocks(&blocks, &mut ctx);
    renderer.render_footnotes();
    trim_trailing_blank_rows(&mut renderer.rows);
    PreviewDoc { rows: renderer.rows, warnings: renderer.warnings }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview::GraphicsProtocol;

    fn cfg(width: usize) -> PreviewConfig {
        PreviewConfig::new(width, 24)
    }

    fn render(text: &str, width: usize) -> PreviewDoc {
        render_markdown(text, &cfg(width))
    }

    fn all_text(doc: &PreviewDoc) -> String {
        doc.rows
            .iter()
            .map(|r| match r {
                PreviewRow::Line(l) => text_of(&l.spans),
                PreviewRow::Image(_) => "<IMAGE>".into(),
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn styled_text(doc: &PreviewDoc, needle: &str) -> Option<Style> {
        for r in &doc.rows {
            if let PreviewRow::Line(l) = r {
                for s in &l.spans {
                    if s.text.contains(needle) {
                        return Some(s.style);
                    }
                }
            }
        }
        None
    }

    #[test]
    fn headings_and_rules() {
        let d = render("# Title\n\n## Sub\n\ntext\n\n---\n", 60);
        let t = all_text(&d);
        assert!(t.contains("Title") && t.contains("Sub") && t.contains("text"));
        assert!(t.contains('━') && t.contains('─'));
        assert!(styled_text(&d, "Title").unwrap().bold);
        assert!(styled_text(&d, "Title").unwrap().fg.is_some());
    }

    #[test]
    fn emphasis_strong_strike_code() {
        let d = render("plain *em* **strong** ~~gone~~ `code x`", 80);
        let em = styled_text(&d, "em").unwrap();
        let strong = styled_text(&d, "strong").unwrap();
        let gone = styled_text(&d, "gone").unwrap();
        let code = styled_text(&d, "code\u{a0}x").unwrap();
        assert!(em.italic);
        assert!(strong.bold);
        assert!(gone.strikethrough);
        assert!(code.bg.is_some());
        assert_eq!(code.fg, Some(Color::Ansi(11)));
    }

    #[test]
    fn links_show_urls_but_autolinks_do_not_duplicate() {
        let d = render("[Rust](https://rust-lang.org) and <https://example.com>", 100);
        let t = all_text(&d);
        assert!(t.contains("Rust (https://rust-lang.org)"), "{}", t);
        assert!(t.contains("https://example.com"), "{}", t);
        assert!(!t.contains("https://example.com (https://example.com)"), "{}", t);
    }

    #[test]
    fn unordered_ordered_and_nested_lists() {
        let d = render("- one\n- two\n  - nested\n\n1. first\n2. second\n", 60);
        let t = all_text(&d);
        assert!(t.contains("• one") && t.contains("• two"), "{}", t);
        assert!(t.contains("◦ nested"), "{}", t);
        assert!(t.contains("1. first") && t.contains("2. second"), "{}", t);
    }

    #[test]
    fn task_lists_render_boxes() {
        let d = render("- [x] done\n- [ ] todo\n", 60);
        let t = all_text(&d);
        assert!(t.contains('☑') && t.contains('☐'), "{}", t);
        assert!(t.contains("done") && t.contains("todo"));
    }

    #[test]
    fn blockquotes_and_alerts() {
        let d = render("> quoted text that is long enough to wrap across multiple lines in this narrow terminal window\n", 40);
        let t = all_text(&d);
        assert!(t.lines().filter(|l| l.contains("│ ")).count() >= 2, "{}", t);
        let d = render("> [!WARNING]\n> Be careful\n", 60);
        let t = all_text(&d);
        assert!(t.contains("WARNING") && t.contains("Be careful"), "{}", t);
    }

    #[test]
    fn fenced_code_blocks() {
        let d = render("```rust\nfn main() {\n    println!(\"hi\");\n}\n```\n", 60);
        let t = all_text(&d);
        assert!(t.contains("rust") && t.contains("fn main() {") && t.contains("println!"));
        assert!(styled_text(&d, "fn main").is_some());
    }

    #[test]
    fn table_has_box_borders_and_alignment() {
        let d = render("| Name | Qty |\n|:-----|----:|\n| apple | 3 |\n| kiwi | 12 |\n", 60);
        let t = all_text(&d);
        assert!(t.contains('┌') && t.contains('┬') && t.contains('└'), "{}", t);
        assert!(t.contains("Name") && t.contains("apple") && t.contains("12"), "{}", t);
        let row_kiwi = t.lines().find(|l| l.contains("kiwi")).unwrap();
        assert!(row_kiwi.ends_with("│"), "{}", row_kiwi);
        // Right-aligned number sits next to the right padding.
        assert!(row_kiwi.contains("12 │"), "{}", row_kiwi);
    }

    #[test]
    fn tables_shrink_to_width() {
        let d = render("| A very long heading | Another long heading | Third |\n|---|---|---|\n| aaaaaaaaaaaaaaaaaaaa | bbbbbbbbbbbbbbbbbbbb | ccccccccc |\n", 40);
        for r in &d.rows {
            if let PreviewRow::Line(l) = r {
                assert!(l.width() <= 40, "line too wide ({}): {}", l.width(), text_of(&l.spans));
            }
        }
    }

    #[test]
    fn inline_and_display_math() {
        let d = render("Inline $x^2$ math.\n\n$$\n\\frac{a}{b}\n$$\n", 60);
        let t = all_text(&d);
        assert!(t.contains('²'), "{}", t);
        assert!(t.contains('─') && t.contains('a') && t.contains('b'), "{}", t);
        assert!(styled_text(&d, "²").is_some());
        let d = render("$\\notarealcommand{x}$", 60);
        assert!(all_text(&d).contains("math error"), "{}", all_text(&d));
    }

    #[test]
    fn math_code_fence() {
        let d = render("```math\n\\sqrt{x}\n```\n", 60);
        let t = all_text(&d);
        assert!(t.contains('√') && t.contains('x'), "{}", t);
    }

    #[test]
    fn mermaid_fence_renders_diagram() {
        let d = render("```mermaid\nflowchart LR\n A[Start] --> B[End]\n```\n", 70);
        let t = all_text(&d);
        assert!(t.contains("Start") && t.contains("End"), "{}", t);
        assert!(t.contains('┌') || t.contains('│'), "{}", t);
    }

    #[test]
    fn mermaid_fence_graphics_mode() {
        let mut c = cfg(70);
        c.graphics = Some(GraphicsProtocol::Kitty);
        c.mode = ImageMode::Auto;
        let d = render_markdown("```mermaid\nflowchart LR\n A[Start] --> B[End]\n```\n", &c);
        assert!(d.rows.iter().any(|r| matches!(r, PreviewRow::Image(_))));
    }

    #[test]
    fn missing_image_placeholder_and_off_mode() {
        let d = render("![A missing picture](nope.png)\n", 60);
        let t = all_text(&d);
        assert!(t.contains("A missing picture") && t.contains("not readable"), "{}", t);
        let mut c = cfg(60);
        c.mode = ImageMode::Off;
        let d = render_markdown("![alt](whatever.png)\n", &c);
        assert!(all_text(&d).contains("[image: alt]"));
    }

    #[test]
    fn inline_image_placeholder() {
        let d = render("before ![pic](x.png) after", 60);
        let t = all_text(&d);
        assert!(t.contains("before") && t.contains("[image: pic]") && t.contains("after"), "{}", t);
    }

    #[test]
    fn real_image_blocks_and_graphics() {
        let dir = std::env::temp_dir().join(format!("nanomd_md_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let img = image::RgbaImage::from_pixel(16, 16, image::Rgba([255, 0, 0, 255]));
        let path = dir.join("red.png");
        img.save(&path).unwrap();
        let mut c = cfg(40);
        c.base_dir = dir.clone();
        c.mode = ImageMode::Blocks;
        let d = render_markdown("![red](red.png)\n", &c);
        let t = all_text(&d);
        assert!(t.contains('▀'), "{}", t);
        c.mode = ImageMode::Auto;
        c.graphics = Some(GraphicsProtocol::Kitty);
        let d = render_markdown("![red](red.png)\n", &c);
        assert!(d.rows.iter().any(|r| matches!(r, PreviewRow::Image(b) if b.alt == "red")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn footnotes_numbered_and_rendered() {
        let d = render("Text with a note[^a].\n\n[^a]: The footnote body.\n", 60);
        let t = all_text(&d);
        assert!(t.contains("note[1]"), "{}", t);
        assert!(t.contains("[1] The footnote body."), "{}", t);
    }

    #[test]
    fn wrapping_long_paragraph() {
        let d = render("word ".repeat(30).trim(), 30);
        let lines: Vec<&PreviewRow> = d.rows.iter().collect();
        assert!(lines.len() >= 4);
        for r in &d.rows {
            if let PreviewRow::Line(l) = r {
                assert!(l.width() <= 30, "{}", text_of(&l.spans));
            }
        }
    }

    #[test]
    fn unicode_width_wrapping() {
        let d = render("你好世界你好世界你好世界", 20);
        let t = all_text(&d);
        assert!(t.replace('\n', "").contains("你好世界"));
        assert!(d.rows.len() >= 2);
        for r in &d.rows {
            if let PreviewRow::Line(l) = r {
                assert!(l.width() <= 20, "width={} spans={:?}", l.width(), l.spans);
            }
        }
    }

    #[test]
    fn front_matter_is_dim() {
        let d = render("---\ntitle: Test\nauthor: Me\n---\n\n# Body\n", 60);
        let t = all_text(&d);
        assert!(!t.contains("title: Test"), "front matter should only be shown compactly or not at all: {}", t);
        assert!(t.contains("Body"));
    }

    #[test]
    fn malformed_html_and_emphasis_do_not_panic() {
        let d = render("<div><span>hi</span></div>\n\n**unclosed *emph\n\n<!-- comment -->\n", 50);
        assert!(!d.rows.is_empty());
    }

    #[test]
    fn wrap_helper_handles_hard_breaks() {
        let lines = wrap_spans(vec![Span::new("one two\nthree", base())], 80);
        assert_eq!(lines.len(), 2);
        let lines = wrap_spans(vec![Span::new("abc def ghi", base())], 7);
        assert_eq!(lines.len(), 2);
    }
}
