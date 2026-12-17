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
    Image { alt: Vec<Inline>, src: String, width: Option<u32>, height: Option<u32> },
    SoftBreak,
    HardBreak,
    Math { tex: String, display: bool },
    FootnoteRef(String),
    Task(bool),
    Html(String),
    Kbd(Vec<Inline>),
    Underline(Vec<Inline>),
    Mark(Vec<Inline>),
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
    FrontMatter,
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
                while let Some(ev) = it.next() {
                    if matches!(ev, Event::End(_)) { break; }
                }
                out.push(Block::FrontMatter);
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
                    out.push(Inline::Image { alt, src: dest_url.into_string(), width: None, height: None });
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
    rewrite_inline_html(out)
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
                    out.push(Inline::Image { alt, src: dest_url.into_string(), width: None, height: None });
                }
                _ => {
                    let children = parse_inlines(it);
                    out.extend(children);
                }
            },
            _ => {}
        }
    }
    rewrite_inline_html(out)
}


// ---------------------------------------------------------------------------
// Practical GitHub HTML subset
//
// GitHub READMEs routinely contain small HTML islands even though GitHub only
// allows a sanitised subset.  nanomd understands the practical part of that
// subset: <img>, <picture>/<source>, <br>, <p align>, <div>/<center>,
// <details>/<summary>, <kbd>, <sup>/<sub>, <a>, basic formatting tags,
// <pre>/<code>, <ul>/<ol>/<li> and simple <table> markup.

#[derive(Debug, Clone)]
enum HtmlToken {
    Start { name: String, attrs: Vec<(String, String)>, self_closing: bool },
    End { name: String },
    Text(String),
}

#[derive(Debug, Clone)]
struct HtmlElement {
    name: String,
    attrs: Vec<(String, String)>,
    children: Vec<HtmlNode>,
}

#[derive(Debug, Clone)]
enum HtmlNode {
    Element(HtmlElement),
    Text(String),
}

fn is_void_html(name: &str) -> bool {
    matches!(
        name,
        "area" | "base" | "br" | "col" | "embed" | "hr" | "img" | "input" | "link" | "meta"
            | "param" | "source" | "track" | "wbr"
    )
}

fn is_inline_html_element(name: &str) -> bool {
    matches!(
        name,
        "a" | "abbr" | "b" | "bdi" | "bdo" | "br" | "button" | "cite" | "code" | "data" | "del"
            | "dfn" | "em" | "font" | "i" | "img" | "input" | "ins" | "kbd" | "label" | "mark"
            | "picture" | "q" | "s" | "samp" | "small" | "span" | "strike" | "strong" | "sub"
            | "sup" | "time" | "tt" | "u" | "var" | "wbr"
    )
}

fn should_auto_close(top: &str, new: &str) -> bool {
    match top {
        "p" => matches!(
            new,
            "p" | "div" | "table" | "ul" | "ol" | "pre" | "details" | "summary" | "h1" | "h2" | "h3"
                | "h4" | "h5" | "h6" | "blockquote" | "hr" | "section" | "article" | "header"
                | "footer" | "figure" | "picture"
        ),
        "li" => new == "li",
        "tr" => new == "tr",
        "td" | "th" => matches!(new, "td" | "th" | "tr"),
        "summary" => matches!(new, "summary" | "details" | "p" | "div" | "ul" | "ol" | "table"),
        "option" => new == "option",
        _ => false,
    }
}

fn is_html_name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b':' || b == b'.'
}

fn decode_entity(ent: &str) -> Option<String> {
    if let Some(rest) = ent.strip_prefix('#') {
        let code = if let Some(hex) = rest.strip_prefix('x').or_else(|| rest.strip_prefix('X')) {
            u32::from_str_radix(hex, 16).ok()
        } else {
            rest.parse::<u32>().ok()
        };
        return code.and_then(char::from_u32).map(|c| c.to_string());
    }
    Some(
        match ent {
            "amp" => "&",
            "lt" => "<",
            "gt" => ">",
            "quot" => "\"",
            "apos" => "'",
            "nbsp" => "\u{a0}",
            "copy" => "©",
            "reg" => "®",
            "trade" => "™",
            "mdash" => "—",
            "ndash" => "–",
            "hellip" => "…",
            "lsquo" => "‘",
            "rsquo" => "’",
            "ldquo" => "“",
            "rdquo" => "”",
            "laquo" => "«",
            "raquo" => "»",
            "larr" => "←",
            "rarr" => "→",
            "uarr" => "↑",
            "darr" => "↓",
            "harr" => "↔",
            "times" => "×",
            "divide" => "÷",
            "middot" => "·",
            "bull" => "•",
            "deg" => "°",
            "plusmn" => "±",
            "check" => "✓",
            "ensp" => " ",
            "emsp" => " ",
            "thinsp" => " ",
            _ => return None,
        }
        .to_string(),
    )
}

fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut i = 0usize;
    while i < s.len() {
        if s.as_bytes()[i] == b'&' {
            if let Some(rel) = s[i + 1..].find(';') {
                if rel > 0 && rel <= 12 {
                    let ent = &s[i + 1..i + 1 + rel];
                    if let Some(decoded) = decode_entity(ent) {
                        out.push_str(&decoded);
                        i += rel + 2;
                        continue;
                    }
                }
            }
        }
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Tokenise a fragment of HTML into tags and text. Malformed markup degrades
/// gracefully into literal text instead of failing.
fn html_tokenize(raw: &str) -> Vec<HtmlToken> {
    let mut tokens: Vec<HtmlToken> = Vec::new();
    let mut text = String::new();
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    let flush_text = |text: &mut String, tokens: &mut Vec<HtmlToken>| {
        if !text.is_empty() {
            let decoded = decode_entities(&std::mem::take(text));
            if !decoded.is_empty() {
                tokens.push(HtmlToken::Text(decoded));
            }
        }
    };
    while i < raw.len() {
        if bytes[i] != b'<' {
            let ch = raw[i..].chars().next().unwrap();
            text.push(ch);
            i += ch.len_utf8();
            continue;
        }
        if raw[i..].starts_with("<!--") {
            flush_text(&mut text, &mut tokens);
            if let Some(end) = raw[i + 4..].find("-->") {
                i = i + 4 + end + 3;
            } else {
                i = raw.len();
            }
            continue;
        }
        if raw[i..].starts_with("<!") || raw[i..].starts_with("<?") {
            flush_text(&mut text, &mut tokens);
            if let Some(end) = raw[i..].find('>') {
                i += end + 1;
            } else {
                i = raw.len();
            }
            continue;
        }
        if raw[i..].starts_with("</") {
            flush_text(&mut text, &mut tokens);
            let mut j = i + 2;
            while j < raw.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            let name_start = j;
            while j < raw.len() && is_html_name_byte(bytes[j]) {
                j += 1;
            }
            let name = raw[name_start..j].to_ascii_lowercase();
            if let Some(end) = raw[j..].find('>') {
                i = j + end + 1;
                if !name.is_empty() {
                    tokens.push(HtmlToken::End { name });
                }
            } else {
                i = raw.len();
            }
            continue;
        }
        // Start tag?
        let is_tag_start = i + 1 < raw.len() && bytes[i + 1].is_ascii_alphabetic();
        if !is_tag_start {
            text.push('<');
            i += 1;
            continue;
        }
        flush_text(&mut text, &mut tokens);
        let mut j = i + 1;
        let name_start = j;
        while j < raw.len() && is_html_name_byte(bytes[j]) {
            j += 1;
        }
        let name = raw[name_start..j].to_ascii_lowercase();
        let mut attrs: Vec<(String, String)> = Vec::new();
        let mut self_closing = false;
        let mut closed = false;
        while j < raw.len() {
            while j < raw.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j >= raw.len() {
                break;
            }
            if bytes[j] == b'>' {
                j += 1;
                closed = true;
                break;
            }
            if bytes[j] == b'/' {
                if j + 1 < raw.len() && bytes[j + 1] == b'>' {
                    self_closing = true;
                    j += 2;
                    closed = true;
                    break;
                }
                j += 1;
                continue;
            }
            let an_start = j;
            while j < raw.len()
                && !bytes[j].is_ascii_whitespace()
                && bytes[j] != b'='
                && bytes[j] != b'>'
                && bytes[j] != b'/'
            {
                j += 1;
            }
            let an = raw[an_start..j].to_ascii_lowercase();
            while j < raw.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            let mut av = String::new();
            if j < raw.len() && bytes[j] == b'=' {
                j += 1;
                while j < raw.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < raw.len() && (bytes[j] == b'"' || bytes[j] == b'\'') {
                    let quote = bytes[j];
                    j += 1;
                    let v_start = j;
                    while j < raw.len() && bytes[j] != quote {
                        j += 1;
                    }
                    av = decode_entities(&raw[v_start..j]);
                    if j < raw.len() {
                        j += 1;
                    }
                } else {
                    let v_start = j;
                    while j < raw.len() && !bytes[j].is_ascii_whitespace() && bytes[j] != b'>' {
                        j += 1;
                    }
                    av = decode_entities(&raw[v_start..j]);
                }
            }
            if !an.is_empty() {
                attrs.push((an, av));
            }
            if j == an_start {
                // Defensive progress for malformed markup.
                j += 1;
            }
        }
        i = j;
        if !name.is_empty() && closed {
            if matches!(name.as_str(), "script" | "style") && !self_closing {
                // Raw text elements: skip everything up to their closing tag.
                let lower = raw[i..].to_ascii_lowercase();
                let needle = format!("</{}", name);
                if let Some(pos) = lower.find(&needle) {
                    if let Some(gt) = raw[i + pos..].find('>') {
                        i = i + pos + gt + 1;
                    } else {
                        i = raw.len();
                    }
                } else {
                    i = raw.len();
                }
                continue;
            }
            tokens.push(HtmlToken::Start { name, attrs, self_closing });
        }
    }
    flush_text(&mut text, &mut tokens);
    tokens
}

fn parse_html_dom(raw: &str) -> Vec<HtmlNode> {
    fn push_node(root: &mut Vec<HtmlNode>, stack: &mut Vec<HtmlElement>, node: HtmlNode) {
        if let Some(top) = stack.last_mut() {
            top.children.push(node);
        } else {
            root.push(node);
        }
    }
    let mut root: Vec<HtmlNode> = Vec::new();
    let mut stack: Vec<HtmlElement> = Vec::new();
    for tok in html_tokenize(raw) {
        match tok {
            HtmlToken::Text(t) => push_node(&mut root, &mut stack, HtmlNode::Text(t)),
            HtmlToken::Start { name, attrs, self_closing } => {
                if is_void_html(&name) || self_closing {
                    push_node(&mut root, &mut stack, HtmlNode::Element(HtmlElement { name, attrs, children: Vec::new() }));
                } else {
                    loop {
                        let close = stack.last().map(|top| should_auto_close(&top.name, &name)).unwrap_or(false);
                        if close {
                            let top = stack.pop().unwrap();
                            push_node(&mut root, &mut stack, HtmlNode::Element(top));
                        } else {
                            break;
                        }
                    }
                    stack.push(HtmlElement { name, attrs, children: Vec::new() });
                }
            }
            HtmlToken::End { name } => {
                if let Some(pos) = stack.iter().rposition(|e| e.name == name) {
                    while stack.len() > pos {
                        let top = stack.pop().unwrap();
                        push_node(&mut root, &mut stack, HtmlNode::Element(top));
                    }
                }
            }
        }
    }
    while let Some(top) = stack.pop() {
        push_node(&mut root, &mut stack, HtmlNode::Element(top));
    }
    root
}

fn html_attr<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
}

fn html_has_attr(attrs: &[(String, String)], name: &str) -> bool {
    attrs.iter().any(|(n, v)| n == name && !v.eq_ignore_ascii_case("false"))
}

fn html_dimension(attrs: &[(String, String)], name: &str) -> Option<u32> {
    let raw = html_attr(attrs, name)?.trim();
    if raw.ends_with('%') || raw.is_empty() {
        return None;
    }
    let digits: String = raw.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse::<u32>().ok().map(|v| v.clamp(1, 20_000))
}

fn html_align(attrs: &[(String, String)]) -> Option<Alignment> {
    if let Some(a) = html_attr(attrs, "align") {
        return match a.trim().to_ascii_lowercase().as_str() {
            "center" => Some(Alignment::Center),
            "right" => Some(Alignment::Right),
            _ => None,
        };
    }
    if let Some(style) = html_attr(attrs, "style") {
        let lower = style.to_ascii_lowercase();
        if let Some(pos) = lower.find("text-align") {
            let rest = &lower[pos + "text-align".len()..];
            if let Some(colon) = rest.find(':') {
                let value = rest[colon + 1..].split(';').next().unwrap_or("").trim();
                return match value {
                    "center" => Some(Alignment::Center),
                    "right" => Some(Alignment::Right),
                    _ => None,
                };
            }
        }
    }
    None
}

fn srcset_first(value: &str) -> String {
    value
        .split(',')
        .next()
        .unwrap_or("")
        .trim()
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_string()
}

fn html_img_src(attrs: &[(String, String)]) -> String {
    if let Some(v) = html_attr(attrs, "src") {
        if !v.trim().is_empty() {
            return v.trim().to_string();
        }
    }
    if let Some(v) = html_attr(attrs, "data-src") {
        if !v.trim().is_empty() {
            return v.trim().to_string();
        }
    }
    if let Some(v) = html_attr(attrs, "srcset") {
        return srcset_first(v);
    }
    String::new()
}

fn html_has_block_descendant(nodes: &[HtmlNode]) -> bool {
    for n in nodes {
        if let HtmlNode::Element(e) = n {
            if !is_inline_html_element(&e.name) && !matches!(e.name.as_str(), "script" | "style" | "head" | "meta" | "link" | "title") {
                return true;
            }
            if html_has_block_descendant(&e.children) {
                return true;
            }
        }
    }
    false
}

fn inlines_contain_image(inlines: &[Inline]) -> bool {
    for i in inlines {
        match i {
            Inline::Image { .. } => return true,
            Inline::Emph(c) | Inline::Strong(c) | Inline::Strike(c) | Inline::Sup(c) | Inline::Sub(c)
            | Inline::Kbd(c) | Inline::Underline(c) | Inline::Mark(c) | Inline::Link { children: c, .. } => {
                if inlines_contain_image(c) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

fn html_plain_text(nodes: &[HtmlNode]) -> String {
    let mut out = String::new();
    for n in nodes {
        match n {
            HtmlNode::Text(t) => out.push_str(t),
            HtmlNode::Element(e) => match e.name.as_str() {
                "br" => out.push('\n'),
                "script" | "style" => {}
                _ => out.push_str(&html_plain_text(&e.children)),
            },
        }
    }
    out
}

fn html_find_first<'a>(nodes: &'a [HtmlNode], name: &str) -> Option<&'a HtmlElement> {
    for n in nodes {
        if let HtmlNode::Element(e) = n {
            if e.name == name {
                return Some(e);
            }
            if let Some(found) = html_find_first(&e.children, name) {
                return Some(found);
            }
        }
    }
    None
}

fn html_all_elements<'a>(nodes: &'a [HtmlNode], name: &str, out: &mut Vec<&'a HtmlElement>) {
    for n in nodes {
        if let HtmlNode::Element(e) = n {
            if e.name == name {
                out.push(e);
            }
            html_all_elements(&e.children, name, out);
        }
    }
}

fn html_first_srcset(nodes: &[HtmlNode]) -> Option<String> {
    let mut sources = Vec::new();
    html_all_elements(nodes, "source", &mut sources);
    for e in sources {
        if let Some(srcset) = html_attr(&e.attrs, "srcset") {
            let first = srcset_first(srcset);
            if !first.is_empty() {
                return Some(first);
            }
        }
        if let Some(src) = html_attr(&e.attrs, "src") {
            if !src.trim().is_empty() {
                return Some(src.trim().to_string());
            }
        }
    }
    None
}

/// Convert DOM nodes that occur in an inline context into the Markdown inline
/// AST, so the normal wrapping/styling pipeline handles the result.
fn html_inlines_from_nodes(nodes: &[HtmlNode]) -> Vec<Inline> {
    let mut out = Vec::new();
    for n in nodes {
        match n {
            HtmlNode::Text(t) => out.push(Inline::Text(t.clone())),
            HtmlNode::Element(e) => match e.name.as_str() {
                "br" => out.push(Inline::HardBreak),
                "img" => out.push(Inline::Image {
                    alt: vec![Inline::Text(html_attr(&e.attrs, "alt").unwrap_or("").to_string())],
                    src: html_img_src(&e.attrs),
                    width: html_dimension(&e.attrs, "width"),
                    height: html_dimension(&e.attrs, "height"),
                }),
                "picture" => {
                    if html_find_first(&e.children, "img").is_some() {
                        out.extend(html_inlines_from_nodes(&e.children));
                    } else if let Some(src) = html_first_srcset(&e.children) {
                        out.push(Inline::Image { alt: Vec::new(), src, width: None, height: None });
                    }
                }
                "source" | "script" | "style" | "meta" | "link" | "wbr" => {}
                "kbd" | "button" => out.push(Inline::Kbd(html_inlines_from_nodes(&e.children))),
                "strong" | "b" => out.push(Inline::Strong(html_inlines_from_nodes(&e.children))),
                "em" | "i" | "cite" | "dfn" | "var" => out.push(Inline::Emph(html_inlines_from_nodes(&e.children))),
                "code" | "tt" | "samp" => out.push(Inline::Code(html_plain_text(&e.children))),
                "del" | "s" | "strike" => out.push(Inline::Strike(html_inlines_from_nodes(&e.children))),
                "sup" => out.push(Inline::Sup(html_inlines_from_nodes(&e.children))),
                "sub" => out.push(Inline::Sub(html_inlines_from_nodes(&e.children))),
                "u" | "ins" => out.push(Inline::Underline(html_inlines_from_nodes(&e.children))),
                "mark" => out.push(Inline::Mark(html_inlines_from_nodes(&e.children))),
                "a" => out.push(Inline::Link {
                    children: html_inlines_from_nodes(&e.children),
                    dest: html_attr(&e.attrs, "href").unwrap_or("").trim().to_string(),
                }),
                "input" => {
                    if html_attr(&e.attrs, "type").map(|v| v.eq_ignore_ascii_case("checkbox")).unwrap_or(false) {
                        out.push(Inline::Task(html_has_attr(&e.attrs, "checked")));
                    }
                }
                _ => out.extend(html_inlines_from_nodes(&e.children)),
            },
        }
    }
    out
}

fn has_visible_inline(inlines: &[Inline]) -> bool {
    for i in inlines {
        match i {
            Inline::Text(t) => {
                if !t.trim().is_empty() {
                    return true;
                }
            }
            Inline::Code(t) => {
                if !t.is_empty() {
                    return true;
                }
            }
            Inline::Html(_) | Inline::SoftBreak | Inline::HardBreak => {}
            Inline::Emph(c) | Inline::Strong(c) | Inline::Strike(c) | Inline::Sup(c) | Inline::Sub(c)
            | Inline::Kbd(c) | Inline::Underline(c) | Inline::Mark(c) => {
                if has_visible_inline(c) {
                    return true;
                }
            }
            Inline::Link { children, .. } => {
                if has_visible_inline(children) {
                    return true;
                }
            }
            _ => return true,
        }
    }
    false
}

#[derive(Debug, Clone, Copy)]
enum HtmlWrap {
    Kbd,
    Underline,
    Mark,
    Strong,
    Emph,
    Strike,
    Sup,
    Sub,
    Code,
    Link,
}

fn html_wrap_kind(name: &str) -> Option<HtmlWrap> {
    Some(match name {
        "kbd" | "button" => HtmlWrap::Kbd,
        "u" | "ins" => HtmlWrap::Underline,
        "mark" => HtmlWrap::Mark,
        "strong" | "b" => HtmlWrap::Strong,
        "em" | "i" | "cite" | "dfn" | "var" => HtmlWrap::Emph,
        "del" | "s" | "strike" => HtmlWrap::Strike,
        "sup" => HtmlWrap::Sup,
        "sub" => HtmlWrap::Sub,
        "code" | "tt" | "samp" => HtmlWrap::Code,
        "a" => HtmlWrap::Link,
        _ => return None,
    })
}

fn find_html_close(inlines: &[Inline], tag: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (idx, item) in inlines.iter().enumerate() {
        if let Inline::Html(raw) = item {
            for tok in html_tokenize(raw) {
                match tok {
                    HtmlToken::Start { name, self_closing, .. } if name == tag && !self_closing => depth += 1,
                    HtmlToken::End { name } if name == tag => {
                        if depth == 0 {
                            return Some(idx);
                        }
                        depth -= 1;
                    }
                    _ => {}
                }
            }
        }
    }
    None
}

fn make_html_wrap(kind: HtmlWrap, children: Vec<Inline>, attrs: &[(String, String)]) -> Inline {
    match kind {
        HtmlWrap::Kbd => Inline::Kbd(children),
        HtmlWrap::Underline => Inline::Underline(children),
        HtmlWrap::Mark => Inline::Mark(children),
        HtmlWrap::Strong => Inline::Strong(children),
        HtmlWrap::Emph => Inline::Emph(children),
        HtmlWrap::Strike => Inline::Strike(children),
        HtmlWrap::Sup => Inline::Sup(children),
        HtmlWrap::Sub => Inline::Sub(children),
        HtmlWrap::Code => Inline::Code(inline_plain(&children)),
        HtmlWrap::Link => Inline::Link {
            children,
            dest: html_attr(attrs, "href").unwrap_or("").trim().to_string(),
        },
    }
}

/// Turn `<kbd>…</kbd>`, `<img>`, `<br>` and friends that pulldown-cmark emits
/// as individual inline HTML events into ordinary inline AST nodes.
fn rewrite_inline_html(inlines: Vec<Inline>) -> Vec<Inline> {
    let mut out: Vec<Inline> = Vec::new();
    let mut i = 0usize;
    while i < inlines.len() {
        match inlines[i].clone() {
            Inline::Html(raw) => {
                let tokens = html_tokenize(&raw);
                let mut consumed_to: Option<usize> = None;
                for tok in tokens {
                    match tok {
                        HtmlToken::Text(t) => out.push(Inline::Text(t)),
                        HtmlToken::End { .. } => {}
                        HtmlToken::Start { name, attrs, self_closing } => {
                            if name == "picture" && !self_closing {
                                if let Some(rel) = find_html_close(&inlines[i + 1..], "picture") {
                                    let inner_raw = inlines[i + 1..i + 1 + rel].to_vec();
                                    let inner = rewrite_inline_html(inner_raw.clone());
                                    if inlines_contain_image(&inner) {
                                        out.extend(inner);
                                    } else {
                                        let mut fallback = String::new();
                                        for item in &inner_raw {
                                            if let Inline::Html(raw) = item {
                                                for tok in html_tokenize(raw) {
                                                    if let HtmlToken::Start { name: tn, attrs: ta, .. } = tok {
                                                        if tn == "source" {
                                                            if let Some(srcset) = html_attr(&ta, "srcset") {
                                                                let first = srcset_first(srcset);
                                                                if !first.is_empty() { fallback = first; break; }
                                                            }
                                                            if let Some(src) = html_attr(&ta, "src") {
                                                                if !src.trim().is_empty() { fallback = src.trim().to_string(); break; }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                            if !fallback.is_empty() { break; }
                                        }
                                        if !fallback.is_empty() {
                                            out.push(Inline::Image { alt: Vec::new(), src: fallback, width: None, height: None });
                                        }
                                    }
                                    consumed_to = Some(i + 1 + rel);
                                    break;
                                }
                                continue;
                            }
                            if let Some(kind) = html_wrap_kind(&name) {
                                if self_closing {
                                    continue;
                                }
                                if let Some(rel) = find_html_close(&inlines[i + 1..], &name) {
                                    let inner_raw = inlines[i + 1..i + 1 + rel].to_vec();
                                    let inner = rewrite_inline_html(inner_raw);
                                    out.push(make_html_wrap(kind, inner, &attrs));
                                    consumed_to = Some(i + 1 + rel);
                                    break;
                                }
                                // No matching close: ignore the unpaired start tag.
                                continue;
                            }
                            match name.as_str() {
                                "br" => out.push(Inline::HardBreak),
                                "img" => out.push(Inline::Image {
                                    alt: vec![Inline::Text(html_attr(&attrs, "alt").unwrap_or("").to_string())],
                                    src: html_img_src(&attrs),
                                    width: html_dimension(&attrs, "width"),
                                    height: html_dimension(&attrs, "height"),
                                }),
                                "input" => {
                                    if html_attr(&attrs, "type").map(|v| v.eq_ignore_ascii_case("checkbox")).unwrap_or(false) {
                                        out.push(Inline::Task(html_has_attr(&attrs, "checked")));
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
                if let Some(end) = consumed_to {
                    i = end + 1;
                    continue;
                }
            }
            Inline::Emph(c) => out.push(Inline::Emph(rewrite_inline_html(c))),
            Inline::Strong(c) => out.push(Inline::Strong(rewrite_inline_html(c))),
            Inline::Strike(c) => out.push(Inline::Strike(rewrite_inline_html(c))),
            Inline::Sup(c) => out.push(Inline::Sup(rewrite_inline_html(c))),
            Inline::Sub(c) => out.push(Inline::Sub(rewrite_inline_html(c))),
            Inline::Kbd(c) => out.push(Inline::Kbd(rewrite_inline_html(c))),
            Inline::Underline(c) => out.push(Inline::Underline(rewrite_inline_html(c))),
            Inline::Mark(c) => out.push(Inline::Mark(rewrite_inline_html(c))),
            Inline::Link { children, dest } => out.push(Inline::Link { children: rewrite_inline_html(children), dest }),
            Inline::Image { alt, src, width, height } => out.push(Inline::Image { alt: rewrite_inline_html(alt), src, width, height }),
            other => out.push(other),
        }
        i += 1;
    }
    out
}

const SUP_MAP: &[(char, char)] = &[
    ('0', '⁰'), ('1', '¹'), ('2', '²'), ('3', '³'), ('4', '⁴'), ('5', '⁵'), ('6', '⁶'), ('7', '⁷'),
    ('8', '⁸'), ('9', '⁹'), ('+', '⁺'), ('-', '⁻'), ('−', '⁻'), ('=', '⁼'), ('(', '⁽'), (')', '⁾'),
    ('n', 'ⁿ'), ('i', 'ⁱ'), ('a', 'ᵃ'), ('b', 'ᵇ'), ('c', 'ᶜ'), ('d', 'ᵈ'), ('e', 'ᵉ'), ('f', 'ᶠ'),
    ('g', 'ᵍ'), ('h', 'ʰ'), ('j', 'ʲ'), ('k', 'ᵏ'), ('l', 'ˡ'), ('m', 'ᵐ'), ('o', 'ᵒ'), ('p', 'ᵖ'),
    ('r', 'ʳ'), ('s', 'ˢ'), ('t', 'ᵗ'), ('u', 'ᵘ'), ('v', 'ᵛ'), ('w', 'ʷ'), ('x', 'ˣ'), ('y', 'ʸ'),
    ('z', 'ᶻ'), ('α', 'ᵅ'), ('β', 'ᵝ'), ('γ', 'ᵞ'), ('δ', 'ᵟ'), ('θ', 'ᶿ'), ('φ', 'ᵠ'), ('χ', 'ᵡ'),
];
const SUB_MAP: &[(char, char)] = &[
    ('0', '₀'), ('1', '₁'), ('2', '₂'), ('3', '₃'), ('4', '₄'), ('5', '₅'), ('6', '₆'), ('7', '₇'),
    ('8', '₈'), ('9', '₉'), ('+', '₊'), ('-', '₋'), ('−', '₋'), ('=', '₌'), ('(', '₍'), (')', '₎'),
    ('a', 'ₐ'), ('e', 'ₑ'), ('h', 'ₕ'), ('i', 'ᵢ'), ('j', 'ⱼ'), ('k', 'ₖ'), ('l', 'ₗ'), ('m', 'ₘ'),
    ('n', 'ₙ'), ('o', 'ₒ'), ('p', 'ₚ'), ('r', 'ᵣ'), ('s', 'ₛ'), ('t', 'ₜ'), ('u', 'ᵤ'), ('v', 'ᵥ'),
    ('x', 'ₓ'), ('β', 'ᵦ'), ('γ', 'ᵧ'), ('ρ', 'ᵨ'), ('φ', 'ᵩ'), ('χ', 'ᵪ'),
];

fn map_script_text(text: &str, sup: bool) -> Option<String> {
    let table = if sup { SUP_MAP } else { SUB_MAP };
    let mut out = String::new();
    for ch in text.chars() {
        if ch.is_whitespace() {
            out.push(' ');
            continue;
        }
        let mapped = table.iter().find(|(a, _)| *a == ch).map(|(_, b)| *b)?;
        out.push(mapped);
    }
    if out.is_empty() { None } else { Some(out) }
}

fn html_sup_text(text: &str) -> String {
    map_script_text(text, true).unwrap_or_else(|| format!("^({})", text))
}

fn html_sub_text(text: &str) -> String {
    map_script_text(text, false).unwrap_or_else(|| format!("_({})", text))
}


fn html_class_lang(attrs: &[(String, String)]) -> Option<String> {
    let class = html_attr(attrs, "class")?;
    for tok in class.split_whitespace() {
        for prefix in ["language-", "lang-", "highlight-source-"] {
            if let Some(rest) = tok.strip_prefix(prefix) {
                if !rest.is_empty() {
                    return Some(rest.to_string());
                }
            }
        }
    }
    None
}

fn html_pre_content(el: &HtmlElement) -> (String, String) {
    let mut lang = String::new();
    if let Some(code) = html_find_first(&el.children, "code") {
        if let Some(l) = html_class_lang(&code.attrs) {
            lang = l;
        }
    }
    if lang.is_empty() {
        if let Some(l) = html_class_lang(&el.attrs) {
            lang = l;
        }
    }
    let mut code = html_plain_text(&el.children);
    if let Some(stripped) = code.strip_prefix('\n') {
        code = stripped.to_string();
    }
    (lang, code)
}

fn html_collect_table_rows(
    nodes: &[HtmlNode],
    rows: &mut Vec<(bool, Vec<Vec<Inline>>)>,
    col_aligns: &mut Vec<Option<Alignment>>,
) {
    for n in nodes {
        let HtmlNode::Element(e) = n else { continue };
        match e.name.as_str() {
            "tr" => {
                let mut cells: Vec<Vec<Inline>> = Vec::new();
                let mut has_th = false;
                for ch in &e.children {
                    if let HtmlNode::Element(cell) = ch {
                        if cell.name == "td" || cell.name == "th" {
                            if cell.name == "th" {
                                has_th = true;
                            }
                            let idx = cells.len();
                            cells.push(html_inlines_from_nodes(&cell.children));
                            if let Some(a) = html_align(&cell.attrs) {
                                if col_aligns.len() <= idx {
                                    col_aligns.resize(idx + 1, None);
                                }
                                if col_aligns[idx].is_none() {
                                    col_aligns[idx] = Some(a);
                                }
                            }
                        }
                    }
                }
                if !cells.is_empty() {
                    rows.push((has_th, cells));
                }
            }
            "thead" | "tbody" | "tfoot" => html_collect_table_rows(&e.children, rows, col_aligns),
            _ => {}
        }
    }
}

fn html_table_blocks(el: &HtmlElement) -> Vec<Block> {
    let mut rows = Vec::new();
    let mut aligns = Vec::new();
    html_collect_table_rows(&el.children, &mut rows, &mut aligns);
    let mut out = Vec::new();
    for (i, (_, cells)) in rows.into_iter().enumerate() {
        let parts: Vec<String> = cells
            .iter()
            .map(|c| inline_plain(c).split_whitespace().collect::<Vec<_>>().join(" "))
            .collect();
        let text = parts.join(" │ ");
        if text.trim().is_empty() {
            continue;
        }
        if i == 0 {
            out.push(Block::Paragraph(vec![Inline::Strong(vec![Inline::Text(text)])]));
        } else {
            out.push(Block::Paragraph(vec![Inline::Text(text)]));
        }
    }
    out
}

fn html_list_block(el: &HtmlElement) -> Block {
    let ordered = el.name == "ol";
    let start = if ordered {
        html_attr(&el.attrs, "start")
            .and_then(|s| s.trim().parse::<u64>().ok())
            .or(Some(1))
    } else {
        None
    };
    let mut items: Vec<Vec<Block>> = Vec::new();
    for ch in &el.children {
        if let HtmlNode::Element(li) = ch {
            if li.name == "li" {
                let mut blocks = html_nodes_to_blocks(&li.children);
                if blocks.is_empty() {
                    blocks.push(Block::Paragraph(Vec::new()));
                }
                items.push(blocks);
            }
        }
    }
    Block::List { start, items }
}

fn html_details_parts(el: &HtmlElement) -> (Option<Vec<Inline>>, Vec<HtmlNode>, bool) {
    let open = html_has_attr(&el.attrs, "open");
    let mut summary: Option<Vec<Inline>> = None;
    let mut rest: Vec<HtmlNode> = Vec::new();
    for ch in &el.children {
        if let HtmlNode::Element(c) = ch {
            if c.name == "summary" && summary.is_none() {
                summary = Some(html_inlines_from_nodes(&c.children));
                continue;
            }
        }
        rest.push(ch.clone());
    }
    (summary, rest, open)
}

/// Convert HTML DOM nodes into ordinary preview blocks (used inside list items,
/// block quotes and `<details>` content).
fn html_nodes_to_blocks(nodes: &[HtmlNode]) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    let mut acc: Vec<Inline> = Vec::new();
    fn flush(acc: &mut Vec<Inline>, out: &mut Vec<Block>) {
        if has_visible_inline(acc) {
            out.push(Block::Paragraph(std::mem::take(acc)));
        } else {
            acc.clear();
        }
    }
    for n in nodes {
        match n {
            HtmlNode::Text(t) => acc.push(Inline::Text(t.clone())),
            HtmlNode::Element(e) => {
                let name = e.name.as_str();
                if is_inline_html_element(name) {
                    acc.extend(html_inlines_from_nodes(std::slice::from_ref(n)));
                    continue;
                }
                match name {
                    "p" => {
                        flush(&mut acc, &mut out);
                        let inl = html_inlines_from_nodes(&e.children);
                        if has_visible_inline(&inl) {
                            out.push(Block::Paragraph(inl));
                        }
                    }
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                        flush(&mut acc, &mut out);
                        let level = name[1..].parse::<u8>().unwrap_or(1);
                        let inl = html_inlines_from_nodes(&e.children);
                        if has_visible_inline(&inl) {
                            out.push(Block::Heading(level, inl));
                        }
                    }
                    "hr" => {
                        flush(&mut acc, &mut out);
                        out.push(Block::Rule);
                    }
                    "pre" => {
                        flush(&mut acc, &mut out);
                        let (lang, code) = html_pre_content(e);
                        out.push(Block::Code { lang, code });
                    }
                    "ul" | "ol" => {
                        flush(&mut acc, &mut out);
                        out.push(html_list_block(e));
                    }
                    "blockquote" => {
                        flush(&mut acc, &mut out);
                        let blocks = html_nodes_to_blocks(&e.children);
                        out.push(Block::Quote { kind: None, blocks });
                    }
                    "details" => {
                        flush(&mut acc, &mut out);
                        let (summary, rest, open) = html_details_parts(e);
                        let marker = if open { "▾ " } else { "▸ " };
                        let mut head = vec![Inline::Strong(vec![Inline::Text(marker.to_string())])];
                        if let Some(s) = summary {
                            head.extend(s);
                        }
                        out.push(Block::Paragraph(head));
                        out.extend(html_nodes_to_blocks(&rest));
                    }
                    "summary" => {
                        flush(&mut acc, &mut out);
                        let mut head = vec![Inline::Strong(vec![Inline::Text("▸ ".to_string())])];
                        head.extend(html_inlines_from_nodes(&e.children));
                        out.push(Block::Paragraph(head));
                    }
                    "table" => {
                        flush(&mut acc, &mut out);
                        out.extend(html_table_blocks(e));
                    }
                    "script" | "style" | "head" | "meta" | "link" | "title" => {}
                    _ => {
                        if html_has_block_descendant(&e.children) {
                            flush(&mut acc, &mut out);
                            out.extend(html_nodes_to_blocks(&e.children));
                        } else {
                            acc.extend(html_inlines_from_nodes(&e.children));
                        }
                    }
                }
            }
        }
    }
    flush(&mut acc, &mut out);
    out
}

fn inline_plain(inlines: &[Inline]) -> String {
    let mut s = String::new();
    for i in inlines {
        match i {
            Inline::Text(t) | Inline::Code(t) | Inline::Html(t) => s.push_str(t),
            Inline::Emph(c) | Inline::Strong(c) | Inline::Strike(c) | Inline::Sup(c) | Inline::Sub(c)
            | Inline::Kbd(c) | Inline::Underline(c) | Inline::Mark(c) => s.push_str(&inline_plain(c)),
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

fn standalone_image(inlines: &[Inline]) -> Option<(String, String, Option<u32>, Option<u32>)> {
    let useful: Vec<&Inline> = inlines
        .iter()
        .filter(|i| !matches!(i, Inline::SoftBreak | Inline::HardBreak) && !matches!(i, Inline::Text(t) if t.trim().is_empty()))
        .collect();
    if useful.len() != 1 {
        return None;
    }
    match useful[0] {
        Inline::Image { alt, src, width, height } => Some((src.clone(), inline_plain(alt), *width, *height)),
        Inline::Kbd(c) | Inline::Underline(c) | Inline::Mark(c) | Inline::Strong(c) | Inline::Emph(c) => standalone_image(c),
        Inline::Link { children, dest } => {
            if children.len() == 1 {
                if let Inline::Image { alt, src, width, height } = &children[0] {
                    let _ = dest;
                    return Some((src.clone(), inline_plain(alt), *width, *height));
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
                Inline::Sup(c) => {
                    let mapped = html_sup_text(&inline_plain(c));
                    style_merge_append(out, &mapped, style);
                }
                Inline::Sub(c) => {
                    let mapped = html_sub_text(&inline_plain(c));
                    style_merge_append(out, &mapped, style);
                }
                Inline::Kbd(c) => {
                    let st = style.overlay(Style::new().fg(Color::Ansi(15)).bg(Color::Ansi(238)).bold());
                    self.flatten_into(c, st, out);
                }
                Inline::Underline(c) => {
                    let mut st = style;
                    st.underline = true;
                    self.flatten_into(c, st, out);
                }
                Inline::Mark(c) => {
                    let st = style.overlay(Style::new().fg(Color::Ansi(0)).bg(Color::Ansi(11)).bold());
                    self.flatten_into(c, st, out);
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
                if let Some((src, alt, width, height)) = standalone_image(inlines) {
                    self.render_image(&src, &alt, width, height, &mut ctx);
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
                self.render_html_block(raw, &mut ctx);
            }
            Block::FrontMatter => {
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
        let push_row = |cells: &[Vec<Span>], out_lines: &mut Vec<Line>| {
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

    // ----- practical GitHub HTML subset -----

    fn render_html_block(&mut self, raw: &str, ctx: &mut Ctx) {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return;
        }
        if trimmed.starts_with("<!--") && trimmed.ends_with("-->") && trimmed.matches("<!--").count() == 1 {
            return;
        }
        let nodes = parse_html_dom(raw);
        if nodes.is_empty() {
            return;
        }
        self.render_html_nodes(&nodes, ctx, None);
    }

    fn flush_html_inline(&mut self, acc: &mut Vec<Inline>, ctx: &mut Ctx, align: Option<Alignment>) {
        if has_visible_inline(acc) {
            let inlines = std::mem::take(acc);
            self.render_html_paragraph(inlines, align, ctx);
        } else {
            acc.clear();
        }
    }

    fn render_html_paragraph(&mut self, inlines: Vec<Inline>, align: Option<Alignment>, ctx: &mut Ctx) {
        if let Some((src, alt, width, height)) = standalone_image(&inlines) {
            self.render_image(&src, &alt, width, height, ctx);
            return;
        }
        let spans = self.flatten(&inlines, base());
        let first = ctx.take_first();
        let rest = ctx.prefix.clone();
        let width = self.cfg.width.saturating_sub(width_of_spans(&first).max(width_of_spans(&rest))).max(8);
        let wrapped = wrap_spans(spans, width);
        for (i, content) in wrapped.into_iter().enumerate() {
            let pref = if i == 0 { &first } else { &rest };
            let content_w = width_of_spans(&content);
            let pad = match align {
                Some(Alignment::Center) => width.saturating_sub(content_w) / 2,
                Some(Alignment::Right) => width.saturating_sub(content_w),
                _ => 0,
            };
            let mut spans2 = pref.clone();
            if pad > 0 {
                spans2.push(Span::new(" ".repeat(pad), base()));
            }
            spans2.extend(content);
            self.push_line(Line::new(0, spans2));
        }
        if ctx.list_depth == 0 {
            self.ensure_blank();
        }
    }

    fn render_html_summary(&mut self, inlines: Vec<Inline>, marker: &str, ctx: &mut Ctx, align: Option<Alignment>) {
        let st = Style::new().bold().fg(Color::Ansi(14));
        let mut spans: Vec<Span> = vec![Span::new(marker.to_string(), Style::new().bold().fg(Color::Ansi(8)))];
        let flat = self.flatten(&inlines, st);
        spans.extend(flat);
        let first = ctx.take_first();
        let rest = ctx.prefix.clone();
        let width = self.cfg.width.saturating_sub(width_of_spans(&first).max(width_of_spans(&rest))).max(8);
        let wrapped = wrap_spans(spans, width);
        for (i, content) in wrapped.into_iter().enumerate() {
            let pref = if i == 0 { &first } else { &rest };
            let content_w = width_of_spans(&content);
            let pad = match align {
                Some(Alignment::Center) => width.saturating_sub(content_w) / 2,
                Some(Alignment::Right) => width.saturating_sub(content_w),
                _ => 0,
            };
            let mut spans2 = pref.clone();
            if pad > 0 {
                spans2.push(Span::new(" ".repeat(pad), base()));
            }
            spans2.extend(content);
            self.push_line(Line::new(0, spans2));
        }
        self.ensure_blank();
    }

    fn render_html_details(&mut self, el: &HtmlElement, ctx: &mut Ctx, align: Option<Alignment>) {
        let (summary, rest, open) = html_details_parts(el);
        let marker = if open { "▾ " } else { "▸ " };
        let inlines = summary.unwrap_or_default();
        self.render_html_summary(inlines, marker, ctx, align);
        // A terminal preview cannot collapse content interactively, so the body
        // is always shown beneath the summary line.
        self.render_html_nodes(&rest, ctx, align);
    }

    fn render_html_table(&mut self, el: &HtmlElement, ctx: &mut Ctx) {
        let mut rows: Vec<(bool, Vec<Vec<Inline>>)> = Vec::new();
        let mut col_aligns: Vec<Option<Alignment>> = Vec::new();
        html_collect_table_rows(&el.children, &mut rows, &mut col_aligns);
        if rows.is_empty() {
            return;
        }
        // The first row is rendered as the header row (GitHub tables use <th>
        // there, but even header-less HTML tables read best with a header bar).
        let (_has_th, head_raw) = rows.remove(0);
        let ncols = head_raw.len().max(rows.iter().map(|(_, c)| c.len()).max().unwrap_or(0));
        if ncols == 0 {
            return;
        }
        let pad_cells = |cells: Vec<Vec<Inline>>| -> Vec<Vec<Inline>> {
            let mut c = cells;
            while c.len() < ncols {
                c.push(Vec::new());
            }
            c.truncate(ncols);
            c
        };
        let head = pad_cells(head_raw);
        let body: Vec<Vec<Vec<Inline>>> = rows.into_iter().map(|(_, c)| pad_cells(c)).collect();
        col_aligns.resize(ncols, None);
        let aligns: Vec<Alignment> = col_aligns.into_iter().map(|a| a.unwrap_or(Alignment::None)).collect();
        self.ensure_blank();
        self.render_table(&aligns, &head, &body, ctx);
        self.ensure_blank();
    }

    fn render_html_nodes(&mut self, nodes: &[HtmlNode], ctx: &mut Ctx, align: Option<Alignment>) {
        let mut acc: Vec<Inline> = Vec::new();
        for node in nodes {
            match node {
                HtmlNode::Text(t) => acc.push(Inline::Text(t.clone())),
                HtmlNode::Element(e) => {
                    let name = e.name.as_str();
                    if is_inline_html_element(name) {
                        acc.extend(html_inlines_from_nodes(std::slice::from_ref(node)));
                        continue;
                    }
                    match name {
                        "p" => {
                            self.flush_html_inline(&mut acc, ctx, align);
                            let a = html_align(&e.attrs).or(align);
                            let inl = html_inlines_from_nodes(&e.children);
                            if has_visible_inline(&inl) {
                                self.render_html_paragraph(inl, a, ctx);
                            }
                        }
                        "div" | "section" | "article" | "header" | "footer" | "main" | "aside" | "nav"
                        | "figure" | "figcaption" | "form" | "fieldset" | "center" => {
                            self.flush_html_inline(&mut acc, ctx, align);
                            let a = if name == "center" { Some(Alignment::Center) } else { html_align(&e.attrs).or(align) };
                            self.render_html_nodes(&e.children, ctx, a);
                        }
                        "details" => {
                            self.flush_html_inline(&mut acc, ctx, align);
                            self.render_html_details(e, ctx, align);
                        }
                        "summary" => {
                            self.flush_html_inline(&mut acc, ctx, align);
                            let inl = html_inlines_from_nodes(&e.children);
                            self.render_html_summary(inl, "▸ ", ctx, align);
                        }
                        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                            self.flush_html_inline(&mut acc, ctx, align);
                            let level = name[1..].parse::<u8>().unwrap_or(1);
                            let inl = html_inlines_from_nodes(&e.children);
                            if has_visible_inline(&inl) {
                                self.render_block(&Block::Heading(level, inl), ctx.clone());
                            }
                        }
                        "hr" => {
                            self.flush_html_inline(&mut acc, ctx, align);
                            self.render_block(&Block::Rule, ctx.clone());
                        }
                        "pre" => {
                            self.flush_html_inline(&mut acc, ctx, align);
                            let (lang, code) = html_pre_content(e);
                            self.render_block(&Block::Code { lang, code }, ctx.clone());
                        }
                        "table" => {
                            self.flush_html_inline(&mut acc, ctx, align);
                            self.render_html_table(e, ctx);
                        }
                        "ul" | "ol" => {
                            self.flush_html_inline(&mut acc, ctx, align);
                            let block = html_list_block(e);
                            self.render_block(&block, ctx.clone());
                        }
                        "blockquote" => {
                            self.flush_html_inline(&mut acc, ctx, align);
                            let blocks = html_nodes_to_blocks(&e.children);
                            if !blocks.is_empty() {
                                self.render_block(&Block::Quote { kind: None, blocks }, ctx.clone());
                            }
                        }
                        "script" | "style" | "head" | "meta" | "link" | "title" => {}
                        _ => {
                            if html_has_block_descendant(&e.children) {
                                self.flush_html_inline(&mut acc, ctx, align);
                                self.render_html_nodes(&e.children, ctx, align);
                            } else {
                                acc.extend(html_inlines_from_nodes(&e.children));
                            }
                        }
                    }
                }
            }
        }
        self.flush_html_inline(&mut acc, ctx, align);
    }

    fn render_image(&mut self, src: &str, alt: &str, width_hint: Option<u32>, height_hint: Option<u32>, ctx: &mut Ctx) {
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
        match image_render::load_image_block_sized(&bytes, &alt_label, &img_cfg, width_hint, height_hint) {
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
    // ----- practical GitHub HTML subset -----

    fn html_cfg(width: usize, base: &std::path::Path) -> PreviewConfig {
        let mut c = cfg(width);
        c.base_dir = base.to_path_buf();
        c.mode = ImageMode::Blocks;
        c
    }

    fn write_red_png(dir: &std::path::Path, name: &str) {
        let img = image::RgbaImage::from_pixel(16, 16, image::Rgba([255, 0, 0, 255]));
        img.save(dir.join(name)).unwrap();
    }

    #[test]
    fn html_centered_picture_block_renders_image() {
        let dir = std::env::temp_dir().join(format!("nanomd_html_img_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        write_red_png(&dir, "red.png");
        let c = html_cfg(48, &dir);
        let doc = render_markdown("<p align=\"center\">\n  <img src=\"red.png\" alt=\"banner\">\n</p>\n", &c);
        let t = all_text(&doc);
        assert!(t.contains('▀'), "embedded image should be rendered with blocks: {}", t);
        assert!(doc.warnings.is_empty(), "{:?}", doc.warnings);
        let img_line = doc.rows.iter().find_map(|r| match r {
            PreviewRow::Line(l) if text_of(&l.spans).contains('▀') => Some(l),
            _ => None,
        }).unwrap();
        assert!(img_line.indent > 0, "centered image should be indented");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn html_missing_image_shows_placeholder() {
        let d = render("<p align=\"center\"><img src=\"missing.png\" alt=\"Banner\"></p>\n", 60);
        let t = all_text(&d);
        assert!(t.contains("[image: Banner") && t.contains("missing.png"), "{}", t);
    }

    #[test]
    fn html_p_alignment() {
        let d = render("<p align=\"center\">centered text</p>\n\n<p align=\"right\">right text</p>\n", 40);
        let center = d.rows.iter().find_map(|r| match r {
            PreviewRow::Line(l) if text_of(&l.spans).contains("centered text") => Some(text_of(&l.spans)),
            _ => None,
        }).unwrap();
        let right = d.rows.iter().find_map(|r| match r {
            PreviewRow::Line(l) if text_of(&l.spans).contains("right text") => Some(text_of(&l.spans)),
            _ => None,
        }).unwrap();
        assert_eq!(center, format!("{}centered text", " ".repeat(13)));
        assert_eq!(right, format!("{}right text", " ".repeat(30)));
        assert!(right.ends_with("right text"));
    }

    #[test]
    fn html_details_and_summary() {
        let d = render("<details open>\n<summary>More <kbd>info</kbd></summary>\n<p>Hidden <b>body</b></p>\n</details>\n", 60);
        let t = all_text(&d);
        assert!(t.contains("▾ More info"), "{}", t);
        assert!(t.contains("Hidden body"), "{}", t);
        assert!(styled_text(&d, "More").unwrap().bold);
        assert!(styled_text(&d, "body").unwrap().bold);
        assert!(styled_text(&d, "info").unwrap().bg.is_some());
        let d = render("<details><summary>Closed</summary><p>Still shown</p></details>\n", 60);
        let t = all_text(&d);
        assert!(t.contains("▸ Closed") && t.contains("Still shown"), "{}", t);
    }

    #[test]
    fn html_table_box_drawing_and_alignment() {
        let d = render("<table>\n<tr><th>Name</th><th align=\"right\">Qty</th></tr>\n<tr><td>apple</td><td align=\"right\">3</td></tr>\n<tr><td>kiwi</td><td>12</td></tr>\n</table>\n", 60);
        let t = all_text(&d);
        assert!(t.contains('┌') && t.contains('┬') && t.contains('└'), "{}", t);
        assert!(t.contains("Name") && t.contains("Qty") && t.contains("apple") && t.contains("kiwi"), "{}", t);
        let row = t.lines().find(|l| l.contains("apple")).unwrap();
        assert!(row.contains("3 │"), "right-aligned HTML cell: {}", row);
        assert!(styled_text(&d, "Name").unwrap().bold);
    }

    #[test]
    fn html_div_lists_and_pre_code() {
        let d = render("<div>\n<p>First <b>para</b></p>\n<ul><li>One</li><li>Two <code>x</code></li></ul>\n<pre><code class=\"language-rust\">fn main() {}</code></pre>\n</div>\n", 60);
        let t = all_text(&d);
        assert!(t.contains("First para"), "{}", t);
        assert!(t.contains("• One") && t.contains("• Two x"), "{}", t);
        assert!(t.contains("rust") && t.contains("fn main() {}"), "{}", t);
        assert!(styled_text(&d, "para").unwrap().bold);
    }

    #[test]
    fn html_entities_and_entity_decoding() {
        let d = render("<p>1 &lt; 2 &amp; 3 &gt; 2 &mdash; &#169; &nbsp;ok</p>\n", 60);
        let t = all_text(&d);
        assert!(t.contains("1 < 2 & 3 > 2 — ©"), "{}", t);
    }

    #[test]
    fn html_picture_uses_img_or_source_fallback() {
        let dir = std::env::temp_dir().join(format!("nanomd_html_pic_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        write_red_png(&dir, "red.png");
        let c = html_cfg(48, &dir);
        let d = render_markdown("<p align=\"center\"><picture><source srcset=\"other.webp 1x\"><img src=\"red.png\" alt=\"Pic\"></picture></p>\n", &c);
        assert!(all_text(&d).contains('▀'), "{}", all_text(&d));
        let d = render("<picture><source srcset=\"fallback.png 2x\"></picture>\n", 60);
        let t = all_text(&d);
        assert!(t.contains("fallback.png") && t.contains("[image:"), "{}", t);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn html_inline_kbd_br_sup_sub_link_and_img() {
        let d = render("Press <kbd>Ctrl</kbd>+<kbd>C</kbd> to copy.<br>Second line with H<sub>2</sub>O and x<sup>2</sup>.\n", 80);
        let t = all_text(&d);
        assert!(t.contains("Press Ctrl+C to copy."), "{}", t);
        assert!(t.contains("Second line with H₂O and x²."), "{}", t);
        let kbd = styled_text(&d, "Ctrl").unwrap();
        assert_eq!(kbd.bg, Some(Color::Ansi(238)));
        assert!(kbd.bold);
        let d = render("See <a href=\"https://example.com\">the docs</a> and <u>under</u> <mark>marked</mark>.\n", 80);
        let t = all_text(&d);
        assert!(t.contains("the docs (https://example.com)"), "{}", t);
        assert!(styled_text(&d, "under").unwrap().underline);
        assert_eq!(styled_text(&d, "marked").unwrap().bg, Some(Color::Ansi(11)));
        let d = render("Text with <img src=\"inline.png\" alt=\"inline pic\"> inside.\n", 80);
        assert!(all_text(&d).contains("[image: inline pic]"), "{}", all_text(&d));
    }

    #[test]
    fn html_unknown_tags_are_transparent_and_safe() {
        let d = render("<div><custom-tag>Hello</custom-tag> <span>world</span></div>\n\n<script>alert('x < y')</script>\n\n<style>.x{color:red}</style>\n", 60);
        let t = all_text(&d);
        assert!(t.contains("Hello world"), "{}", t);
        assert!(!t.contains("alert") && !t.contains("color:red"), "script/style must be skipped: {}", t);
        let d = render("<p>unclosed <b>bold\n\n<div>after break", 60);
        assert!(!d.rows.is_empty());
    }
    #[test]
    fn html_width_and_height_attributes_resize_images() {
        let dir = std::env::temp_dir().join(format!("nanomd_html_size_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let img = image::RgbaImage::from_pixel(16, 16, image::Rgba([255, 0, 0, 255]));
        img.save(dir.join("icon.png")).unwrap();
        let c = html_cfg(80, &dir); // 8x16 cells, blocks mode
        fn image_lines(doc: &PreviewDoc) -> Vec<(usize, usize)> {
            doc.rows
                .iter()
                .filter_map(|r| match r {
                    PreviewRow::Line(l) if text_of(&l.spans).contains('▀') || text_of(&l.spans).trim().is_empty() && !l.spans.is_empty() => {
                        let w: usize = l.spans.iter().map(|s| unicode_width::UnicodeWidthStr::width(s.text.as_str())).sum();
                        if w > 0 { Some((w, l.spans.len())) } else { None }
                    }
                    _ => None,
                })
                .collect()
        }
        let natural = render_markdown("<p><img src=\"icon.png\" alt=\"icon\"></p>\n", &c);
        let l0 = image_lines(&natural);
        assert_eq!(l0.len(), 1, "{:?}", all_text(&natural));
        assert_eq!(l0[0].0, 2, "16px at 8px cells is 2 columns");
        let wide = render_markdown("<p><img src=\"icon.png\" width=\"64\" alt=\"wide\"></p>\n", &c);
        let l1 = image_lines(&wide);
        assert_eq!(l1.len(), 4, "64x64 px occupies 8x4 cells: {:?}", all_text(&wide));
        assert!(l1.iter().all(|(w, _)| *w == 8), "{:?}", l1);
        let tall = render_markdown("<p><img src=\"icon.png\" height=\"32\" alt=\"tall\"></p>\n", &c);
        let l2 = image_lines(&tall);
        assert_eq!(l2.len(), 2, "32x32 px occupies 4x2 cells: {:?}", all_text(&tall));
        assert!(l2.iter().all(|(w, _)| *w == 4), "{:?}", l2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn html_percent_width_is_treated_as_fit_available() {
        let dir = std::env::temp_dir().join(format!("nanomd_html_pct_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let img = image::RgbaImage::from_pixel(16, 16, image::Rgba([0, 255, 0, 255]));
        img.save(dir.join("icon.png")).unwrap();
        let c = html_cfg(80, &dir);
        let d = render_markdown("<img src=\"icon.png\" width=\"100%\" alt=\"pct\">\n", &c);
        assert!(all_text(&d).contains('▀'), "{:?}", all_text(&d));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
