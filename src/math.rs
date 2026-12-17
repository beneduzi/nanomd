//! KaTeX-compatible LaTeX rendering for the terminal.
//!
//! Expressions are parsed and converted to presentation MathML by `katex-rs`
//! (the Rust port of KaTeX), then laid out into a small 2D cell typesetter
//! supporting fractions, radicals, scripts, limits, matrices and delimiters.

use katex::{KatexContext, OutputFormat, Settings};
use roxmltree::Node;
use unicode_width::UnicodeWidthChar;

use crate::preview::{Line, Span};
use crate::style::Style;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Cell {
    text: String,
    italic: bool,
}

impl Cell {
    fn blank() -> Self {
        Self { text: " ".into(), italic: false }
    }
}

#[derive(Debug, Clone)]
struct MBox {
    rows: Vec<Vec<Cell>>,
    baseline: usize,
}

fn width_of(s: &str) -> usize {
    s.chars().filter(|c| !is_combining(*c)).map(|c| UnicodeWidthChar::width(c).unwrap_or(0)).sum()
}

fn is_combining(c: char) -> bool {
    matches!(c as u32, 0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F)
}

fn cells_of(s: &str, italic: bool) -> Vec<Cell> {
    let mut out: Vec<Cell> = Vec::new();
    for ch in s.chars() {
        let w = UnicodeWidthChar::width(ch).unwrap_or(0);
        if w == 0 {
            if let Some(last) = out.last_mut() {
                last.text.push(ch);
            } else {
                out.push(Cell { text: ch.to_string(), italic });
            }
            continue;
        }
        out.push(Cell { text: ch.to_string(), italic });
        for _ in 1..w {
            out.push(Cell { text: String::new(), italic });
        }
    }
    out
}

impl MBox {
    fn empty() -> Self {
        Self { rows: vec![vec![]], baseline: 0 }
    }

    fn width(&self) -> usize {
        self.rows.iter().map(|r| r.len()).max().unwrap_or(0)
    }

    fn height(&self) -> usize {
        self.rows.len().max(1)
    }

    fn normalize(mut self) -> Self {
        if self.rows.is_empty() {
            self.rows.push(vec![]);
        }
        let w = self.width();
        for row in self.rows.iter_mut() {
            row.resize(w, Cell::blank());
        }
        if self.baseline >= self.rows.len() {
            self.baseline = self.rows.len() - 1;
        }
        self
    }

    fn text(s: &str, italic: bool) -> Self {
        let cells = cells_of(s, italic);
        let w = cells.len();
        Self { rows: vec![cells], baseline: 0 }.normalize_width(w)
    }

    fn normalize_width(self, _w: usize) -> Self {
        self.normalize()
    }

    fn pad_center(self, width: usize) -> Self {
        let b = self.normalize();
        let bw = b.width();
        if bw >= width {
            return b;
        }
        let left = (width - bw) / 2;
        let right = width - bw - left;
        let mut rows = Vec::with_capacity(b.rows.len());
        for row in b.rows {
            let mut r = Vec::with_capacity(width);
            r.extend(std::iter::repeat(Cell::blank()).take(left));
            r.extend(row);
            r.extend(std::iter::repeat(Cell::blank()).take(right));
            rows.push(r);
        }
        Self { rows, baseline: b.baseline }
    }

    fn pad_left(self, n: usize) -> Self {
        let b = self.normalize();
        if n == 0 {
            return b;
        }
        let mut rows = Vec::with_capacity(b.rows.len());
        for row in b.rows {
            let mut r = Vec::with_capacity(row.len() + n);
            r.extend(std::iter::repeat(Cell::blank()).take(n));
            r.extend(row);
            rows.push(r);
        }
        Self { rows, baseline: b.baseline }
    }
}

fn concat(boxes: Vec<MBox>) -> MBox {
    if boxes.is_empty() {
        return MBox::empty();
    }
    let boxes: Vec<MBox> = boxes.into_iter().map(MBox::normalize).collect();
    let top = boxes.iter().map(|b| b.baseline).max().unwrap_or(0);
    let bottom = boxes.iter().map(|b| b.rows.len().saturating_sub(1).saturating_sub(b.baseline)).max().unwrap_or(0);
    let height = top + 1 + bottom;
    let width: usize = boxes.iter().map(|b| b.width()).sum();
    let mut rows = vec![Vec::with_capacity(width); height];
    for b in &boxes {
        let start = top - b.baseline;
        for (i, row) in b.rows.iter().enumerate() {
            rows[start + i].extend(row.iter().cloned());
        }
        // Rows not covered by this box need blanks for its width.
        for (i, row) in rows.iter_mut().enumerate() {
            if i < start || i >= start + b.rows.len() {
                row.extend(std::iter::repeat(Cell::blank()).take(b.width()));
            }
        }
    }
    MBox { rows, baseline: top }.normalize()
}

fn stack_above(base: MBox, above: MBox) -> MBox {
    let base = base.normalize();
    let above = above.normalize();
    let w = base.width().max(above.width());
    let base_baseline = base.baseline;
    let a = above.pad_center(w);
    let b = base.pad_center(w);
    let top_h = a.rows.len();
    let mut rows = a.rows;
    rows.extend(b.rows);
    MBox { rows, baseline: top_h + base_baseline }.normalize()
}

fn stack_below(base: MBox, below: MBox) -> MBox {
    let base = base.normalize();
    let below = below.normalize();
    let w = base.width().max(below.width());
    let base_baseline = base.baseline;
    let b = base.pad_center(w);
    let d = below.pad_center(w);
    let mut rows = b.rows;
    rows.extend(d.rows);
    MBox { rows, baseline: base_baseline }.normalize()
}

fn stack_under_over(base: MBox, under: Option<MBox>, over: Option<MBox>) -> MBox {
    let w = base
        .width()
        .max(under.as_ref().map(|b| b.width()).unwrap_or(0))
        .max(over.as_ref().map(|b| b.width()).unwrap_or(0));
    let base_c = base.pad_center(w);
    let over_c = over.map(|b| b.pad_center(w));
    let under_c = under.map(|b| b.pad_center(w));
    let over_h = over_c.as_ref().map(|b| b.rows.len()).unwrap_or(0);
    let mut rows = Vec::new();
    if let Some(o) = over_c {
        rows.extend(o.rows);
    }
    rows.extend(base_c.rows.clone());
    if let Some(u) = under_c {
        rows.extend(u.rows);
    }
    MBox { rows, baseline: over_h + base_c.baseline }.normalize()
}

fn frac(num: MBox, den: MBox, bar: bool) -> MBox {
    let num = num.normalize();
    let den = den.normalize();
    let w = num.width().max(den.width()).max(1);
    let line_w = w + 2;
    let n = num.pad_center(line_w);
    let d = den.pad_center(line_w);
    let mut rows = Vec::new();
    let num_h = n.rows.len();
    rows.extend(n.rows);
    if bar {
        rows.push(vec![Cell { text: "─".into(), italic: false }; line_w]);
    }
    rows.extend(d.rows);
    MBox { rows, baseline: num_h }.normalize()
}

fn delimiter_col(ch: char, height: usize) -> Vec<String> {
    let h = height.max(1);
    if h == 1 {
        return vec![ch.to_string()];
    }
    let parts = |top: &str, ext: &str, mid: &str, ext2: &str, bot: &str| -> Vec<String> {
        let mut v = Vec::with_capacity(h);
        v.push(top.to_string());
        for i in 1..h - 1 {
            if h >= 3 && i == h / 2 {
                v.push(mid.to_string());
            } else if !ext2.is_empty() && i >= h / 2 {
                v.push(ext2.to_string());
            } else {
                v.push(ext.to_string());
            }
        }
        v.push(bot.to_string());
        v
    };
    match ch {
        '(' => parts("⎛", "⎜", "⎜", "⎜", "⎝"),
        ')' => parts("⎞", "⎟", "⎟", "⎟", "⎠"),
        '[' => parts("⎡", "⎢", "⎢", "⎢", "⎣"),
        ']' => parts("⎤", "⎥", "⎥", "⎥", "⎦"),
        '{' => parts("⎧", "⎪", "⎨", "⎪", "⎩"),
        '}' => parts("⎫", "⎪", "⎬", "⎪", "⎭"),
        '|' => parts("│", "│", "│", "│", "│"),
        '‖' => parts("║", "║", "║", "║", "║"),
        '<' => parts("⎛", "⎜", "⎜", "⎜", "⎝"),
        '>' => parts("⎞", "⎟", "⎟", "⎟", "⎠"),
        '⟨' => parts("⎛", "⎜", "⎜", "⎜", "⎝"),
        '⟩' => parts("⎞", "⎟", "⎟", "⎟", "⎠"),
        _ => vec![ch.to_string(); h],
    }
}

fn delimiter_box(ch: char, height: usize, baseline: usize) -> MBox {
    let pieces = delimiter_col(ch, height);
    let rows = pieces
        .into_iter()
        .map(|p| cells_of(&p, false))
        .collect::<Vec<_>>();
    MBox { rows, baseline: baseline.min(height.saturating_sub(1)) }.normalize()
}

fn wrap_fences(open: char, close: char, inner: MBox) -> MBox {
    let inner = inner.normalize();
    let h = inner.rows.len();
    if h <= 1 {
        return concat(vec![MBox::text(&open.to_string(), false), inner, MBox::text(&close.to_string(), false)]);
    }
    let left = delimiter_box(open, h, inner.baseline);
    let right = delimiter_box(close, h, inner.baseline);
    concat(vec![left, inner, right])
}

const SUPERSCRIPTS: &[(char, char)] = &[
    ('0', '⁰'), ('1', '¹'), ('2', '²'), ('3', '³'), ('4', '⁴'), ('5', '⁵'), ('6', '⁶'), ('7', '⁷'),
    ('8', '⁸'), ('9', '⁹'), ('+', '⁺'), ('-', '⁻'), ('−', '⁻'), ('=', '⁼'), ('(', '⁽'), (')', '⁾'),
    ('n', 'ⁿ'), ('i', 'ⁱ'), ('a', 'ᵃ'), ('b', 'ᵇ'), ('c', 'ᶜ'), ('d', 'ᵈ'), ('e', 'ᵉ'), ('f', 'ᶠ'),
    ('g', 'ᵍ'), ('h', 'ʰ'), ('j', 'ʲ'), ('k', 'ᵏ'), ('l', 'ˡ'), ('m', 'ᵐ'), ('o', 'ᵒ'), ('p', 'ᵖ'),
    ('r', 'ʳ'), ('s', 'ˢ'), ('t', 'ᵗ'), ('u', 'ᵘ'), ('v', 'ᵛ'), ('w', 'ʷ'), ('x', 'ˣ'), ('y', 'ʸ'),
    ('z', 'ᶻ'), ('α', 'ᵅ'), ('β', 'ᵝ'), ('γ', 'ᵞ'), ('δ', 'ᵟ'), ('θ', 'ᶿ'), ('φ', 'ᵠ'), ('χ', 'ᵡ'),
];

const SUBSCRIPTS: &[(char, char)] = &[
    ('0', '₀'), ('1', '₁'), ('2', '₂'), ('3', '₃'), ('4', '₄'), ('5', '₅'), ('6', '₆'), ('7', '₇'),
    ('8', '₈'), ('9', '₉'), ('+', '₊'), ('-', '₋'), ('−', '₋'), ('=', '₌'), ('(', '₍'), (')', '₎'),
    ('a', 'ₐ'), ('e', 'ₑ'), ('h', 'ₕ'), ('i', 'ᵢ'), ('j', 'ⱼ'), ('k', 'ₖ'), ('l', 'ₗ'), ('m', 'ₘ'),
    ('n', 'ₙ'), ('o', 'ₒ'), ('p', 'ₚ'), ('r', 'ᵣ'), ('s', 'ₛ'), ('t', 'ₜ'), ('u', 'ᵤ'), ('v', 'ᵥ'),
    ('x', 'ₓ'), ('β', 'ᵦ'), ('γ', 'ᵧ'), ('ρ', 'ᵨ'), ('φ', 'ᵩ'), ('χ', 'ᵪ'),
];

fn map_script(b: &MBox, table: &[(char, char)]) -> Option<String> {
    let b = b.clone().normalize();
    if b.rows.len() != 1 || b.baseline != 0 {
        return None;
    }
    let mut out = String::new();
    for cell in &b.rows[0] {
        if cell.text.is_empty() {
            continue;
        }
        let mut chars = cell.text.chars();
        let ch = chars.next()?;
        if chars.next().is_some() {
            return None;
        }
        let mapped = table.iter().find(|(a, _)| *a == ch).map(|(_, b)| *b)?;
        out.push(mapped);
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn attach_right(base: MBox, script: &str, width: usize) -> MBox {
    let base = base.normalize();
    let sc = cells_of(script, false);
    let mut rows = base.rows.clone();
    let w_extra = width.max(sc.len());
    for row in rows.iter_mut() {
        row.extend(std::iter::repeat(Cell::blank()).take(w_extra));
    }
    let target = base.baseline.min(rows.len() - 1);
    for (i, c) in sc.into_iter().enumerate() {
        rows[target][base.width() + i] = c;
    }
    MBox { rows, baseline: base.baseline }
}

fn scripts(base: MBox, sup: Option<MBox>, sub: Option<MBox>) -> MBox {
    let base = base.normalize();
    // Prefer compact Unicode scripts when both are simple.
    match (&sup, &sub) {
        (Some(s), None) => {
            if let Some(m) = map_script(s, SUPERSCRIPTS) {
                return attach_right(base, &m, m.chars().count());
            }
        }
        (None, Some(s)) => {
            if let Some(m) = map_script(s, SUBSCRIPTS) {
                return attach_right(base, &m, m.chars().count());
            }
        }
        (Some(su), Some(sb)) => {
            if let (Some(ms), Some(mb)) = (map_script(su, SUPERSCRIPTS), map_script(sb, SUBSCRIPTS)) {
                let combined = format!("{}{}", mb, ms);
                let w = width_of(&combined);
                return attach_right(base, &combined, w);
            }
        }
        _ => {}
    }
    let base_w = base.width();
    let script_w = sup.as_ref().map(|s| s.width()).unwrap_or(0).max(sub.as_ref().map(|s| s.width()).unwrap_or(0));
    let top_extra = sup.as_ref().map(|s| s.rows.len()).unwrap_or(0);
    let base_bottom = base.rows.len() - 1 - base.baseline;
    let sub_rows = sub.as_ref().map(|s| s.rows.len()).unwrap_or(0);
    let below_extra = sub_rows.max(base_bottom);
    let total_h = top_extra + base.rows.len() + below_extra.saturating_sub(base_bottom);
    let total_w = base_w + script_w + 1;
    let mut rows = vec![vec![Cell::blank(); total_w]; total_h];
    // base
    for (i, row) in base.rows.iter().enumerate() {
        for (j, c) in row.iter().enumerate() {
            rows[top_extra + i][j] = c.clone();
        }
    }
    if let Some(s) = sup {
        let s = s.normalize();
        let left = base_w + 1 + (script_w - s.width()) / 2;
        for (i, row) in s.rows.iter().enumerate() {
            // Align the bottom of the superscript roughly with the top of the base.
            let target = top_extra.saturating_sub(s.rows.len() - i);
            for (j, c) in row.iter().enumerate() {
                if target < rows.len() && left + j < total_w {
                    rows[target][left + j] = c.clone();
                }
            }
        }
    }
    if let Some(s) = sub {
        let s = s.normalize();
        let left = base_w + 1 + (script_w - s.width()) / 2;
        let start = top_extra + base.baseline + 1;
        for (i, row) in s.rows.iter().enumerate() {
            if start + i < rows.len() {
                for (j, c) in row.iter().enumerate() {
                    if left + j < total_w {
                        rows[start + i][left + j] = c.clone();
                    }
                }
            }
        }
    }
    MBox { rows, baseline: top_extra + base.baseline }.normalize()
}

fn is_binary_or_relation(op: &str) -> bool {
    matches!(
        op,
        "+" | "−" | "-" | "=" | "<" | ">" | "≤" | "≥" | "≠" | "≈" | "≡" | "∼" | "→" | "←" | "↔"
            | "⇒" | "⇐" | "⇔" | "∈" | "∉" | "⊂" | "⊃" | "⊆" | "⊇" | "×" | "·" | "÷" | "±" | "∓"
            | "∧" | "∨" | "∩" | "∪" | "⊕" | "⊗" | "≃" | "≅" | ":=" | "→" | "↦" | "∣" | "∥" | "⊥"
    )
}

fn element_children<'a, 'input>(node: Node<'a, 'input>) -> Vec<Node<'a, 'input>> {
    node.children().filter(|n| n.is_element()).collect()
}

fn node_text(node: Node) -> String {
    node.text().unwrap_or("").trim().to_string()
}

fn layout_mrow(children: &[Node]) -> MBox {
    if children.len() >= 2 {
        let first = children[0];
        let last = children[children.len() - 1];
        if first.tag_name().name() == "mo" && last.tag_name().name() == "mo" {
            let open = node_text(first);
            let close = node_text(last);
            let pair = match (open.as_str(), close.as_str()) {
                ("(", ")") => Some(('(', ')')),
                ("[", "]") => Some(('[', ']')),
                ("{", "}") => Some(('{', '}')),
                ("|", "|") => Some(('|', '|')),
                ("⟨", "⟩") => Some(('⟨', '⟩')),
                _ => None,
            };
            if let Some((o, c)) = pair {
                let middle = &children[1..children.len() - 1];
                if !middle.is_empty() {
                    let inner = concat(middle.iter().map(|n| layout_node(*n, false)).collect());
                    if inner.rows.len() > 1 {
                        return wrap_fences(o, c, inner);
                    }
                }
            }
        }
    }
    concat(children.iter().map(|n| layout_node(*n, false)).collect())
}

fn layout_mtable(node: Node) -> MBox {
    let mut trs = Vec::new();
    for c in element_children(node) {
        if c.tag_name().name() == "mtr" {
            trs.push(c);
        } else if c.tag_name().name() == "mtable" {
            trs.push(c);
        }
    }
    let mut cell_rows: Vec<Vec<MBox>> = Vec::new();
    for tr in trs {
        let cells = element_children(tr)
            .into_iter()
            .filter(|c| c.tag_name().name() == "mtd")
            .map(|td| concat(element_children(td).into_iter().map(|n| layout_node(n, false)).collect()))
            .collect::<Vec<_>>();
        if !cells.is_empty() {
            cell_rows.push(cells);
        }
    }
    if cell_rows.is_empty() {
        return MBox::empty();
    }
    let ncols = cell_rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let mut col_w = vec![0usize; ncols];
    for row in &cell_rows {
        for (j, c) in row.iter().enumerate() {
            col_w[j] = col_w[j].max(c.width());
        }
    }
    let rows_boxes: Vec<MBox> = cell_rows
        .into_iter()
        .map(|cells| {
            let mut boxes = Vec::new();
            for j in 0..ncols {
                let b = cells.get(j).cloned().unwrap_or_else(MBox::empty).pad_center(col_w[j]);
                boxes.push(b);
                if j + 1 < ncols {
                    boxes.push(MBox::text("  ", false));
                }
            }
            concat(boxes)
        })
        .collect();
    // Vertically stack table rows (aligning their baselines).
    let mut result = rows_boxes[0].clone();
    for rb in rows_boxes.into_iter().skip(1) {
        result = stack_below(result, rb);
    }
    result
}

fn layout_node(node: Node, _display: bool) -> MBox {
    let tag = node.tag_name().name();
    match tag {
        "math" | "mrow" | "mstyle" | "mpadded" | "merror" | "menclose" | "mphantom" | "msqrt" | "mroot" => {
            if tag == "msqrt" {
                let inner = layout_mrow(&element_children(node));
                return radical(inner, None);
            }
            if tag == "mroot" {
                let ch = element_children(node);
                if ch.len() >= 2 {
                    let inner = layout_node(ch[0], false);
                    let idx = layout_node(ch[1], false);
                    return radical(inner, Some(idx));
                }
            }
            if tag == "mphantom" {
                let inner = layout_mrow(&element_children(node)).normalize();
                let w = inner.width();
                let h = inner.rows.len();
                return MBox { rows: vec![vec![Cell::blank(); w]; h], baseline: inner.baseline };
            }
            let mut kids = Vec::new();
            for c in element_children(node) {
                let n = c.tag_name().name();
                if matches!(n, "annotation" | "annotation-xml") {
                    continue;
                }
                kids.push(c);
            }
            if kids.len() == 1 && kids[0].tag_name().name() == "semantics" {
                return layout_node(kids[0], false);
            }
            layout_mrow(&kids)
        }
        "semantics" => {
            for c in element_children(node) {
                if c.tag_name().name() != "annotation" && c.tag_name().name() != "annotation-xml" {
                    return layout_node(c, false);
                }
            }
            MBox::empty()
        }
        "mi" => {
            let t = node_text(node);
            let normal = node.attribute("mathvariant").map(|v| v == "normal").unwrap_or(false);
            let italic = !normal && t.chars().count() == 1 && t.chars().all(|c| c.is_alphabetic());
            MBox::text(&t, italic)
        }
        "mn" => MBox::text(&node_text(node), false),
        "mtext" | "ms" => MBox::text(&node_text(node), false),
        "mo" => {
            let t = node_text(node);
            let t = t.replace('\u{2061}', "").replace('\u{2062}', "").replace('\u{2063}', "").replace('\u{2064}', "");
            if t.is_empty() {
                return MBox::empty();
            }
            if is_binary_or_relation(&t) {
                MBox::text(&format!(" {} ", t), false)
            } else if t == "," || t == ";" {
                MBox::text(&format!("{} ", t), false)
            } else {
                MBox::text(&t, false)
            }
        }
        "mspace" => {
            let w = node.attribute("width").and_then(|s| s.strip_suffix("em")).and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.2);
            let n = (w * 2.0).ceil().max(1.0) as usize;
            MBox::text(&" ".repeat(n), false)
        }
        "mfrac" => {
            let ch = element_children(node);
            if ch.len() >= 2 {
                let bar = node.attribute("linethickness").map(|v| v != "0" && v != "0px" && v != "0em").unwrap_or(true);
                frac(layout_node(ch[0], false), layout_node(ch[1], false), bar)
            } else {
                MBox::empty()
            }
        }
        "msup" | "msub" | "msubsup" => {
            let ch = element_children(node);
            if ch.is_empty() {
                return MBox::empty();
            }
            let base = layout_node(ch[0], false);
            match tag {
                "msup" if ch.len() >= 2 => scripts(base, Some(layout_node(ch[1], false)), None),
                "msub" if ch.len() >= 2 => scripts(base, None, Some(layout_node(ch[1], false))),
                "msubsup" if ch.len() >= 3 => scripts(base, Some(layout_node(ch[1], false)), Some(layout_node(ch[2], false))),
                _ => base,
            }
        }
        "munder" | "mover" | "munderover" => {
            let ch = element_children(node);
            if ch.is_empty() {
                return MBox::empty();
            }
            let base = layout_node(ch[0], false);
            match tag {
                "munder" if ch.len() >= 2 => stack_under_over(base, Some(layout_node(ch[1], false)), None),
                "mover" if ch.len() >= 2 => stack_under_over(base, None, Some(layout_node(ch[1], false))),
                "munderover" if ch.len() >= 3 => stack_under_over(base, Some(layout_node(ch[1], false)), Some(layout_node(ch[2], false))),
                _ => base,
            }
        }
        "mtable" => layout_mtable(node),
        _ => {
            // Unknown wrapper: lay out children if any, otherwise its text.
            let kids = element_children(node);
            if kids.is_empty() {
                let t = node_text(node);
                if t.is_empty() { MBox::empty() } else { MBox::text(&t, false) }
            } else {
                layout_mrow(&kids)
            }
        }
    }
}

fn radical(inner: MBox, index: Option<MBox>) -> MBox {
    let inner = inner.normalize();
    let h = inner.rows.len();
    let prefix = index.map(|i| i.normalize()).unwrap_or_else(MBox::empty);
    let has_index = !prefix.rows.is_empty() && prefix.width() > 0;
    let iw = if has_index { prefix.width() } else { 0 };
    if h == 1 {
        let mut boxes = Vec::new();
        if has_index {
            let p = prefix.normalize();
            boxes.push(MBox { rows: p.rows, baseline: 0 });
        }
        boxes.push(MBox::text("√", false));
        boxes.push(inner);
        return concat(boxes);
    }
    let w = inner.width();
    let mut rows = Vec::new();
    // Overline with radical hook.
    let mut top = Vec::new();
    if has_index {
        top.extend(std::iter::repeat(Cell::blank()).take(iw));
    }
    top.extend(cells_of("√", false));
    top.extend(std::iter::repeat(Cell { text: "─".into(), italic: false }).take(w));
    rows.push(top);
    for row in inner.rows {
        let mut r = Vec::new();
        if has_index {
            r.extend(std::iter::repeat(Cell::blank()).take(iw));
        }
        r.extend(cells_of(" ", false));
        r.extend(row);
        rows.push(r);
    }
    // Centre the index next to the hook.
    if has_index {
        let p = prefix.normalize();
        for (i, prow) in p.rows.iter().enumerate() {
            let target = rows.len() - p.rows.len() - 1 + i;
            for (j, c) in prow.iter().enumerate() {
                if target < rows.len() && j < iw {
                    rows[target][j] = c.clone();
                }
            }
        }
    }
    let hh = rows.len();
    MBox { rows, baseline: 1 + inner.baseline.min(hh.saturating_sub(2)) }.normalize()
}

fn to_lines(b: &MBox) -> Vec<Line> {
    let b = b.clone().normalize();
    let mut lines = Vec::with_capacity(b.rows.len());
    for row in &b.rows {
        let mut spans: Vec<Span> = Vec::new();
        let mut cur_text = String::new();
        let mut cur_italic = false;
        let mut started = false;
        for cell in row {
            if cell.text.is_empty() {
                continue;
            }
            if !started {
                started = true;
                cur_italic = cell.italic;
            } else if cell.italic != cur_italic {
                if !cur_text.is_empty() {
                    let st = if cur_italic { Style::new().italic() } else { Style::new() };
                    spans.push(Span::new(std::mem::take(&mut cur_text), st));
                }
                cur_italic = cell.italic;
            }
            cur_text.push_str(&cell.text);
        }
        while cur_text.ends_with(' ') {
            cur_text.pop();
        }
        if !cur_text.is_empty() {
            let st = if cur_italic { Style::new().italic() } else { Style::new() };
            spans.push(Span::new(cur_text, st));
        }
        // Trim trailing all-blank spans.
        while spans.last().map(|s| s.text.trim().is_empty()).unwrap_or(false) {
            spans.pop();
        }
        let has_content = spans.iter().any(|s| !s.text.trim().is_empty());
        if has_content {
            lines.push(Line::new(0, spans));
        } else {
            lines.push(Line::empty());
        }
    }
    while lines.len() > 1 && lines.last().map(|l| l.spans.is_empty()).unwrap_or(false) {
        lines.pop();
    }
    lines
}

/// Render a LaTeX math expression for the terminal using KaTeX.
pub fn render_math(tex: &str, display: bool, _max_width: usize) -> Result<Vec<Line>, String> {
    let tex = tex.trim();
    if tex.is_empty() {
        return Err("empty math expression".into());
    }
    let ctx = KatexContext::default();
    let mut settings = Settings::default();
    settings.output = OutputFormat::Mathml;
    settings.display_mode = display;
    settings.throw_on_error = true;
    let mathml = katex::render_to_string(&ctx, tex, &settings).map_err(|e| format!("KaTeX: {}", e))?;
    let doc = roxmltree::Document::parse(&mathml).map_err(|e| format!("KaTeX output: {}", e))?;
    let math = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "math")
        .ok_or_else(|| "KaTeX: no MathML output".to_string())?;
    let layout = layout_node(math, display);
    if std::env::var_os("NANOMD_DEBUG_MATH").is_some() { eprintln!("MATHML: {}\nLAYOUT: {:?}", mathml, layout); }
    let lines = to_lines(&layout);
    if lines.is_empty() {
        return Err("KaTeX: empty layout".into());
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(lines: &[Line]) -> String {
        lines
            .iter()
            .map(|l| l.spans.iter().map(|s| s.text.as_str()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn katex_validation_and_error() {
        assert!(render_math(r"\frac{", false, 80).is_err());
        assert!(render_math("   ", false, 80).is_err());
        assert!(render_math(r"\frac{1}{2}", true, 80).is_ok());
    }

    #[test]
    fn simple_expression_and_greek() {
        let lines = render_math(r"x^2 + y^2 = z^2", false, 80).unwrap();
        let t = text(&lines);
        assert!(t.contains('²'), "{}", t);
        assert!(t.contains('=') && t.contains('+'), "{}", t);
        let g = text(&render_math(r"\alpha + \beta = \pi", false, 80).unwrap());
        assert!(g.contains('α') && g.contains('β') && g.contains('π'), "{}", g);
    }

    #[test]
    fn fractions_stack_three_rows() {
        let lines = render_math(r"\frac{a}{b}", true, 80).unwrap();
        assert!(lines.len() >= 3, "{:?}", lines);
        let t = text(&lines);
        let rows: Vec<&str> = t.lines().collect();
        assert!(rows[0].contains('a'));
        assert!(rows[1].contains('─'));
        assert!(rows[2].contains('b'));
        let big = text(&render_math(r"\frac{-b \pm \sqrt{b^2 - 4ac}}{2a}", true, 80).unwrap());
        assert!(big.contains('√') && big.contains('±') && big.contains('─') && big.contains('−'), "{}", big);
    }

    #[test]
    fn sqrt_has_radical() {
        let t = text(&render_math(r"\sqrt{x}", false, 80).unwrap());
        assert!(t.contains('√') && t.contains('x'), "{}", t);
        let t = text(&render_math(r"\sqrt{\frac{a}{b}}", true, 80).unwrap());
        assert!(t.contains('√') && t.contains('─') && t.contains('a') && t.contains('b'), "{}", t);
    }

    #[test]
    fn sums_and_integrals() {
        let t = text(&render_math(r"\sum_{i=1}^{n} i = \frac{n(n+1)}{2}", true, 80).unwrap());
        assert!(t.contains('∑') && t.contains('=') && t.contains('─'), "{}", t);
        let t = text(&render_math(r"\int_0^1 x^2\,dx = \frac{1}{3}", true, 80).unwrap());
        assert!(t.contains('∫') && t.contains('─'), "{}", t);
    }

    #[test]
    fn matrix_has_rows_and_delimiters() {
        let lines = render_math(r"\begin{pmatrix}a & b\\ c & d\end{pmatrix}", true, 80).unwrap();
        let t = text(&lines);
        assert!(lines.len() >= 2, "{}", t);
        assert!(t.contains('a') && t.contains('b') && t.contains('c') && t.contains('d'), "{}", t);
        assert!(t.contains('⎛') || t.contains('(') || t.contains('⎜'), "{}", t);
    }

    #[test]
    fn accents_and_limits() {
        let t = text(&render_math(r"\hat{x} + \bar{y}", false, 80).unwrap());
        assert!(t.contains('x') && t.contains('y'), "{}", t);
        let t = text(&render_math(r"\lim_{x \to 0} \frac{\sin x}{x} = 1", true, 80).unwrap());
        assert!(t.contains("lim") && t.contains("sin") && t.contains('='), "{}", t);
    }
}
