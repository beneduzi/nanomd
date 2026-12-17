//! Pure editing model: lines, cursor, marks, cutbuffer, undo, motions, search.

use regex::Regex;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Pos {
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileFormat {
    Unix,
    Dos,
    Mac,
}

#[derive(Debug, Clone)]
pub struct EditOpts {
    pub autoindent: bool,
    pub tabstospaces: bool,
    pub tabsize: usize,
    pub cutfromcursor: bool,
    pub zap: bool,
    pub nonewlines: bool,
    pub wordbounds: bool,
    pub wordchars: String,
    pub afterends: bool,
    pub smarthome: bool,
    pub bookstyle: bool,
    pub trimblanks: bool,
    pub fill: i32,
    pub quotestr: String,
    pub atblanks: bool,
}

impl Default for EditOpts {
    fn default() -> Self {
        Self {
            autoindent: false,
            tabstospaces: false,
            tabsize: 8,
            cutfromcursor: false,
            zap: false,
            nonewlines: false,
            wordbounds: false,
            wordchars: String::new(),
            afterends: false,
            smarthome: false,
            bookstyle: false,
            trimblanks: false,
            fill: -8,
            quotestr: "^([ \t]*([!#%:;>|}]|//))+".to_string(),
            atblanks: false,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CutBuffer {
    pub lines: Vec<String>,
}

impl CutBuffer {
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
    pub fn text(&self) -> String {
        self.lines.join("\n")
    }
    pub fn clear(&mut self) {
        self.lines.clear();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CutOutcome {
    Cut,
    Nothing,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WordCount {
    pub lines: usize,
    pub words: usize,
    pub chars: usize,
}

#[derive(Debug, Clone)]
struct Snapshot {
    lines: Vec<String>,
    cursor: Pos,
    wanted_col: Option<usize>,
    mark: Option<Pos>,
    anchors: Vec<bool>,
    modified: bool,
}

#[derive(Debug, Clone)]
pub struct Document {
    pub lines: Vec<String>,
    pub cursor: Pos,
    pub wanted_col: Option<usize>,
    pub mark: Option<Pos>,
    pub anchors: Vec<bool>,
    pub filename: std::path::PathBuf,
    pub modified: bool,
    pub format: FileFormat,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    cut_cont: bool,
}

const UNDO_LIMIT: usize = 200;

fn is_word_char(c: char, opts: &EditOpts) -> bool {
    c.is_alphanumeric() || c == '_' || opts.wordchars.contains(c)
}

impl Document {
    pub fn new(filename: std::path::PathBuf) -> Self {
        Self {
            lines: vec![String::new()],
            cursor: Pos::default(),
            wanted_col: None,
            mark: None,
            anchors: vec![false],
            filename,
            modified: false,
            format: FileFormat::Unix,
            undo: Vec::new(),
            redo: Vec::new(),
            cut_cont: false,
        }
    }

    pub fn from_content(content: &[u8], filename: std::path::PathBuf, noconvert: bool, default_format: FileFormat) -> Self {
        let raw = String::from_utf8_lossy(content).into_owned();
        let (text, format) = if noconvert {
            (raw, default_format)
        } else if raw.contains("\r\n") {
            (raw.replace("\r\n", "\n"), FileFormat::Dos)
        } else if raw.contains('\r') {
            (raw.replace('\r', "\n"), FileFormat::Mac)
        } else {
            (raw, default_format)
        };
        let lines: Vec<String> = text.split('\n').map(|s| s.to_string()).collect();
        let lines = if lines.is_empty() { vec![String::new()] } else { lines };
        let anchors = vec![false; lines.len()];
        Self {
            lines,
            cursor: Pos::default(),
            wanted_col: None,
            mark: None,
            anchors,
            filename,
            modified: false,
            format,
            undo: Vec::new(),
            redo: Vec::new(),
            cut_cont: false,
        }
    }

    pub fn render_bytes(&self) -> Vec<u8> {
        let joined = self.lines.join("\n");
        let out = match self.format {
            FileFormat::Unix => joined,
            FileFormat::Dos => joined.replace('\n', "\r\n"),
            FileFormat::Mac => joined.replace('\n', "\r"),
        };
        out.into_bytes()
    }

    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    pub fn is_magic_line(&self, line: usize) -> bool {
        line + 1 == self.lines.len() && self.lines.len() > 1 && self.lines[line].is_empty()
    }

    fn sync_anchors(&mut self) {
        self.anchors.resize(self.lines.len(), false);
    }

    pub fn clamp_cursor(&mut self) {
        if self.lines.is_empty() {
            self.lines.push(String::new());
        }
        if self.cursor.line >= self.lines.len() {
            self.cursor.line = self.lines.len() - 1;
        }
        let len = self.lines[self.cursor.line].len();
        if self.cursor.col > len {
            self.cursor.col = len;
        }
        while self.cursor.col > 0 && !self.lines[self.cursor.line].is_char_boundary(self.cursor.col) {
            self.cursor.col -= 1;
        }
        if let Some(m) = self.mark {
            let mut m = m;
            if m.line >= self.lines.len() {
                m.line = self.lines.len() - 1;
            }
            let len = self.lines[m.line].len();
            if m.col > len {
                m.col = len;
            }
            while m.col > 0 && !self.lines[m.line].is_char_boundary(m.col) {
                m.col -= 1;
            }
            self.mark = Some(m);
        }
        self.sync_anchors();
    }

    pub fn set_cursor(&mut self, pos: Pos) {
        self.cursor = pos;
        self.wanted_col = None;
        self.clamp_cursor();
    }

    pub fn cursor_char_col(&self) -> usize {
        self.lines[self.cursor.line][..self.cursor.col.min(self.lines[self.cursor.line].len())].chars().count()
    }

    fn display_col_at(&self, line: &str, byte_col: usize, opts: &EditOpts) -> usize {
        let tabsize = opts.tabsize.max(1);
        let mut col = 0usize;
        for (idx, ch) in line.char_indices() {
            if idx >= byte_col {
                break;
            }
            if ch == '\t' {
                col += tabsize - (col % tabsize);
            } else {
                col += unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0).max(1);
            }
        }
        col
    }

    pub fn cursor_display_col(&self, opts: &EditOpts) -> usize {
        self.display_col_at(&self.lines[self.cursor.line], self.cursor.col, opts)
    }

    /// Byte column on `line` corresponding to a 0-based display column.
    pub fn col_for_display(&self, line: usize, target: usize, opts: &EditOpts) -> usize {
        let l = self.lines.get(line).map(|s| s.as_str()).unwrap_or("");
        self.byte_col_for_display(l, target, opts)
    }

    /// Place the cursor with a 1-based line and 0-based display column.
    pub fn set_cursor_display(&mut self, line: usize, col0: usize, opts: &EditOpts) {
        let line = line.min(self.lines.len().saturating_sub(1));
        let col = self.byte_col_for_display(&self.lines[line], col0, opts);
        self.cursor = Pos { line, col };
        self.wanted_col = None;
        self.clamp_cursor();
    }

    /// Number of characters that join-based position accounting gives for the
    /// cursor (used by nano's constantshow status display).
    pub fn cursor_char_offset(&self) -> usize {
        let before: usize = self.lines.iter().take(self.cursor.line).map(|l| l.chars().count() + 1).sum();
        before + self.cursor_char_col()
    }

    pub fn total_chars(&self) -> usize {
        self.text().chars().count()
    }

    fn byte_col_for_display(&self, line: &str, target: usize, opts: &EditOpts) -> usize {
        let tabsize = opts.tabsize.max(1);
        let mut col = 0usize;
        let mut last_ok = 0usize;
        for (idx, ch) in line.char_indices() {
            let w = if ch == '\t' { tabsize - (col % tabsize) } else { unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0).max(1) };
            if col + w > target {
                return idx;
            }
            col += w;
            last_ok = idx + ch.len_utf8();
        }
        let _ = last_ok;
        line.len()
    }

    pub fn resolve_line(&self, line: isize) -> usize {
        let n = self.lines.len() as isize;
        let idx = if line > 0 {
            line - 1
        } else if line < 0 {
            n + line
        } else {
            0
        };
        idx.clamp(0, (n - 1).max(0)) as usize
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            lines: self.lines.clone(),
            cursor: self.cursor,
            wanted_col: self.wanted_col,
            mark: self.mark,
            anchors: self.anchors.clone(),
            modified: self.modified,
        }
    }

    fn push_undo(&mut self) {
        self.undo.push(self.snapshot());
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.cut_cont = false;
    }

    pub fn break_cut_sequence(&mut self) {
        self.cut_cont = false;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo.pop() else { return false };
        let cur = self.snapshot();
        self.redo.push(cur);
        self.lines = prev.lines;
        self.cursor = prev.cursor;
        self.wanted_col = prev.wanted_col;
        self.mark = prev.mark;
        self.anchors = prev.anchors;
        self.modified = prev.modified;
        self.cut_cont = false;
        self.clamp_cursor();
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else { return false };
        let cur = self.snapshot();
        self.undo.push(cur);
        self.lines = next.lines;
        self.cursor = next.cursor;
        self.wanted_col = next.wanted_col;
        self.mark = next.mark;
        self.anchors = next.anchors;
        self.modified = next.modified;
        self.cut_cont = false;
        self.clamp_cursor();
        true
    }

    // ---------- selection ----------

    pub fn toggle_mark(&mut self) {
        if self.mark.is_some() {
            self.mark = None;
        } else {
            self.mark = Some(self.cursor);
        }
    }

    pub fn clear_mark(&mut self) {
        self.mark = None;
    }

    pub fn selected_range(&self) -> Option<(Pos, Pos)> {
        let m = self.mark?;
        if m == self.cursor {
            return None;
        }
        if m < self.cursor {
            Some((m, self.cursor))
        } else {
            Some((self.cursor, m))
        }
    }

    fn slice_range(&self, a: Pos, b: Pos) -> String {
        if a >= b {
            return String::new();
        }
        if a.line == b.line {
            let line = &self.lines[a.line];
            let (x, y) = (a.col.min(line.len()), b.col.min(line.len()));
            return line.get(x..y).unwrap_or("").to_string();
        }
        let mut out = String::new();
        out.push_str(self.lines[a.line].get(a.col..).unwrap_or(""));
        for line in self.lines.iter().take(b.line).skip(a.line + 1) {
            out.push('\n');
            out.push_str(line);
        }
        out.push('\n');
        out.push_str(self.lines[b.line].get(..b.col.min(self.lines[b.line].len())).unwrap_or(""));
        out
    }

    pub fn selected_text(&self) -> Option<String> {
        let (a, b) = self.selected_range()?;
        Some(self.slice_range(a, b))
    }

    fn delete_range_raw(&mut self, a: Pos, b: Pos) {
        if a >= b {
            self.cursor = a;
            return;
        }
        if a.line == b.line {
            let line = &mut self.lines[a.line];
            let x = a.col.min(line.len());
            let y = b.col.min(line.len());
            if x <= y && line.is_char_boundary(x) && line.is_char_boundary(y) {
                line.replace_range(x..y, "");
            }
        } else {
            let prefix = self.lines[a.line][..a.col.min(self.lines[a.line].len())].to_string();
            let suffix = self.lines[b.line][b.col.min(self.lines[b.line].len())..].to_string();
            self.lines[a.line] = format!("{}{}", prefix, suffix);
            let remove_to = b.line.min(self.lines.len() - 1);
            if a.line + 1 <= remove_to {
                self.lines.drain(a.line + 1..=remove_to);
                if self.anchors.len() > a.line + 1 {
                    let end = (remove_to + 1).min(self.anchors.len());
                    self.anchors.drain(a.line + 1..end);
                }
            }
        }
        self.cursor = a;
        self.wanted_col = None;
        self.sync_anchors();
    }

    pub fn delete_selection(&mut self) -> bool {
        let Some((a, b)) = self.selected_range() else {
            self.mark = None;
            return false;
        };
        self.push_undo();
        self.delete_range_raw(a, b);
        self.mark = None;
        self.modified = true;
        self.cut_cont = false;
        self.sync_anchors();
        true
    }

    fn replace_selection_if_any(&mut self) -> bool {
        if let Some((a, b)) = self.selected_range() {
            self.delete_range_raw(a, b);
            self.mark = None;
            true
        } else {
            if self.mark.is_some() {
                self.mark = None;
            }
            false
        }
    }

    fn insert_text_raw(&mut self, text: &str) {
        let line_idx = self.cursor.line.min(self.lines.len() - 1);
        let col = self.cursor.col.min(self.lines[line_idx].len());
        let parts: Vec<&str> = text.split('\n').collect();
        let head = self.lines[line_idx][..col].to_string();
        let tail = self.lines[line_idx][col..].to_string();
        if parts.len() == 1 {
            self.lines[line_idx] = format!("{}{}{}", head, parts[0], tail);
            self.cursor = Pos { line: line_idx, col: col + parts[0].len() };
        } else {
            self.lines[line_idx] = format!("{}{}", head, parts[0]);
            let mut at = line_idx + 1;
            for mid in &parts[1..parts.len() - 1] {
                self.lines.insert(at, (*mid).to_string());
                self.anchors.insert(at.min(self.anchors.len()), false);
                at += 1;
            }
            let last = parts[parts.len() - 1];
            self.lines.insert(at, format!("{}{}", last, tail));
            self.anchors.insert(at.min(self.anchors.len()), false);
            self.cursor = Pos { line: at, col: last.len() };
        }
        self.wanted_col = None;
        self.sync_anchors();
    }

    // ---------- editing ----------

    pub fn insert_text(&mut self, text: &str, _opts: &EditOpts) {
        if text.is_empty() {
            return;
        }
        self.push_undo();
        self.replace_selection_if_any();
        self.insert_text_raw(text);
        self.modified = true;
        self.cut_cont = false;
    }

    fn leading_ws(s: &str) -> String {
        s.chars().take_while(|c| *c == ' ' || *c == '\t').collect()
    }

    pub fn do_enter(&mut self, opts: &EditOpts) {
        self.push_undo();
        self.replace_selection_if_any();
        let mut indent = String::new();
        if opts.autoindent {
            let cur = &self.lines[self.cursor.line];
            if opts.bookstyle && cur.trim().is_empty() && self.cursor.line + 1 < self.lines.len() {
                indent = Self::leading_ws(&self.lines[self.cursor.line + 1]);
            } else {
                indent = Self::leading_ws(cur);
            }
        }
        let text = format!("\n{}", indent);
        self.insert_text_raw(&text);
        self.modified = true;
        self.cut_cont = false;
    }

    pub fn do_backspace(&mut self, opts: &EditOpts) {
        if self.selected_range().is_some() {
            self.delete_selection();
            return;
        }
        if self.mark.is_some() {
            self.mark = None;
        }
        let line = self.cursor.line;
        let col = self.cursor.col;
        if col > 0 {
            let prev = self.lines[line][..col].char_indices().next_back().map(|(i, _)| i).unwrap_or(0);
            self.push_undo();
            self.lines[line].replace_range(prev..col, "");
            self.cursor.col = prev;
            self.wanted_col = None;
            self.modified = true;
            self.mark = None;
            self.cut_cont = false;
        } else if line > 0 {
            if self.is_magic_line(line) && !self.lines[line - 1].is_empty() && !opts.nonewlines {
                return;
            }
            self.push_undo();
            let joined = self.lines.remove(line);
            self.anchors.remove(line.min(self.anchors.len().saturating_sub(1)));
            let prev_len = self.lines[line - 1].len();
            self.lines[line - 1].push_str(&joined);
            self.cursor = Pos { line: line - 1, col: prev_len };
            self.wanted_col = None;
            self.modified = true;
            self.mark = None;
            self.cut_cont = false;
            self.sync_anchors();
        }
    }

    pub fn do_delete(&mut self, opts: &EditOpts) {
        if self.selected_range().is_some() {
            self.delete_selection();
            return;
        }
        if self.mark.is_some() {
            self.mark = None;
        }
        let line = self.cursor.line;
        let col = self.cursor.col;
        let len = self.lines[line].len();
        if col < len {
            let next = self.lines[line][col..].char_indices().nth(1).map(|(i, _)| col + i).unwrap_or(len);
            self.push_undo();
            self.lines[line].replace_range(col..next, "");
            self.modified = true;
            self.cut_cont = false;
        } else if line + 1 < self.lines.len() {
            if self.is_magic_line(line + 1) && col != 0 && !opts.nonewlines {
                return;
            }
            self.push_undo();
            let tail = self.lines.remove(line + 1);
            self.anchors.remove((line + 1).min(self.anchors.len().saturating_sub(1)));
            self.lines[line].push_str(&tail);
            self.modified = true;
            self.cut_cont = false;
            self.sync_anchors();
        }
    }

    pub fn do_tab(&mut self, opts: &EditOpts) {
        if self.mark.is_some() {
            self.indent(opts);
            return;
        }
        self.push_undo();
        self.replace_selection_if_any();
        if opts.tabstospaces {
            let tabsize = opts.tabsize.max(1);
            let col = self.cursor_display_col(opts);
            let n = tabsize - (col % tabsize);
            let spaces = " ".repeat(n);
            self.insert_text_raw(&spaces);
        } else {
            self.insert_text_raw("\t");
        }
        self.modified = true;
        self.cut_cont = false;
    }

    pub fn chop_word_left(&mut self, opts: &EditOpts) {
        if self.selected_range().is_some() {
            self.delete_selection();
            return;
        }
        let orig = self.cursor;
        self.move_word_left(opts);
        let start = self.cursor;
        self.cursor = orig;
        if start == orig {
            return;
        }
        // Never join lines when chopping a word.
        let start = if start.line != orig.line { Pos { line: orig.line, col: 0 } } else { start };
        if start == orig {
            return;
        }
        self.push_undo();
        self.delete_range_raw(start, orig);
        self.mark = None;
        self.modified = true;
        self.cut_cont = false;
    }

    pub fn chop_word_right(&mut self, opts: &EditOpts) {
        if self.selected_range().is_some() {
            self.delete_selection();
            return;
        }
        let orig = self.cursor;
        self.move_word_right(opts);
        let end = self.cursor;
        self.cursor = orig;
        if end == orig {
            return;
        }
        let end = if end.line != orig.line { Pos { line: orig.line, col: self.lines[orig.line].len() } } else { end };
        if end == orig {
            return;
        }
        self.push_undo();
        self.delete_range_raw(orig, end);
        self.mark = None;
        self.modified = true;
        self.cut_cont = false;
    }

    fn append_to_cutbuffer(cb: &mut CutBuffer, addition: Vec<String>, append: bool) {
        if addition.is_empty() {
            return;
        }
        if append && !cb.lines.is_empty() {
            let first = &addition[0];
            if let Some(last) = cb.lines.last_mut() {
                last.push_str(first);
            }
            cb.lines.extend(addition.into_iter().skip(1));
        } else {
            cb.lines = addition;
        }
    }

    fn cuttable(&self, opts: &EditOpts) -> bool {
        if self.selected_range().is_some() {
            return true;
        }
        let line = &self.lines[self.cursor.line];
        let at_eol = self.cursor.col >= line.len();
        if opts.cutfromcursor {
            if !at_eol {
                return true;
            }
            return self.cursor.line + 1 < self.lines.len();
        }
        if self.cursor.line + 1 == self.lines.len() && line.is_empty() {
            return false;
        }
        true
    }

    pub fn cut(&mut self, cb: &mut CutBuffer, opts: &EditOpts) -> CutOutcome {
        if self.selected_range().is_some() {
            let (a, b) = self.selected_range().unwrap();
            let text = self.slice_range(a, b);
            self.push_undo();
            self.delete_range_raw(a, b);
            self.mark = None;
            cb.lines = text.split('\n').map(|s| s.to_string()).collect();
            self.modified = true;
            self.cut_cont = false;
            self.sync_anchors();
            return CutOutcome::Cut;
        }
        if self.mark.is_some() {
            self.mark = None;
            return CutOutcome::Nothing;
        }
        if !self.cuttable(opts) {
            return CutOutcome::Nothing;
        }
        let line_idx = self.cursor.line;
        let col = self.cursor.col;
        let append = self.cut_cont && !opts.cutfromcursor;
        let (addition, line_wise) = if opts.cutfromcursor {
            let line_len = self.lines[line_idx].len();
            if col < line_len {
                let tail = self.lines[line_idx][col..].to_string();
                self.push_undo();
                self.lines[line_idx].truncate(col);
                (vec![tail], false)
            } else {
                self.push_undo();
                let next = self.lines.remove(line_idx + 1);
                self.anchors.remove((line_idx + 1).min(self.anchors.len().saturating_sub(1)));
                self.lines[line_idx].push_str(&next);
                (vec![String::new(), String::new()], false)
            }
        } else if line_idx + 1 < self.lines.len() {
            self.push_undo();
            let taken = self.lines.remove(line_idx);
            self.anchors.remove(line_idx.min(self.anchors.len().saturating_sub(1)));
            (vec![taken, String::new()], true)
        } else {
            self.push_undo();
            let taken = std::mem::take(&mut self.lines[line_idx]);
            self.cursor.col = 0;
            (vec![taken], true)
        };
        Self::append_to_cutbuffer(cb, addition, append);
        self.cut_cont = line_wise;
        self.cursor.col = self.cursor.col.min(self.lines[line_idx.min(self.lines.len() - 1)].len());
        self.wanted_col = None;
        self.modified = true;
        self.mark = None;
        self.clamp_cursor();
        CutOutcome::Cut
    }

    pub fn copy(&mut self, cb: &mut CutBuffer, opts: &EditOpts) -> CutOutcome {
        if self.selected_range().is_some() {
            let (a, b) = self.selected_range().unwrap();
            let text = self.slice_range(a, b);
            cb.lines = text.split('\n').map(|s| s.to_string()).collect();
            self.mark = None;
            self.cut_cont = false;
            self.cursor = a;
            return CutOutcome::Cut;
        }
        if self.mark.is_some() {
            self.mark = None;
            return CutOutcome::Nothing;
        }
        let line_idx = self.cursor.line;
        let col = self.cursor.col;
        let line_len = self.lines[line_idx].len();
        let append = self.cut_cont;
        let (addition, line_wise) = if opts.cutfromcursor {
            if col < line_len {
                (vec![self.lines[line_idx][col..].to_string()], false)
            } else if line_idx + 1 < self.lines.len() {
                (vec![String::new(), String::new()], false)
            } else {
                return CutOutcome::Nothing;
            }
        } else if line_idx + 1 < self.lines.len() {
            (vec![self.lines[line_idx].clone(), String::new()], true)
        } else if !self.lines[line_idx].is_empty() {
            (vec![self.lines[line_idx].clone()], true)
        } else {
            return CutOutcome::Nothing;
        };
        Self::append_to_cutbuffer(cb, addition, append);
        self.cut_cont = line_wise;
        CutOutcome::Cut
    }

    pub fn paste(&mut self, cb: &CutBuffer, _opts: &EditOpts) -> Result<(), String> {
        if cb.is_empty() {
            return Err("Cutbuffer is empty".into());
        }
        self.push_undo();
        self.replace_selection_if_any();
        let text = cb.text();
        self.insert_text_raw(&text);
        self.mark = None;
        self.modified = true;
        self.cut_cont = false;
        Ok(())
    }

    pub fn cut_till_eof(&mut self, cb: &mut CutBuffer, _opts: &EditOpts) -> CutOutcome {
        let start = self.cursor;
        let end_line = self.lines.len() - 1;
        let end = Pos { line: end_line, col: self.lines[end_line].len() };
        if start >= end {
            return CutOutcome::Nothing;
        }
        let text = self.slice_range(start, end);
        self.push_undo();
        self.delete_range_raw(start, end);
        cb.lines = text.split('\n').map(|s| s.to_string()).collect();
        self.mark = None;
        self.modified = true;
        self.cut_cont = false;
        self.sync_anchors();
        CutOutcome::Cut
    }

    pub fn zap(&mut self, opts: &EditOpts) -> CutOutcome {
        if self.selected_range().is_some() {
            return if self.delete_selection() { CutOutcome::Cut } else { CutOutcome::Nothing };
        }
        if self.mark.is_some() {
            self.mark = None;
            return CutOutcome::Nothing;
        }
        if !self.cuttable(opts) {
            return CutOutcome::Nothing;
        }
        let line_idx = self.cursor.line;
        let col = self.cursor.col;
        self.push_undo();
        if opts.cutfromcursor {
            let line_len = self.lines[line_idx].len();
            if col < line_len {
                self.lines[line_idx].truncate(col);
            } else {
                let next = self.lines.remove(line_idx + 1);
                self.anchors.remove((line_idx + 1).min(self.anchors.len().saturating_sub(1)));
                self.lines[line_idx].push_str(&next);
            }
        } else if line_idx + 1 < self.lines.len() {
            self.lines.remove(line_idx);
            self.anchors.remove(line_idx.min(self.anchors.len().saturating_sub(1)));
            self.cursor.col = 0;
        } else {
            self.lines[line_idx].clear();
            self.cursor.col = 0;
        }
        self.modified = true;
        self.cut_cont = false;
        self.mark = None;
        self.clamp_cursor();
        CutOutcome::Cut
    }

    // ---------- motions ----------

    fn reset_motion(&mut self, reset_col: bool) {
        self.cut_cont = false;
        if reset_col {
            self.wanted_col = None;
        }
    }

    fn move_vertical(&mut self, target_line: usize, opts: &EditOpts) {
        let desired = self.wanted_col.unwrap_or_else(|| self.cursor_display_col(opts));
        self.cursor.line = target_line.min(self.lines.len() - 1);
        self.cursor.col = self.byte_col_for_display(&self.lines[self.cursor.line], desired, opts);
        self.wanted_col = Some(desired);
        self.cut_cont = false;
    }

    pub fn move_left(&mut self) {
        self.reset_motion(true);
        let line = &self.lines[self.cursor.line];
        if self.cursor.col > 0 {
            self.cursor.col = line[..self.cursor.col].char_indices().next_back().map(|(i, _)| i).unwrap_or(0);
        }
    }

    pub fn move_right(&mut self) {
        self.reset_motion(true);
        let line = &self.lines[self.cursor.line];
        if self.cursor.col < line.len() {
            self.cursor.col = line[self.cursor.col..].char_indices().nth(1).map(|(i, _)| self.cursor.col + i).unwrap_or(line.len());
        }
    }

    pub fn move_up(&mut self, opts: &EditOpts) {
        if self.cursor.line > 0 {
            let target = self.cursor.line - 1;
            if self.wanted_col.is_none() {
                self.wanted_col = Some(self.cursor_display_col(opts));
            }
            self.move_vertical(target, opts);
        } else {
            self.reset_motion(false);
        }
    }

    pub fn move_down(&mut self, opts: &EditOpts) {
        if self.cursor.line + 1 < self.lines.len() {
            let target = self.cursor.line + 1;
            if self.wanted_col.is_none() {
                self.wanted_col = Some(self.cursor_display_col(opts));
            }
            self.move_vertical(target, opts);
        } else {
            self.reset_motion(false);
        }
    }

    pub fn move_word_left(&mut self, opts: &EditOpts) {
        self.reset_motion(true);
        let mut line = self.cursor.line;
        let mut idx = self.cursor.col;
        if idx == 0 {
            if line == 0 {
                return;
            }
            line -= 1;
            idx = self.lines[line].len();
        }
        let mut guard = 0;
        loop {
            guard += 1;
            if guard > 10000 {
                break;
            }
            // Skip non-word characters to the left.
            while idx > 0 {
                let (pi, c) = self.lines[line][..idx].char_indices().next_back().unwrap();
                if is_word_char(c, opts) {
                    break;
                }
                idx = pi;
            }
            if idx == 0 {
                if line == 0 {
                    break;
                }
                // Nothing word-like on this prefix; continue onto the previous line.
                line -= 1;
                idx = self.lines[line].len();
                continue;
            }
            // Skip the word to its beginning.
            while idx > 0 {
                let (pi, c) = self.lines[line][..idx].char_indices().next_back().unwrap();
                if !is_word_char(c, opts) {
                    break;
                }
                idx = pi;
            }
            break;
        }
        self.cursor = Pos { line, col: idx };
    }

    pub fn move_word_right(&mut self, opts: &EditOpts) {
        self.reset_motion(true);
        let mut line = self.cursor.line;
        let mut idx = self.cursor.col;
        if idx >= self.lines[line].len() {
            if line + 1 >= self.lines.len() {
                return;
            }
            line += 1;
            idx = 0;
        }
        let mut guard = 0;
        loop {
            guard += 1;
            if guard > 10000 {
                break;
            }
            // Skip the current word.
            while idx < self.lines[line].len() {
                let c = self.lines[line][idx..].chars().next().unwrap();
                if !is_word_char(c, opts) {
                    break;
                }
                idx += c.len_utf8();
            }
            if opts.afterends {
                break;
            }
            // Skip non-word characters, potentially across lines.
            while idx < self.lines[line].len() {
                let c = self.lines[line][idx..].chars().next().unwrap();
                if is_word_char(c, opts) {
                    break;
                }
                idx += c.len_utf8();
            }
            if idx < self.lines[line].len() {
                break;
            }
            if line + 1 >= self.lines.len() {
                break;
            }
            // On to the next line that isn't empty.
            line += 1;
            idx = 0;
            if !self.lines[line].is_empty() {
                // If it starts with whitespace, skip it before stopping.
                while idx < self.lines[line].len() {
                    let c = self.lines[line][idx..].chars().next().unwrap();
                    if is_word_char(c, opts) {
                        break;
                    }
                    idx += c.len_utf8();
                }
                if idx < self.lines[line].len() {
                    break;
                }
            }
        }
        self.cursor = Pos { line, col: idx };
    }

    pub fn move_home(&mut self, opts: &EditOpts) {
        self.reset_motion(true);
        let line = &self.lines[self.cursor.line];
        let first_non_ws = line.char_indices().find(|(_, c)| *c != ' ' && *c != '\t').map(|(i, _)| i).unwrap_or(line.len());
        if opts.smarthome {
            if self.cursor.col == first_non_ws {
                self.cursor.col = 0;
            } else {
                self.cursor.col = first_non_ws;
            }
        } else {
            self.cursor.col = 0;
        }
    }

    pub fn move_end(&mut self) {
        self.reset_motion(true);
        self.cursor.col = self.lines[self.cursor.line].len();
    }

    pub fn move_page_up(&mut self, rows: usize, opts: &EditOpts) {
        let target = self.cursor.line.saturating_sub(rows.max(1));
        if self.wanted_col.is_none() {
            self.wanted_col = Some(self.cursor_display_col(opts));
        }
        self.move_vertical(target, opts);
    }

    pub fn move_page_down(&mut self, rows: usize, opts: &EditOpts) {
        let target = (self.cursor.line + rows.max(1)).min(self.lines.len() - 1);
        if self.wanted_col.is_none() {
            self.wanted_col = Some(self.cursor_display_col(opts));
        }
        self.move_vertical(target, opts);
    }

    pub fn move_first_line(&mut self) {
        self.reset_motion(true);
        self.cursor = Pos::default();
    }

    pub fn move_last_line(&mut self) {
        self.reset_motion(true);
        self.cursor = Pos { line: self.lines.len() - 1, col: 0 };
    }

    pub fn move_prev_block(&mut self, rows: usize, opts: &EditOpts) {
        let target = self.cursor.line.saturating_sub(rows.max(1));
        if self.wanted_col.is_none() {
            self.wanted_col = Some(self.cursor_display_col(opts));
        }
        self.move_vertical(target, opts);
    }

    pub fn move_next_block(&mut self, rows: usize, opts: &EditOpts) {
        let target = (self.cursor.line + rows.max(1)).min(self.lines.len() - 1);
        if self.wanted_col.is_none() {
            self.wanted_col = Some(self.cursor_display_col(opts));
        }
        self.move_vertical(target, opts);
    }

    pub fn move_para_begin(&mut self) {
        self.reset_motion(true);
        let mut l = self.cursor.line;
        let at_start = self.cursor.col == 0
            && !self.lines[l].is_empty()
            && (l == 0 || self.lines[l - 1].is_empty());
        if at_start || self.lines[l].is_empty() {
            if l > 0 {
                let mut p = l;
                while p > 0 && self.lines[p - 1].is_empty() {
                    p -= 1;
                }
                if p > 0 {
                    p -= 1;
                    while p > 0 && !self.lines[p - 1].is_empty() {
                        p -= 1;
                    }
                    self.cursor = Pos { line: p, col: 0 };
                    return;
                }
            }
            self.cursor.col = 0;
        } else {
            while l > 0 && !self.lines[l - 1].is_empty() {
                l -= 1;
            }
            self.cursor = Pos { line: l, col: 0 };
        }
    }

    pub fn move_para_end(&mut self) {
        self.reset_motion(true);
        let mut l = self.cursor.line;
        if self.lines[l].is_empty() {
            while l + 1 < self.lines.len() && self.lines[l + 1].is_empty() {
                l += 1;
            }
            if l + 1 < self.lines.len() {
                l += 1;
                while l + 1 < self.lines.len() && !self.lines[l + 1].is_empty() {
                    l += 1;
                }
            } else {
                self.cursor = Pos { line: l, col: self.lines[l].len() };
                return;
            }
        } else {
            while l + 1 < self.lines.len() && !self.lines[l + 1].is_empty() {
                l += 1;
            }
        }
        let end = Pos { line: l, col: self.lines[l].len() };
        if self.cursor == end && l + 1 < self.lines.len() {
            // Already at this paragraph's end: go to the end of the next one.
            let mut n = l + 1;
            while n < self.lines.len() && self.lines[n].is_empty() {
                n += 1;
            }
            if n < self.lines.len() {
                while n + 1 < self.lines.len() && !self.lines[n + 1].is_empty() {
                    n += 1;
                }
                self.cursor = Pos { line: n, col: self.lines[n].len() };
                return;
            }
        }
        self.cursor = end;
    }

    pub fn move_find_bracket(&mut self, matchbrackets: &str) -> bool {
        let chars: Vec<char> = matchbrackets.chars().collect();
        let half = chars.len() / 2;
        if half == 0 {
            return false;
        }
        let opens = &chars[..half];
        let closes = &chars[half..half * 2];
        self.cut_cont = false;
        let line = self.cursor.line;
        let text: Vec<(usize, char)> = self.lines[line].char_indices().collect();
        // Find a bracket at or after the cursor.
        let mut found: Option<(usize, char, bool, usize)> = None;
        for (i, (byte, ch)) in text.iter().enumerate() {
            if *byte < self.cursor.col {
                continue;
            }
            if let Some(k) = opens.iter().position(|c| c == ch) {
                found = Some((i, *ch, true, k));
                break;
            }
            if let Some(k) = closes.iter().position(|c| c == ch) {
                found = Some((i, *ch, false, k));
                break;
            }
        }
        let Some((start_idx, _ch, forward, kind)) = found else { return false };
        let (open, close) = (opens[kind], closes[kind]);
        let mut depth = 0i32;
        if forward {
            for l in line..self.lines.len() {
                let chars: Vec<(usize, char)> = self.lines[l].char_indices().collect();
                let from = if l == line { start_idx } else { 0 };
                for &(byte, c) in chars.iter().skip(from) {
                    if c == open {
                        depth += 1;
                    } else if c == close {
                        depth -= 1;
                        if depth == 0 {
                            self.cursor = Pos { line: l, col: byte };
                            self.wanted_col = None;
                            return true;
                        }
                    }
                }
            }
        } else {
            let mut l = line as isize;
            while l >= 0 {
                let chars: Vec<(usize, char)> = self.lines[l as usize].char_indices().collect();
                let upto = if l as usize == line { start_idx + 1 } else { chars.len() };
                for &(byte, c) in chars.iter().take(upto).rev() {
                    if c == close {
                        depth += 1;
                    } else if c == open {
                        depth -= 1;
                        if depth == 0 {
                            self.cursor = Pos { line: l as usize, col: byte };
                            self.wanted_col = None;
                            return true;
                        }
                    }
                }
                l -= 1;
            }
        }
        false
    }

    // ---------- anchors ----------

    pub fn toggle_anchor(&mut self) {
        let l = self.cursor.line;
        self.sync_anchors();
        self.anchors[l] = !self.anchors[l];
    }

    pub fn move_prev_anchor(&mut self) -> bool {
        self.reset_motion(true);
        let l = self.cursor.line;
        for i in (0..l).rev() {
            if self.anchors.get(i).copied().unwrap_or(false) {
                self.cursor = Pos { line: i, col: 0 };
                return true;
            }
        }
        false
    }

    pub fn move_next_anchor(&mut self) -> bool {
        self.reset_motion(true);
        let l = self.cursor.line;
        for i in (l + 1)..self.lines.len() {
            if self.anchors.get(i).copied().unwrap_or(false) {
                self.cursor = Pos { line: i, col: 0 };
                return true;
            }
        }
        false
    }

    // ---------- line operations ----------

    fn marked_line_range(&self) -> (usize, usize) {
        if let Some((a, b)) = self.selected_range() {
            let mut end = b.line;
            if b.col == 0 && end > a.line {
                end -= 1;
            }
            (a.line, end)
        } else {
            (self.cursor.line, self.cursor.line)
        }
    }

    pub fn indent(&mut self, opts: &EditOpts) {
        let (a, b) = self.marked_line_range();
        let prefix = if opts.tabstospaces { " ".repeat(opts.tabsize.max(1)) } else { "\t".to_string() };
        let cur_line = self.cursor.line;
        let cur_col = self.cursor.col;
        let n_lines = b.saturating_sub(a) + 1;
        if n_lines == 0 || a >= self.lines.len() {
            return;
        }
        self.push_undo();
        for line in self.lines.iter_mut().take(b + 1).skip(a) {
            line.insert_str(0, &prefix);
        }
        let mut new_col = cur_col;
        if cur_line >= a && cur_line <= b {
            new_col = cur_col + if cur_col > 0 { prefix.len() } else { 0 };
        }
        self.cursor.col = new_col;
        self.wanted_col = None;
        self.modified = true;
        self.sync_anchors();
    }

    pub fn unindent(&mut self, opts: &EditOpts) {
        let (a, b) = self.marked_line_range();
        let cur_line = self.cursor.line;
        let cur_col = self.cursor.col;
        let tabsize = opts.tabsize.max(1);
        let mut removals: Vec<(usize, usize)> = Vec::new();
        for (i, line) in self.lines.iter().enumerate().take(b + 1).skip(a) {
            if line.starts_with('\t') {
                removals.push((i, 1));
            } else {
                let n = line.chars().take(tabsize).take_while(|c| *c == ' ').count();
                if n > 0 {
                    removals.push((i, n));
                }
            }
        }
        if removals.is_empty() {
            return;
        }
        self.push_undo();
        for (i, n) in &removals {
            self.lines[*i].replace_range(..*n, "");
        }
        if let Some((_, n)) = removals.iter().find(|(i, _)| *i == cur_line) {
            self.cursor.col = cur_col.saturating_sub(*n);
        }
        self.wanted_col = None;
        self.modified = true;
        self.cut_cont = false;
        self.sync_anchors();
    }

    pub fn toggle_comment(&mut self, comment: Option<&str>, _opts: &EditOpts) -> bool {
        let Some(comment) = comment.filter(|c| !c.is_empty()) else { return false };
        let (prefix, suffix) = if let Some((p, s)) = comment.split_once('|') {
            (p.to_string(), Some(s.to_string()))
        } else {
            (comment.to_string(), None)
        };
        let add_prefix = if suffix.is_none() && !prefix.ends_with(char::is_whitespace) { format!("{} ", prefix) } else { prefix.clone() };
        let (a, b) = self.marked_line_range();
        let lines: Vec<usize> = (a..=b).filter(|i| !self.lines[*i].trim().is_empty()).collect();
        if lines.is_empty() {
            return false;
        }
        let all_commented = lines.iter().all(|i| {
            let l = &self.lines[*i];
            l.starts_with(&prefix) || l.trim_start().starts_with(&prefix)
        });
        self.push_undo();
        if all_commented {
            for &i in &lines {
                let line = &mut self.lines[i];
                let ws = line.len() - line.trim_start().len();
                let body = line[ws..].to_string();
                if let Some(rest) = body.strip_prefix(&prefix) {
                    let rest = rest.strip_prefix(' ').unwrap_or(rest);
                    let mut new_line = format!("{}{}", &line[..ws], rest);
                    if let Some(suf) = &suffix {
                        if let Some(stripped) = new_line.trim_end().strip_suffix(suf.as_str()) {
                            new_line = format!("{}{}", stripped.trim_end(), if body.ends_with(suf) { "" } else { "" });
                        }
                    }
                    *line = new_line;
                }
            }
        } else {
            for &i in &lines {
                let line = &mut self.lines[i];
                let ws = line.len() - line.trim_start().len();
                let body = line[ws..].to_string();
                match &suffix {
                    Some(suf) => *line = format!("{}{} {} {}", &line[..ws], prefix, body, suf),
                    None => *line = format!("{}{}{}", &line[..ws], add_prefix, body),
                }
            }
        }
        self.modified = true;
        self.cut_cont = false;
        true
    }

    pub fn complete_word(&mut self, opts: &EditOpts) -> bool {
        let line = self.cursor.line;
        let col = self.cursor.col;
        let before = &self.lines[line][..col];
        let start = before
            .char_indices()
            .rev()
            .take_while(|(_, c)| is_word_char(*c, opts))
            .last()
            .map(|(i, _)| i)
            .unwrap_or(col);
        let prefix = before[start..].to_string();
        if prefix.is_empty() {
            return false;
        }
        // Search backwards through earlier text (including before the cursor on this line).
        let mut best: Option<String> = None;
        'outer: for l in (0..=line).rev() {
            let hay_end = if l == line { start } else { self.lines[l].len() };
            let hay = &self.lines[l][..hay_end];
            let chars: Vec<(usize, char)> = hay.char_indices().collect();
            let mut i = chars.len();
            while i > 0 {
                // find end of a word
                if !is_word_char(chars[i - 1].1, opts) {
                    i -= 1;
                    continue;
                }
                let end = if i < chars.len() { chars[i].0 } else { hay.len() };
                let mut j = i;
                while j > 0 && is_word_char(chars[j - 1].1, opts) {
                    j -= 1;
                }
                let begin = chars[j].0;
                let word = &hay[begin..end];
                if word.starts_with(&prefix) && word.len() > prefix.len() {
                    best = Some(word.to_string());
                    if l == line {
                        // keep searching for an earlier match on this line; most recent wins only if none? break for recency
                        break 'outer;
                    }
                    break 'outer;
                }
                i = j;
            }
        }
        let Some(word) = best else { return false };
        let addition = word[prefix.len()..].to_string();
        self.push_undo();
        self.insert_text_raw(&addition);
        self.modified = true;
        self.cut_cont = false;
        true
    }

    /// Hard-wrap the current line at the fill width (`--breaklonglines`).
    /// This is called as part of the edit that made the line overlong, so it
    /// deliberately does not push a separate undo snapshot.
    pub fn hard_wrap_current(&mut self, opts: &EditOpts, screen_width: usize) -> bool {
        let mut wrapped_any = false;
        let target = if opts.fill > 0 {
            opts.fill as usize
        } else {
            screen_width.saturating_sub((-opts.fill).max(0) as usize)
        }
        .max(8);
        let tabsize = opts.tabsize.max(1);
        let mut line_idx = self.cursor.line;
        let mut guard = 0;
        while line_idx < self.lines.len() {
            guard += 1;
            if guard > 500 {
                break;
            }
            let line = self.lines[line_idx].clone();
            // Find where the line first exceeds the target display width.
            let mut disp = 0usize;
            let mut cut: Option<usize> = None;
            let mut last_blank: Option<usize> = None;
            let mut last_blank_disp = 0usize;
            for (idx, ch) in line.char_indices() {
                let w = if ch == '\t' { tabsize - (disp % tabsize) } else if ch.is_control() { 2 } else { unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0).max(1) };
                if disp + w > target && disp > 0 {
                    // Prefer the last blank before the overflow point so words
                    // are not split (nano's hard-wrap behaviour).
                    cut = Some(last_blank.filter(|b| *b > 0).unwrap_or(idx));
                    break;
                }
                disp += w;
                if ch == ' ' || ch == '\t' {
                    last_blank = Some(idx + ch.len_utf8());
                    last_blank_disp = disp;
                }
            }
            let _ = last_blank_disp;
            let Some(cut) = cut else { break };
            if cut == 0 || cut >= line.len() {
                break;
            }
            wrapped_any = true;
            let mut left = line[..cut].to_string();
            if opts.trimblanks {
                while left.ends_with(' ') || left.ends_with('\t') {
                    left.pop();
                }
            }
            let right = line[cut..].to_string();
            let left_len = left.len();
            self.lines[line_idx] = left;
            self.lines.insert(line_idx + 1, right);
            self.anchors.insert(line_idx + 1, false);
            self.sync_anchors();
            let cur = self.cursor;
            if cur.line == line_idx && cur.col >= cut {
                self.cursor = Pos { line: line_idx + 1, col: cur.col - cut };
            } else if cur.line > line_idx {
                self.cursor.line += 1;
            }
            // In auto-indent mode, keep the continuation line's indentation.
            if opts.autoindent {
                let indent: String = self.lines[line_idx].chars().take_while(|c| *c == ' ' || *c == '\t').collect();
                if !indent.is_empty() && !self.lines[line_idx + 1].starts_with(&indent) {
                    self.lines[line_idx + 1].insert_str(0, &indent);
                    if self.cursor.line == line_idx + 1 {
                        self.cursor.col += indent.len();
                    }
                }
            }
            self.cursor.col = self.cursor.col.min(self.lines[self.cursor.line].len());
            if self.cursor.line == line_idx {
                // The cursor stayed on the left side; no need to re-process it.
                break;
            }
            line_idx += 1;
            let _ = left_len;
        }
        wrapped_any
    }

    pub fn word_count(&self, marked_only: bool) -> Option<WordCount> {
        let (start, end, text) = if marked_only {
            let (a, b) = self.selected_range()?;
            (a, b, self.slice_range(a, b))
        } else {
            let start = Pos::default();
            let last = self.lines.len() - 1;
            let end = Pos { line: last, col: self.lines[last].len() };
            (start, end, self.text())
        };
        let lines = if start.line == end.line { 1 } else { end.line - start.line + 1 };
        let words = text.split_whitespace().count();
        let chars = text.chars().count();
        Some(WordCount { lines, words, chars })
    }

    // ---------- justify ----------

    fn quote_prefix(&self, line: &str, opts: &EditOpts, comment: Option<&str>) -> String {
        if let Ok(re) = Regex::new(&opts.quotestr) {
            if let Some(m) = re.find(line) {
                if !m.as_str().is_empty() {
                    let mut p = m.as_str().to_string();
                    if line[m.end()..].starts_with(' ') || line[m.end()..].starts_with('\t') {
                        p.push(' ');
                    }
                    return p;
                }
            }
        }
        if let Some(c) = comment {
            let p = c.split('|').next().unwrap_or(c);
            if !p.is_empty() && line.starts_with(p) {
                let rest = &line[p.len()..];
                return format!("{}{}", p, if rest.starts_with(' ') { " " } else { "" });
            }
        }
        String::new()
    }

    pub fn justify(&mut self, opts: &EditOpts, comment: Option<&str>, whole_file: bool) -> bool {
        self.justify_with_width(opts, comment, whole_file, 80)
    }

    pub fn justify_with_width(&mut self, opts: &EditOpts, comment: Option<&str>, whole_file: bool, screen_width: usize) -> bool {
        let target = if opts.fill > 0 {
            opts.fill as usize
        } else {
            screen_width.saturating_sub((-opts.fill).max(0) as usize)
        };
        let target = target.max(20);
        let mut ranges: Vec<(usize, usize)> = Vec::new();
        if whole_file {
            let mut i = 0;
            let n = self.lines.len();
            while i < n {
                if self.lines[i].trim().is_empty() {
                    i += 1;
                    continue;
                }
                let start = i;
                while i + 1 < n && !self.lines[i + 1].trim().is_empty() {
                    i += 1;
                }
                ranges.push((start, i));
                i += 1;
            }
        } else {
            let l = self.cursor.line;
            if self.lines[l].trim().is_empty() {
                return false;
            }
            let mut start = l;
            while start > 0 && !self.lines[start - 1].trim().is_empty() {
                start -= 1;
            }
            let mut end = l;
            while end + 1 < self.lines.len() && !self.lines[end + 1].trim().is_empty() {
                end += 1;
            }
            ranges.push((start, end));
        }
        if ranges.is_empty() {
            return false;
        }
        let original = self.lines.clone();
        let old_anchors = self.anchors.clone();
        let mut working = self.lines.clone();
        let mut delta: isize = 0;
        let mut new_cursor_line = self.cursor.line;
        for (a, b) in ranges {
            let a = a as isize + delta;
            let b = b as isize + delta;
            if a < 0 || b < 0 {
                continue;
            }
            let (a, b) = (a as usize, b as usize);
            if a >= working.len() || b >= working.len() {
                continue;
            }
            let first = &working[a];
            let prefix = self.quote_prefix(first, opts, comment);
            let mut words: Vec<String> = Vec::new();
            let line_prefix_for_all = prefix.clone();
            for line in &working[a..=b] {
                let mut body = line.as_str();
                if !line_prefix_for_all.is_empty() && body.starts_with(&line_prefix_for_all) {
                    body = &body[line_prefix_for_all.len()..];
                } else if !prefix.is_empty() && body.starts_with(prefix.trim_end()) {
                    body = &body[prefix.trim_end().len()..];
                    if body.starts_with(' ') {
                        body = &body[1..];
                    }
                }
                for w in body.split_whitespace() {
                    words.push(w.to_string());
                }
            }
            let mut out: Vec<String> = Vec::new();
            let prefix_len = unicode_width::UnicodeWidthStr::width(line_prefix_for_all.as_str());
            let avail = target.saturating_sub(prefix_len).max(1);
            let mut cur = String::new();
            let mut cur_w = 0usize;
            for w in words {
                let ww = unicode_width::UnicodeWidthStr::width(w.as_str());
                if cur.is_empty() {
                    cur = w;
                    cur_w = ww;
                } else if cur_w + 1 + ww <= avail {
                    cur.push(' ');
                    cur.push_str(&w);
                    cur_w += 1 + ww;
                } else {
                    out.push(format!("{}{}", line_prefix_for_all, cur));
                    cur = w;
                    cur_w = ww;
                }
            }
            if !cur.is_empty() || out.is_empty() {
                out.push(format!("{}{}", line_prefix_for_all, cur));
            }
            if opts.trimblanks {
                for o in out.iter_mut() {
                    while o.ends_with(' ') || o.ends_with('\t') {
                        o.pop();
                    }
                }
            }
            let old_len = (b - a + 1) as isize;
            let new_len = out.len() as isize;
            // Track cursor line adjustments if it lies within the replaced paragraph.
            if new_cursor_line >= a && new_cursor_line <= b {
                let rel = (new_cursor_line - a) as isize;
                new_cursor_line = (a as isize + rel.min(new_len - 1)) as usize;
            } else if new_cursor_line > b {
                new_cursor_line = (new_cursor_line as isize + new_len - old_len) as usize;
            }
            working.splice(a..=b, out);
            delta += new_len - old_len;
        }
        if working == original {
            return false;
        }
        self.push_undo_from(original, old_anchors);
        self.lines = working;
        self.cursor.line = new_cursor_line.min(self.lines.len() - 1);
        self.cursor.col = self.cursor.col.min(self.lines[self.cursor.line].len());
        self.wanted_col = None;
        self.modified = true;
        self.cut_cont = false;
        self.mark = None;
        self.sync_anchors();
        true
    }

    fn push_undo_from(&mut self, lines: Vec<String>, anchors: Vec<bool>) {
        self.undo.push(Snapshot {
            lines,
            cursor: self.cursor,
            wanted_col: self.wanted_col,
            mark: self.mark,
            anchors,
            modified: self.modified,
        });
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.cut_cont = false;
    }

    // ---------- search ----------

    fn make_search_regex(needle: &str, regex: bool, case_sensitive: bool) -> Option<Regex> {
        if needle.is_empty() {
            return None;
        }
        let pat = if regex { needle.replace("\\<", "\\b").replace("\\>", "\\b") } else { regex::escape(needle) };
        let pat = if case_sensitive { pat } else { format!("(?i){}", pat) };
        Regex::new(&pat).ok()
    }

    pub fn find_forward(&self, from: Pos, needle: &str, regex: bool, case_sensitive: bool) -> Option<(Pos, Pos)> {
        let re = Self::make_search_regex(needle, regex, case_sensitive)?;
        let start_line = from.line.min(self.lines.len().saturating_sub(1));
        for (l, line) in self.lines.iter().enumerate().skip(start_line) {
            let mut start = if l == start_line { from.col.min(line.len()) } else { 0 };
            while start > 0 && !line.is_char_boundary(start) {
                start -= 1;
            }
            if let Some(m) = re.find_at(line, start) {
                if m.start() < m.end() || regex {
                    return Some((Pos { line: l, col: m.start() }, Pos { line: l, col: m.end() }));
                }
            }
        }
        None
    }

    pub fn find_backward(&self, from: Pos, needle: &str, regex: bool, case_sensitive: bool) -> Option<(Pos, Pos)> {
        let re = Self::make_search_regex(needle, regex, case_sensitive)?;
        let start_line = from.line.min(self.lines.len().saturating_sub(1));
        for l in (0..=start_line).rev() {
            let line = &self.lines[l];
            let limit = if l == start_line { from.col.min(line.len()) } else { line.len() };
            let mut found: Option<(usize, usize)> = None;
            for m in re.find_iter(line) {
                if m.start() <= limit && m.start() < m.end() {
                    found = Some((m.start(), m.end()));
                } else if m.start() > limit {
                    break;
                }
            }
            if let Some((a, b)) = found {
                return Some((Pos { line: l, col: a }, Pos { line: l, col: b }));
            }
        }
        None
    }

    pub fn replace_range(&mut self, start: Pos, end: Pos, replacement: &str) -> Result<(), String> {
        if start > end || start.line >= self.lines.len() || end.line >= self.lines.len() {
            return Err("Invalid replace range".into());
        }
        self.push_undo();
        self.delete_range_raw(start, end);
        self.cursor = start;
        // Ensure cursor points at a valid boundary after deletion.
        self.clamp_cursor();
        self.cursor = start;
        let col = start.col.min(self.lines[start.line].len());
        self.cursor.col = col;
        while self.cursor.col > 0 && !self.lines[start.line].is_char_boundary(self.cursor.col) {
            self.cursor.col -= 1;
        }
        self.insert_text_raw(replacement);
        self.modified = true;
        self.cut_cont = false;
        self.mark = None;
        self.sync_anchors();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(text: &str) -> Document {
        Document::from_content(text.as_bytes(), "test".into(), false, FileFormat::Unix)
    }

    #[test]
    fn round_trip_formats() {
        let d = Document::from_content(b"a\r\nb\r\n", "x".into(), false, FileFormat::Unix);
        assert_eq!(d.format, FileFormat::Dos);
        assert_eq!(d.lines, vec!["a", "b", ""]);
        assert_eq!(String::from_utf8(d.render_bytes()).unwrap(), "a\r\nb\r\n");
        let d = Document::from_content(b"a\rb\r", "x".into(), false, FileFormat::Unix);
        assert_eq!(d.format, FileFormat::Mac);
        assert_eq!(String::from_utf8(d.render_bytes()).unwrap(), "a\rb\r");
        let d = doc("a\nb");
        assert_eq!(d.lines, vec!["a", "b"]);
        assert_eq!(d.render_bytes(), b"a\nb");
        assert!(!d.is_magic_line(1));
        let d = doc("a\nb\n");
        assert!(d.is_magic_line(2));
    }

    #[test]
    fn noconvert_keeps_cr() {
        let d = Document::from_content(b"a\r\nb", "x".into(), true, FileFormat::Unix);
        assert_eq!(d.lines, vec!["a\r", "b"]);
        assert_eq!(d.render_bytes(), b"a\r\nb");
    }

    #[test]
    fn insert_enter_autoindent_backspace() {
        let mut o = EditOpts::default();
        let mut d = doc("");
        d.insert_text("abc", &o);
        assert_eq!(d.text(), "abc");
        d.do_enter(&o);
        assert_eq!(d.lines, vec!["abc", ""]);
        o.autoindent = true;
        d = doc("  fn x() {");
        d.move_end();
        d.do_enter(&o);
        assert_eq!(d.lines, vec!["  fn x() {", "  "]);
        assert_eq!(d.cursor, Pos { line: 1, col: 2 });
        d.do_backspace(&o);
        assert_eq!(d.cursor, Pos { line: 1, col: 1 });
        d.do_backspace(&o);
        assert_eq!(d.cursor, Pos { line: 1, col: 0 });
        d.do_backspace(&o);
        // The trailing empty magic line protects the final newline.
        assert_eq!(d.lines, vec!["  fn x() {", ""]);
        assert_eq!(d.cursor, Pos { line: 1, col: 0 });
        o.nonewlines = true;
        d.do_backspace(&o);
        assert_eq!(d.lines, vec!["  fn x() {"]);
        assert_eq!(d.cursor, Pos { line: 0, col: 10 });
    }

    #[test]
    fn delete_and_magic_line_rules() {
        let mut o = EditOpts::default();
        let mut d = doc("a\nb\n");
        d.set_cursor(Pos { line: 0, col: 1 });
        d.do_delete(&o);
        assert_eq!(d.lines, vec!["ab", ""]);
        assert!(d.undo());
        assert_eq!(d.lines, vec!["a", "b", ""]);
        d.set_cursor(Pos { line: 1, col: 1 });
        d.do_delete(&o);
        assert_eq!(d.lines, vec!["a", "b", ""]);
        o.nonewlines = true;
        d.do_delete(&o);
        assert_eq!(d.lines, vec!["a", "b"]);
        let mut d = doc("ab");
        d.set_cursor(Pos { line: 0, col: 1 });
        d.do_delete(&o);
        assert_eq!(d.text(), "a");
        d.do_backspace(&o);
        assert_eq!(d.text(), "");
    }

    #[test]
    fn tab_and_target_columns() {
        let mut o = EditOpts::default();
        o.tabstospaces = true;
        o.tabsize = 4;
        let mut d = doc("");
        d.insert_text("ab", &o);
        d.do_tab(&o);
        assert_eq!(d.text(), "ab  ");
        d.do_tab(&o);
        assert_eq!(d.text(), "ab      ");
        let mut d = doc("a\nlonger line\nb");
        d.set_cursor(Pos { line: 0, col: 1 });
        d.move_down(&o);
        assert_eq!(d.cursor, Pos { line: 1, col: 1 });
        d.move_down(&o);
        assert_eq!(d.cursor, Pos { line: 2, col: 1 });
    }

    #[test]
    fn mark_cut_copy_paste() {
        let mut o = EditOpts::default();
        let mut cb = CutBuffer::default();
        let mut d = doc("abcdef\nsecond\nthird");
        d.toggle_mark();
        for _ in 0..3 { d.move_right(); }
        assert_eq!(d.selected_text().as_deref(), Some("abc"));
        assert_eq!(d.cut(&mut cb, &o), CutOutcome::Cut);
        assert_eq!(d.text(), "def\nsecond\nthird");
        assert_eq!(cb.lines, vec!["abc"]);
        d.move_end();
        d.paste(&cb, &o).unwrap();
        assert_eq!(d.text(), "defabc\nsecond\nthird");
        // whole line cut and paste
        d.set_cursor(Pos { line: 1, col: 0 });
        assert_eq!(d.cut(&mut cb, &o), CutOutcome::Cut);
        assert_eq!(cb.lines, vec!["second", ""]);
        assert_eq!(d.text(), "defabc\nthird");
        d.set_cursor(Pos { line: 0, col: 0 });
        d.paste(&cb, &o).unwrap();
        assert_eq!(d.text(), "second\ndefabc\nthird");
    }

    #[test]
    fn consecutive_line_cuts_accumulate() {
        let mut o = EditOpts::default();
        let mut cb = CutBuffer::default();
        let mut d = doc("one\ntwo\nthree\nfour");
        d.cut(&mut cb, &o);
        d.cut(&mut cb, &o);
        assert_eq!(cb.lines, vec!["one", "two", ""]);
        assert_eq!(d.text(), "three\nfour");
        d.paste(&cb, &o).unwrap();
        assert_eq!(d.text(), "one\ntwo\nthree\nfour");
    }

    #[test]
    fn cut_from_cursor_and_cut_till_eof() {
        let mut o = EditOpts::default();
        o.cutfromcursor = true;
        let mut cb = CutBuffer::default();
        let mut d = doc("hello world\nnext");
        d.set_cursor(Pos { line: 0, col: 5 });
        d.cut(&mut cb, &o);
        assert_eq!(d.text(), "hello\nnext");
        assert_eq!(cb.lines, vec![" world"]);
        d.paste(&cb, &o).unwrap();
        assert_eq!(d.text(), "hello world\nnext");
        let mut d = doc("abc\ndef\nghi");
        d.set_cursor(Pos { line: 1, col: 1 });
        o.cutfromcursor = false;
        d.cut_till_eof(&mut cb, &o);
        assert_eq!(d.text(), "abc\nd");
        assert_eq!(cb.text(), "ef\nghi");
        // undo restores everything
        assert!(d.undo());
        assert_eq!(d.text(), "abc\ndef\nghi");
    }

    #[test]
    fn copy_consecutive_and_nothing() {
        let mut o = EditOpts::default();
        let mut cb = CutBuffer::default();
        let mut d = doc("one\ntwo\nthree");
        d.copy(&mut cb, &o);
        assert_eq!(cb.lines, vec!["one", ""]);
        d.move_down(&o);
        d.copy(&mut cb, &o);
        assert_eq!(cb.lines, vec!["two", ""]);
        assert!(!d.modified);
        let mut cb2 = CutBuffer::default();
        let mut e = doc("");
        assert_eq!(e.cut(&mut cb2, &o), CutOutcome::Nothing);
    }

    #[test]
    fn undo_redo() {
        let mut o = EditOpts::default();
        let mut d = doc("abc");
        d.insert_text("X", &o);
        assert_eq!(d.text(), "Xabc");
        assert!(d.undo());
        assert_eq!(d.text(), "abc");
        assert!(!d.modified);
        assert!(d.redo());
        assert_eq!(d.text(), "Xabc");
        assert!(d.modified);
        assert!(!d.redo());
    }

    #[test]
    fn motions_words_home_end() {
        let mut o = EditOpts::default();
        let mut d = doc("foo bar  baz\nqux");
        d.set_cursor(Pos { line: 0, col: 9 });
        d.move_word_left(&o);
        assert_eq!(d.cursor, Pos { line: 0, col: 4 });
        d.move_word_left(&o);
        assert_eq!(d.cursor, Pos { line: 0, col: 0 });
        d.move_word_right(&o);
        assert_eq!(d.cursor, Pos { line: 0, col: 4 });
        d.move_word_right(&o);
        assert_eq!(d.cursor, Pos { line: 0, col: 9 });
        o.afterends = true;
        d.set_cursor(Pos { line: 0, col: 0 });
        d.move_word_right(&o);
        assert_eq!(d.cursor, Pos { line: 0, col: 3 });
        let mut h = doc("   abc");
        h.set_cursor(Pos { line: 0, col: 5 });
        o.smarthome = true;
        h.move_home(&o);
        assert_eq!(h.cursor.col, 3);
        h.move_home(&o);
        assert_eq!(h.cursor.col, 0);
        h.move_end();
        assert_eq!(h.cursor.col, 6);
    }

    #[test]
    fn paragraph_and_page_motions() {
        let o = EditOpts::default();
        let mut d = doc("one\ntwo\n\nthree\nfour\n");
        d.set_cursor(Pos { line: 1, col: 2 });
        d.move_para_begin();
        assert_eq!(d.cursor.line, 0);
        d.move_para_begin();
        assert_eq!(d.cursor.line, 0);
        d.move_para_end();
        assert_eq!(d.cursor, Pos { line: 1, col: 3 });
        d.move_para_end();
        assert_eq!(d.cursor, Pos { line: 4, col: 4 });
        d.move_first_line();
        d.move_page_down(3, &o);
        assert_eq!(d.cursor.line, 3);
        d.move_page_up(2, &o);
        assert_eq!(d.cursor.line, 1);
    }

    #[test]
    fn bracket_matching() {
        let mut d = doc("f(a, (b + c), d) end!");
        d.set_cursor(Pos { line: 0, col: 1 });
        assert!(d.move_find_bracket("(<[{)>]}"));
        assert_eq!(d.cursor.col, 15);
        assert!(d.move_find_bracket("(<[{)>]}"));
        assert_eq!(d.cursor.col, 1);
        d.set_cursor(Pos { line: 0, col: d.lines[0].len() - 1 });
        assert!(!d.move_find_bracket("(<[{)>]}"));
    }

    #[test]
    fn anchors() {
        let mut d = doc("a\nb\nc\nd");
        d.set_cursor(Pos { line: 1, col: 0 });
        d.toggle_anchor();
        d.set_cursor(Pos { line: 3, col: 0 });
        d.toggle_anchor();
        d.set_cursor(Pos { line: 2, col: 0 });
        assert!(d.move_prev_anchor());
        assert_eq!(d.cursor.line, 1);
        assert!(d.move_next_anchor());
        assert_eq!(d.cursor.line, 3);
        assert!(!d.move_next_anchor());
    }

    #[test]
    fn indent_unindent() {
        let o = EditOpts::default();
        let mut d = doc("a\nb\nc");
        d.toggle_mark();
        d.move_down(&o);
        d.move_down(&o);
        d.move_right();
        d.indent(&o);
        assert_eq!(d.lines, vec!["\ta", "\tb", "\tc"]);
        d.unindent(&o);
        assert_eq!(d.lines, vec!["a", "b", "c"]);
        d.clear_mark();
        d.set_cursor(Pos { line: 1, col: 0 });
        d.indent(&o);
        assert_eq!(d.lines, vec!["a", "\tb", "c"]);
        assert!(d.undo());
        assert_eq!(d.lines, vec!["a", "b", "c"]);
    }

    #[test]
    fn comment_toggle() {
        let o = EditOpts::default();
        let mut d = doc("x = 1\ny = 2");
        d.toggle_mark();
        d.move_down(&o);
        d.move_right();
        d.set_cursor(Pos { line: 1, col: 1 });
        d.toggle_comment(Some("#"), &o);
        assert_eq!(d.lines, vec!["# x = 1", "# y = 2"]);
        d.toggle_comment(Some("#"), &o);
        assert_eq!(d.lines, vec!["x = 1", "y = 2"]);
        let mut d = doc("hello");
        d.toggle_comment(Some("<!--|-->"), &o);
        assert!(d.lines[0].starts_with("<!--") && d.lines[0].ends_with("-->"));
    }

    #[test]
    fn completion() {
        let o = EditOpts::default();
        let mut d = doc("configuration\ncon");
        d.set_cursor(Pos { line: 1, col: 0 });
        d.move_end();
        assert!(d.complete_word(&o));
        assert_eq!(d.lines[1], "configuration");
        let mut d = doc("nothing\nzzz");
        d.set_cursor(Pos { line: 1, col: 0 });
        d.move_end();
        assert!(!d.complete_word(&o));
    }

    #[test]
    fn justify_paragraphs() {
        let o = EditOpts::default();
        let mut d = doc("one two three four five six seven eight nine ten\neleven twelve\n\nnext para");
        d.justify_with_width(&o, None, false, 80);
        assert!(d.lines.iter().take(4).all(|l| unicode_width::UnicodeWidthStr::width(l.as_str()) <= 72));
        assert!(d.text().contains("\n\nnext para"));
        let mut q = doc("> alpha beta gamma delta epsilon zeta eta theta iota kappa");
        q.justify_with_width(&o, None, false, 40);
        assert!(q.lines.iter().all(|l| l.starts_with("> ")));
        let mut whole = doc("a b c d e f g h i j k l m n o p\n\nd e f");
        assert!(whole.justify_with_width(&o, None, true, 24));
        assert!(whole.lines.len() > 3);
        assert!(whole.text().ends_with("\n\nd e f"));
    }

    #[test]
    fn search_forward_backward_regex() {
        let d = doc("alpha beta\ngamma Beta alpha");
        let (a, b) = d.find_forward(Pos::default(), "beta", false, true).unwrap();
        assert_eq!((a, b), (Pos { line: 0, col: 6 }, Pos { line: 0, col: 10 }));
        let (a, _) = d.find_forward(Pos { line: 0, col: 7 }, "Beta", false, false).unwrap();
        assert_eq!(a, Pos { line: 1, col: 6 });
        let (a, b) = d.find_forward(Pos::default(), "a[a-z]+a", true, true).unwrap();
        assert_eq!((a, b), (Pos { line: 0, col: 0 }, Pos { line: 0, col: 5 }));
        assert!(d.find_forward(Pos::default(), "zzz", false, true).is_none());
        let (a, _) = d.find_backward(Pos { line: 1, col: 99 }, "alpha", false, true).unwrap();
        assert_eq!(a, Pos { line: 1, col: 11 });
        let (a, _) = d.find_backward(Pos { line: 1, col: 10 }, "alpha", false, true).unwrap();
        assert_eq!(a, Pos { line: 0, col: 0 });
    }

    #[test]
    fn replace_range_works_and_undoes() {
        let mut d = doc("hello world");
        d.replace_range(Pos { line: 0, col: 6 }, Pos { line: 0, col: 11 }, "there").unwrap();
        assert_eq!(d.text(), "hello there");
        assert!(d.undo());
        assert_eq!(d.text(), "hello world");
        let mut m = doc("a\nb\nc");
        m.replace_range(Pos { line: 0, col: 1 }, Pos { line: 2, col: 0 }, "X\nY").unwrap();
        assert_eq!(m.lines, vec!["aX", "Yc"]);
    }

    #[test]
    fn unicode_editing() {
        let o = EditOpts::default();
        let mut d = doc("héllo 🌍");
        d.move_end();
        d.move_left();
        let col = d.cursor.col;
        assert_eq!(&d.lines[0][col..], "🌍");
        d.do_delete(&o);
        assert_eq!(d.lines[0], "héllo ");
        d.move_end();
        d.do_backspace(&o);
        assert_eq!(d.lines[0], "héllo");
        d.insert_text("🌍", &o);
        assert_eq!(d.lines[0], "héllo🌍");
    }

    #[test]
    fn word_count_values() {
        let d = doc("one two\nthree");
        let c = d.word_count(false).unwrap();
        assert_eq!(c.lines, 2);
        assert_eq!(c.words, 3);
        assert_eq!(c.chars, 13);
    }

    #[test]
    fn chop_words_and_zap() {
        let o = EditOpts::default();
        let mut d = doc("hello big world");
        d.set_cursor(Pos { line: 0, col: 9 });
        d.chop_word_left(&o);
        assert_eq!(d.text(), "hello  world");
        let mut e = doc("hello big world");
        e.set_cursor(Pos { line: 0, col: 6 });
        e.chop_word_right(&o);
        assert_eq!(e.text(), "hello world");
        let mut d = doc("one\ntwo");
        d.zap(&o);
        assert_eq!(d.text(), "two");
    }

    #[test]
    fn magic_line_backspace_rules() {
        let mut o = EditOpts::default();
        let mut d = doc("a\n");
        d.set_cursor(Pos { line: 1, col: 0 });
        d.do_backspace(&o);
        assert_eq!(d.lines, vec!["a", ""]);
        o.nonewlines = true;
        d.do_backspace(&o);
        assert_eq!(d.lines, vec!["a"]);
    }
}
