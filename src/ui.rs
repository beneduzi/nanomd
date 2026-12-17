//! Cell-grid screen buffer and flicker-free crossterm renderer.

use std::io::{self, Write};

use crossterm::cursor::{Hide, MoveTo, Show};
use crossterm::queue;
use crossterm::style::{
    Attribute, Color as CtColor, Print, ResetColor, SetAttribute, SetBackgroundColor,
    SetForegroundColor,
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::preview::Line;
use crate::style::{Color, Style};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenCell {
    pub symbol: String,
    pub style: Style,
    /// True for the second half of a double-width grapheme.
    pub skip: bool,
}

impl Default for ScreenCell {
    fn default() -> Self {
        Self { symbol: " ".into(), style: Style::new(), skip: false }
    }
}

#[derive(Debug, Clone)]
pub struct Screen {
    pub width: u16,
    pub height: u16,
    pub cells: Vec<ScreenCell>,
    pub cursor: Option<(u16, u16)>,
    pub cursor_visible: bool,
}

impl Screen {
    pub fn new(width: u16, height: u16) -> Self {
        let n = (width as usize) * (height as usize);
        Self {
            width,
            height,
            cells: vec![ScreenCell::default(); n],
            cursor: None,
            cursor_visible: true,
        }
    }

    pub fn resize(&mut self, width: u16, height: u16) {
        if self.width == width && self.height == height {
            return;
        }
        *self = Screen::new(width, height);
    }

    pub fn clear(&mut self) {
        for c in self.cells.iter_mut() {
            *c = ScreenCell::default();
        }
        self.cursor = None;
        self.cursor_visible = true;
    }

    fn idx(&self, x: u16, y: u16) -> Option<usize> {
        if x >= self.width || y >= self.height {
            None
        } else {
            Some(y as usize * self.width as usize + x as usize)
        }
    }

    /// Clear any wide-grapheme halves overlapping cell `(x, y)`.
    fn break_wide_at(&mut self, x: u16, y: u16) {
        let w = self.width;
        if let Some(i) = self.idx(x, y) {
            if self.cells[i].skip && x > 0 {
                self.cells[i - 1].symbol = " ".into();
                self.cells[i - 1].skip = false;
                self.cells[i].skip = false;
            }
            if !self.cells[i].skip {
                let is_wide = x + 1 < w && self.cells[i + 1].skip;
                if is_wide {
                    self.cells[i + 1].skip = false;
                    self.cells[i + 1].symbol = " ".into();
                }
            }
        }
    }

    pub fn set(&mut self, x: u16, y: u16, symbol: &str, style: Style) {
        let Some(i) = self.idx(x, y) else { return };
        self.break_wide_at(x, y);
        self.cells[i] = ScreenCell { symbol: symbol.to_string(), style, skip: false };
        if y > 0 {
            // If the cell directly above was wide... not affected horizontally.
        }
    }

    pub fn fill(&mut self, x: u16, y: u16, w: u16, h: u16, style: Style, symbol: &str) {
        for yy in y..y.saturating_add(h).min(self.height) {
            for xx in x..x.saturating_add(w).min(self.width) {
                if let Some(i) = self.idx(xx, yy) {
                    self.cells[i] = ScreenCell { symbol: symbol.to_string(), style, skip: false };
                }
            }
        }
    }

    pub fn fill_row(&mut self, y: u16, style: Style) {
        self.fill(0, y, self.width, 1, style, " ");
    }

    /// Draw text starting at `(x, y)`, clipping at `max_x`. Returns the next x.
    pub fn put_str(&mut self, x: u16, y: u16, text: &str, style: Style, max_x: u16) -> u16 {
        let limit = max_x.min(self.width);
        let mut cx = x;
        if y >= self.height {
            return x;
        }
        let mut col = 0usize; // for tab expansion relative to start x
        for g in text.graphemes(true) {
            if cx >= limit {
                break;
            }
            if g == "\n" {
                break;
            }
            if g == "\t" {
                let spaces = 8 - (col % 8);
                for _ in 0..spaces {
                    if cx >= limit {
                        break;
                    }
                    self.set(cx, y, " ", style);
                    cx += 1;
                    col += 1;
                }
                continue;
            }
            let gw = UnicodeWidthStr::width(g);
            let ch = g.chars().next().unwrap();
            if ch.is_control() {
                if cx + 2 <= limit {
                    let vis = if (ch as u32) < 32 { ((ch as u8) + 64) as char } else { '?' };
                    self.set(cx, y, "^", style);
                    self.set(cx + 1, y, &vis.to_string(), style);
                    cx += 2;
                    col += 2;
                }
                continue;
            }
            if gw == 0 {
                if cx > x {
                    if let Some(i) = self.idx(cx - 1, y) {
                        self.cells[i].symbol.push_str(g);
                    }
                }
                continue;
            }
            if gw == 1 {
                self.set(cx, y, g, style);
                cx += 1;
                col += 1;
            } else if gw == 2 {
                if cx + 2 > limit {
                    break;
                }
                self.set(cx, y, g, style);
                if let Some(i) = self.idx(cx + 1, y) {
                    if let Some(prev) = self.idx(cx, y) {
                        self.cells[prev] = ScreenCell { symbol: g.to_string(), style, skip: false };
                    }
                    self.cells[i] = ScreenCell { symbol: String::new(), style, skip: true };
                }
                cx += 2;
                col += 2;
            } else {
                // Unusual width: render best-effort in one cell.
                self.set(cx, y, g, style);
                cx += 1;
                col += 1;
            }
        }
        cx
    }

    pub fn put_right(&mut self, y: u16, text: &str, style: Style) -> u16 {
        let w = UnicodeWidthStr::width(text) as u16;
        let x = self.width.saturating_sub(w);
        self.put_str(x, y, text, style, self.width)
    }

    pub fn put_str_clipped(&mut self, x: u16, y: u16, text: &str, style: Style, max_width: u16) -> u16 {
        self.put_str(x, y, text, style, x.saturating_add(max_width).min(self.width))
    }

    pub fn put_line(&mut self, x: u16, y: u16, line: &Line, max_x: u16) -> u16 {
        let mut cx = self.put_str(x, y, &" ".repeat(line.indent), Style::new(), max_x);
        for s in &line.spans {
            if cx >= max_x {
                break;
            }
            cx = self.put_str(cx, y, &s.text, s.style, max_x);
        }
        cx
    }

    pub fn set_cursor(&mut self, x: u16, y: u16) {
        if x < self.width && y < self.height {
            self.cursor = Some((x, y));
            self.cursor_visible = true;
        }
    }

    pub fn hide_cursor(&mut self) {
        self.cursor = None;
        self.cursor_visible = false;
    }

    pub fn cell(&self, x: u16, y: u16) -> &ScreenCell {
        let i = self.idx(x, y).expect("cell coordinates out of bounds");
        &self.cells[i]
    }

    pub fn char_at(&self, x: u16, y: u16) -> &str {
        match self.idx(x, y) {
            Some(i) => &self.cells[i].symbol,
            None => " ",
        }
    }
}

pub fn crossterm_color(c: Color) -> CtColor {
    match c {
        Color::Default => CtColor::Reset,
        Color::Ansi(n) => match n {
            0 => CtColor::Black,
            1 => CtColor::DarkRed,
            2 => CtColor::DarkGreen,
            3 => CtColor::DarkYellow,
            4 => CtColor::DarkBlue,
            5 => CtColor::DarkMagenta,
            6 => CtColor::DarkCyan,
            7 => CtColor::Grey,
            8 => CtColor::DarkGrey,
            9 => CtColor::Red,
            10 => CtColor::Green,
            11 => CtColor::Yellow,
            12 => CtColor::Blue,
            13 => CtColor::Magenta,
            14 => CtColor::Cyan,
            15 => CtColor::White,
            other => CtColor::AnsiValue(other),
        },
        Color::Indexed(n) => CtColor::AnsiValue(n),
        Color::Rgb(r, g, b) => CtColor::Rgb { r, g, b },
    }
}

fn queue_style<W: Write>(out: &mut W, style: Style) -> io::Result<()> {
    queue!(out, SetAttribute(Attribute::Reset))?;
    if let Some(fg) = style.fg {
        if fg != Color::Default {
            queue!(out, SetForegroundColor(crossterm_color(fg)))?;
        }
    }
    if let Some(bg) = style.bg {
        if bg != Color::Default {
            queue!(out, SetBackgroundColor(crossterm_color(bg)))?;
        }
    }
    if style.bold {
        queue!(out, SetAttribute(Attribute::Bold))?;
    }
    if style.italic {
        queue!(out, SetAttribute(Attribute::Italic))?;
    }
    if style.underline {
        queue!(out, SetAttribute(Attribute::Underlined))?;
    }
    if style.reverse {
        queue!(out, SetAttribute(Attribute::Reverse))?;
    }
    if style.dim {
        queue!(out, SetAttribute(Attribute::Dim))?;
    }
    if style.strikethrough {
        queue!(out, SetAttribute(Attribute::CrossedOut))?;
    }
    Ok(())
}

/// Flicker-free row-diff terminal renderer.
pub struct Renderer {
    prev: Vec<ScreenCell>,
    prev_w: u16,
    prev_h: u16,
    started: bool,
}

impl Default for Renderer {
    fn default() -> Self {
        Self::new()
    }
}

impl Renderer {
    pub fn new() -> Self {
        Self { prev: Vec::new(), prev_w: 0, prev_h: 0, started: false }
    }

    pub fn invalidate(&mut self) {
        self.prev.clear();
        self.prev_w = 0;
        self.prev_h = 0;
        self.started = false;
    }

    pub fn draw<W: Write>(&mut self, out: &mut W, screen: &Screen) -> io::Result<()> {
        if !self.started || self.prev_w != screen.width || self.prev_h != screen.height {
            queue!(out, crossterm::terminal::Clear(crossterm::terminal::ClearType::All))?;
            self.prev = vec![ScreenCell::default(); (screen.width as usize) * (screen.height as usize)];
            self.prev_w = screen.width;
            self.prev_h = screen.height;
            self.started = true;
        }
        let w = screen.width as usize;
        for y in 0..screen.height {
            let row = &screen.cells[y as usize * w..(y as usize + 1) * w];
            let prev_row = &self.prev[y as usize * w..(y as usize + 1) * w];
            if row == prev_row {
                continue;
            }
            queue!(out, MoveTo(0, y))?;
            let mut cur_style: Option<Style> = None;
            for (x, cell) in row.iter().enumerate() {
                if cell.skip {
                    continue;
                }
                if cur_style != Some(cell.style) {
                    queue_style(out, cell.style)?;
                    cur_style = Some(cell.style);
                }
                // Pad spaces for reset cells (should be already spaces).
                let sym = if cell.symbol.is_empty() { " " } else { cell.symbol.as_str() };
                queue!(out, Print(sym))?;
                let _ = x;
            }
            queue!(out, ResetColor, SetAttribute(Attribute::Reset))?;
            self.prev[y as usize * w..(y as usize + 1) * w].clone_from_slice(row);
        }
        match screen.cursor {
            Some((x, y)) if screen.cursor_visible => {
                queue!(out, MoveTo(x.min(screen.width.saturating_sub(1)), y.min(screen.height.saturating_sub(1))), Show)?;
            }
            _ => {
                queue!(out, Hide)?;
            }
        }
        out.flush()
    }
}

/// Width of a string in terminal cells, treating control characters safely.
pub fn display_width(s: &str) -> usize {
    s.graphemes(true)
        .map(|g| {
            let c = g.chars().next().unwrap_or(' ');
            if c == '\t' {
                1
            } else if c.is_control() {
                2
            } else {
                UnicodeWidthStr::width(g)
            }
        })
        .sum()
}

/// Truncate/pad `s` to exactly `width` display columns.
pub fn fit_width(s: &str, width: usize) -> String {
    let mut out = String::new();
    let mut w = 0usize;
    for g in s.graphemes(true) {
        let gw = UnicodeWidthStr::width(g);
        if w + gw > width {
            break;
        }
        out.push_str(g);
        w += gw;
    }
    while w < width {
        out.push(' ');
        w += 1;
    }
    out
}

#[allow(dead_code)]
fn _char_width(c: char) -> usize {
    UnicodeWidthChar::width(c).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn put_str_and_wide_chars() {
        let mut s = Screen::new(10, 2);
        let x = s.put_str(0, 0, "a你b", Style::new().bold(), 10);
        assert_eq!(x, 4);
        assert_eq!(s.cell(0, 0).symbol, "a");
        assert_eq!(s.cell(1, 0).symbol, "你");
        assert!(s.cell(2, 0).skip);
        assert_eq!(s.cell(3, 0).symbol, "b");
    }

    #[test]
    fn overwriting_wide_char_halves_is_safe() {
        let mut s = Screen::new(6, 1);
        s.put_str(0, 0, "你好", Style::new(), 6);
        s.put_str(1, 0, "x", Style::new(), 6);
        assert_eq!(s.cell(0, 0).symbol, " ");
        assert_eq!(s.cell(1, 0).symbol, "x");
        assert_eq!(s.cell(2, 0).symbol, "好");
        assert!(s.cell(3, 0).skip);
        s.put_str(2, 0, "y", Style::new(), 6);
        assert_eq!(s.cell(2, 0).symbol, "y");
        assert!(!s.cell(3, 0).skip);
    }

    #[test]
    fn clipping_and_fill() {
        let mut s = Screen::new(5, 2);
        let x = s.put_str(2, 0, "abcdef", Style::new(), 5);
        assert_eq!(x, 5);
        s.fill_row(1, Style::new().reverse());
        assert!(s.cells.iter().skip(5).all(|c| c.style.reverse));
    }

    #[test]
    fn line_painting_with_indent_and_spans() {
        let mut s = Screen::new(20, 1);
        let line = Line::new(2, vec![
            crate::preview::Span::new("ab", Style::new().bold()),
            crate::preview::Span::new("cd", Style::new().fg(Color::Ansi(2))),
        ]);
        let x = s.put_line(0, 0, &line, 20);
        assert_eq!(x, 6);
        assert_eq!(s.cell(0, 0).symbol, " ");
        assert_eq!(s.cell(2, 0).symbol, "a");
        assert_eq!(s.cell(4, 0).style.fg, Some(Color::Ansi(2)));
    }

    #[test]
    fn helper_widths() {
        assert_eq!(fit_width("abc", 5), "abc  ");
        assert_eq!(fit_width("abcdef", 4), "abcd");
        assert_eq!(display_width("你a"), 3);
    }
}
