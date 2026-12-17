//! Screen painting for the nano chrome, editor, prompts and preview.

use std::io::{self, Write};
use std::path::PathBuf;

use unicode_segmentation::UnicodeSegmentation;

use crate::document::{EditOpts, Pos};
use crate::image_render;
use crate::markdown;
use crate::preview::{ImageMode, PreviewConfig, PreviewRow};
use crate::style::{Color, Style};
use crate::ui::{display_width, fit_width, Screen};

use super::{App, BrowserState, HelpState, Layout, Mode, PaintImage, PreviewRowVisual, Prompt, PromptKind, BRANDING};

#[derive(Debug, Clone, Copy)]
pub(super) struct VisRow {
    pub line: usize,
    pub start: usize,
    pub end: usize,
}

const MAIN_HELP_1: &[(&str, &str)] = &[
    ("^G", "Help"),
    ("^O", "Write Out"),
    ("^F", "Where Is"),
    ("^K", "Cut"),
    ("^T", "Execute"),
    ("^C", "Location"),
    ("M-U", "Undo"),
];
const MAIN_HELP_2: &[(&str, &str)] = &[
    ("^X", "Exit"),
    ("^R", "Read File"),
    ("^\\", "Replace"),
    ("^U", "Paste"),
    ("^J", "Justify"),
    ("^/", "Go To Line"),
    ("M-E", "Redo"),
];
const HELP_HELP_1: &[(&str, &str)] = &[
    ("^L", "Refresh"),
    ("^F", "Where Is"),
    ("M-B", "Previous"),
    ("^P", "Prev Line"),
    ("^Y", "Prev Page"),
    ("M-\\", "First Line"),
];
const HELP_HELP_2: &[(&str, &str)] = &[
    ("^X", "Close"),
    ("^B", "Where Was"),
    ("M-F", "Next"),
    ("^N", "Next Line"),
    ("^V", "Next Page"),
    ("M-/", "Last Line"),
];
const BROWSER_HELP_1: &[(&str, &str)] = &[
    ("^G", "Help"),
    ("^/", "Go To Dir"),
    ("^F", "Where Is"),
    ("M-B", "Previous"),
    ("\u{25c2}", "Back"),
    ("^P", "Prev Line"),
];
const BROWSER_HELP_2: &[(&str, &str)] = &[
    ("^X", "Close"),
    ("^L", "Refresh"),
    ("^B", "Where Was"),
    ("M-F", "Next"),
    ("\u{25b8}", "Forward"),
    ("^N", "Next Line"),
];
const SEARCH_HELP_1: &[(&str, &str)] = &[
    ("^G", "Help"),
    ("M-C", "Case sensitive"),
    ("M-B", "Backwards"),
    ("^P", "Older"),
];
const SEARCH_HELP_2: &[(&str, &str)] = &[
    ("^C", "Cancel"),
    ("M-R", "Reg.expression"),
    ("^R", "Replace"),
    ("^N", "Newer"),
];
const REPLACEWITH_HELP_1: &[(&str, &str)] = &[("^G", "Help"), ("^P", "Older")];
const REPLACEWITH_HELP_2: &[(&str, &str)] = &[("^C", "Cancel"), ("^N", "Newer")];
const WRITE_HELP_1: &[(&str, &str)] = &[
    ("^G", "Help"),
    ("M-D", "DOS Format"),
    ("M-A", "Append"),
    ("^Q", "Discard buffer"),
];
const WRITE_HELP_2: &[(&str, &str)] = &[
    ("^C", "Cancel"),
    ("M-B", "Backup File"),
    ("M-P", "Prepend"),
    ("^T", "Browse"),
];
const READ_HELP_1: &[(&str, &str)] = &[("^G", "Help"), ("M-F", "New Buffer"), ("^X", "Execute Command")];
const READ_HELP_2: &[(&str, &str)] = &[("^C", "Cancel"), ("M-N", "No Conversion"), ("^T", "Browse")];
const EXEC_HELP_1: &[(&str, &str)] = &[
    ("^G", "Help"),
    ("^P", "Older"),
    ("M-F", "New Buffer"),
    ("^S", "Spell Check"),
    ("^J", "Full Justify"),
    ("^V", "Cut Till End"),
];
const EXEC_HELP_2: &[(&str, &str)] = &[
    ("^C", "Cancel"),
    ("^N", "Newer"),
    ("M-\\", "Pipe Text"),
    ("^Y", "Linter"),
    ("^O", "Formatter"),
    ("^Z", "Suspend"),
];
const GOTO_HELP_1: &[(&str, &str)] = &[
    ("^G", "Help"),
    ("^W", "Start of Paragraph"),
    ("^Y", "First Line"),
];
const GOTO_HELP_2: &[(&str, &str)] = &[
    ("^C", "Cancel"),
    ("^O", "End of Paragraph"),
    ("^V", "Last Line"),
];
const MODERN_MAIN_HELP_1: &[(&str, &str)] = &[
    ("^H", "Help"),
    ("^W", "Write Out"),
    ("^F", "Where Is"),
    ("^X", "Cut"),
    ("^E", "Execute"),
    ("^P", "Location"),
    ("^Z", "Undo"),
];
const MODERN_MAIN_HELP_2: &[(&str, &str)] = &[
    ("^Q", "Exit"),
    ("^O", "Read File"),
    ("^R", "Replace"),
    ("^V", "Paste"),
    ("^J", "Justify"),
    ("^T", "Go To Line"),
    ("^Y", "Redo"),
];
const MODERN_HELP_HELP_1: &[(&str, &str)] = &[
    ("^L", "Refresh"),
    ("^F", "Where Is"),
    ("^D", "Previous"),
    ("\u{25b4}", "Prev Line"),
    ("PgUp", "Prev Page"),
    ("M-\\", "First Line"),
];
const MODERN_HELP_HELP_2: &[(&str, &str)] = &[
    ("^H", "Close"),
    ("^B", "Where Was"),
    ("^G", "Next"),
    ("\u{25be}", "Next Line"),
    ("PgDn", "Next Page"),
    ("M-/", "Last Line"),
];
const MODERN_BROWSER_HELP_1: &[(&str, &str)] = &[
    ("^H", "Help"),
    ("^/", "Go To Dir"),
    ("^F", "Where Is"),
    ("^D", "Previous"),
    ("\u{25c2}", "Back"),
    ("\u{25b4}", "Prev Line"),
];
const MODERN_BROWSER_HELP_2: &[(&str, &str)] = &[
    ("^Q", "Close"),
    ("^L", "Refresh"),
    ("^B", "Where Was"),
    ("^G", "Next"),
    ("\u{25b8}", "Forward"),
    ("\u{25be}", "Next Line"),
];
const MODERN_SEARCH_HELP_1: &[(&str, &str)] = &[
    ("^H", "Help"),
    ("M-C", "Case sensitive"),
    ("M-B", "Backwards"),
    ("^P", "Older"),
];
const MODERN_WRITE_HELP_1: &[(&str, &str)] = &[
    ("^H", "Help"),
    ("M-D", "DOS Format"),
    ("M-A", "Append"),
    ("^Q", "Discard buffer"),
];
const MODERN_READ_HELP_1: &[(&str, &str)] = &[("^H", "Help"), ("M-F", "New Buffer"), ("^X", "Execute Command")];
const MODERN_EXEC_HELP_1: &[(&str, &str)] = &[
    ("^H", "Help"),
    ("^P", "Older"),
    ("M-F", "New Buffer"),
    ("^S", "Spell Check"),
    ("^J", "Full Justify"),
    ("^V", "Cut Till End"),
];
const MODERN_GOTO_HELP_1: &[(&str, &str)] = &[
    ("^H", "Help"),
    ("^W", "Start of Paragraph"),
    ("^Y", "First Line"),
];
const MODERN_REPLACEWITH_HELP_1: &[(&str, &str)] = &[("^H", "Help"), ("^P", "Older")];
const LINTER_HELP_1: &[(&str, &str)] = &[("^G", "Help"), ("^Y", "Previous Linter message")];
const LINTER_HELP_2: &[(&str, &str)] = &[("^C", "Cancel"), ("^V", "Next Linter message")];
const PREVIEW_HELP_1: &[(&str, &str)] = &[
    ("M-1", "Back to editor"),
    ("M-2", "Image mode"),
    ("↑↓", "Scroll"),
    ("PgUp/PgDn", "Page"),
];
const PREVIEW_HELP_2: &[(&str, &str)] = &[
    ("Home/End", "Top / bottom"),
    ("^L", "Refresh"),
    ("q", "Back"),
    ("^X", "Back"),
];
const DIR_INPUT_HELP_1: &[(&str, &str)] = &[("^G", "Help")];
const DIR_INPUT_HELP_2: &[(&str, &str)] = &[("^C", "Cancel")];
const MODERN_DIR_INPUT_HELP_1: &[(&str, &str)] = &[("^H", "Help")];


#[inline]
fn char_width(ch: char, col: usize, opts: &EditOpts) -> usize {
    if ch == '\t' {
        let ts = opts.tabsize.max(1);
        ts - (col % ts)
    } else if ch.is_control() {
        2
    } else {
        unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0)
    }
}

impl App {
    pub(super) fn visual_rows_for(&self, text_width: usize) -> Vec<VisRow> {
        let doc = self.doc();
        let opts = self.edit_opts();
        let mut rows = Vec::new();
        let width = text_width.max(1);
        for (line_idx, line) in doc.lines.iter().enumerate() {
            if !self.settings.softwrap {
                rows.push(VisRow { line: line_idx, start: 0, end: line.len() });
                continue;
            }
            if self.settings.atblanks {
                // Wrap before the word that would cross the right edge, leaving
                // trailing blanks on the previous row (nano's --atblanks).
                let mut start = 0usize;
                let mut disp = 0usize;
                let mut word_width = 0usize;
                let mut ws_end: Option<usize> = None; // end of last whitespace run (next word start)
                let mut ws_end_disp = 0usize;
                for (idx, ch) in line.char_indices() {
                    let w = char_width(ch, disp, &opts).max(1);
                    let is_space = ch == ' ' || ch == '\t';
                    if !is_space && disp > 0 && disp + w > width && ws_end.is_some() && ws_end != Some(start) {
                        let cut = ws_end.unwrap();
                        rows.push(VisRow { line: line_idx, start, end: cut });
                        start = cut;
                        disp = word_width + w;
                        let _ = ws_end_disp;
                        ws_end = None;
                        word_width = disp;
                        continue;
                    }
                    if is_space {
                        if disp + w > width && disp > 0 {
                            rows.push(VisRow { line: line_idx, start, end: idx + ch.len_utf8() });
                            start = idx + ch.len_utf8();
                            disp = 0;
                            word_width = 0;
                            ws_end = None;
                            continue;
                        }
                        disp += w;
                        ws_end = Some(idx + ch.len_utf8());
                        ws_end_disp = disp;
                        word_width = 0;
                    } else {
                        disp += w;
                        word_width += w;
                    }
                    // Safety: if a single unbreakable token exceeds a whole row, hard-split it.
                    if word_width > width {
                        let cut = idx + ch.len_utf8();
                        rows.push(VisRow { line: line_idx, start, end: cut });
                        start = cut;
                        disp = 0;
                        word_width = 0;
                        ws_end = None;
                    }
                }
                rows.push(VisRow { line: line_idx, start, end: line.len() });
                continue;
            }
            let mut start = 0usize;
            let mut disp = 0usize;
            for (idx, ch) in line.char_indices() {
                let raw = char_width(ch, disp, &opts).max(1);
                if disp > 0 && disp + raw > width {
                    rows.push(VisRow { line: line_idx, start, end: idx });
                    start = idx;
                    let w2 = if ch == '\t' { opts.tabsize.max(1) } else { raw };
                    disp = w2;
                } else {
                    disp += raw;
                }
            }
            rows.push(VisRow { line: line_idx, start, end: line.len() });
        }
        if rows.is_empty() {
            rows.push(VisRow { line: 0, start: 0, end: 0 });
        }
        rows
    }

    pub(super) fn display_col_up_to(&self, line: &str, byte: usize, opts: &EditOpts) -> usize {
        let mut col = 0usize;
        for (i, ch) in line.char_indices() {
            if i >= byte {
                break;
            }
            let w = if ch == '\t' {
                let ts = opts.tabsize.max(1);
                ts - (col % ts)
            } else if ch.is_control() {
                2
            } else {
                unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0).max(1)
            };
            col += w;
        }
        col
    }

    fn cursor_visual_index(&self, vis: &[VisRow]) -> usize {
        let c = self.doc().cursor;
        let mut last = 0usize;
        for (i, r) in vis.iter().enumerate() {
            if r.line != c.line {
                continue;
            }
            last = i;
            if c.col < r.end {
                return i;
            }
            // At an exact segment boundary, prefer the start of the next row
            // (the loop will see it) except at end of line.
        }
        last
    }

    fn ensure_cursor_visible(&mut self, l: &Layout) {
        let cols = self.edit_cols(l);
        let vis = self.visual_rows_for(cols);
        let ci = self.cursor_visual_index(&vis);
        let last_line = self.doc().lines.len().saturating_sub(1);
        let mut top_line = self.views[self.current].top_line.min(last_line);
        let top_idx = vis.iter().position(|r| r.line >= top_line).unwrap_or(0);
        let h = l.edit_h.max(1) as usize;
        if ci < top_idx {
            top_line = vis[ci].line;
        } else if ci >= top_idx + h {
            let target = ci.saturating_sub(h - 1);
            top_line = vis[target].line;
        }
        self.views[self.current].top_line = top_line;
        if self.settings.softwrap {
            self.views[self.current].left_col = 0;
        } else if !self.settings.solosidescroll {
            let opts = self.edit_opts();
            let cur = self.doc().cursor;
            let disp = self.display_col_up_to(&self.doc().lines[cur.line], cur.col, &opts);
            let old = self.views[self.current].left_col;
            let new_left = super::united_page_start(disp, old, cols, self.settings.jumpyscrolling);
            self.views[self.current].left_col = new_left;
        }
    }

    pub fn render<W: Write>(&mut self, out: &mut W) -> io::Result<()> {
        let l = self.layout();
        let w = l.width;
        let h = l.height;
        if w < 4 || h < 2 {
            return Ok(());
        }
        self.screen_w = w;
        self.screen_h = h;
        if matches!(self.mode, Mode::Preview) {
            self.build_preview_if_needed(&l);
        }
        let mode_snapshot = self.mode.clone();
        let mut screen = Screen::new(w, h);
        let mut images: Vec<PaintImage> = Vec::new();

        if let Some(y) = l.title_y {
            self.paint_title(&mut screen, &mode_snapshot, y);
        }
        match &mode_snapshot {
            Mode::Preview => self.render_preview_area(&mut screen, &l, &mut images),
            Mode::Help(hs) => self.render_help_area(&mut screen, &l, hs),
            Mode::Browser(b) => self.render_browser_area(&mut screen, &l, b),
            _ => self.render_edit_area(&mut screen, &l),
        }
        if matches!(mode_snapshot, Mode::Edit) && !self.status_is_error {
            let doc = self.doc();
            if doc.cursor.col == 0 {
                if let Some(line) = doc.lines.get(doc.cursor.line) {
                    if line.starts_with('\u{feff}') {
                        self.status = "[ Byte Order Mark ]".into();
                        self.status_is_error = false;
                        self.status_ttl = 1;
                    }
                }
            }
        }
        self.paint_status(&mut screen, &l, &mode_snapshot);
        if let Some(hy) = l.help_y {
            self.paint_help(&mut screen, &l, hy, &mode_snapshot);
        }

        if matches!(self.mode, Mode::Preview) {
            // Graphics are re-emitted every preview frame; clear the screen first.
            self.renderer.invalidate();
        }
        self.renderer.draw(out, &screen)?;
        if !images.is_empty() {
            if let Some(proto) = self.graphics {
                for img in &images {
                    let seq = image_render::emit_image_sequence(proto, &img.block, img.x_cell, img.y_cell);
                    out.write_all(&seq)?;
                }
                out.flush()?;
            }
        }
        Ok(())
    }

    // ----- title bar -----

    fn paint_title(&self, screen: &mut Screen, mode: &Mode, y: u16) {
        let style = self.settings.colors.title;
        screen.fill_row(y, style);
        let cols = screen.width as usize;
        if let Mode::Browser(b) = mode {
            let mut path = b.path.to_string_lossy().to_string();
            if !path.ends_with('/') { path.push('/'); }
            let text = format!("DIR: {}", path);
            let tw = display_width(&text);
            let x = cols.saturating_sub(tw) / 2;
            screen.put_str(x as u16, y, &text, style, cols as u16);
            return;
        }
        if let Mode::Linter(_) = mode {
            let doc = self.doc();
            let path = if doc.filename.as_os_str().is_empty() { "New Buffer".to_string() } else { doc.filename.to_string_lossy().to_string() };
            let text = format!("Linting -- {}", path);
            let tw = display_width(&text);
            let x = cols.saturating_sub(tw) / 2;
            screen.put_str(x as u16, y, &fit_width(&text, cols), style, cols as u16);
            return;
        }
        let w = |s: &str| display_width(s);
        let doc = self.doc();
        let multi = self.more_than_one && matches!(mode, Mode::Edit | Mode::Preview | Mode::Prompt(_) | Mode::ConfirmReplace(_));
        let upperleft = if multi { format!("[{}/{}]", self.current + 1, self.buffers.len()) } else { BRANDING.to_string() };
        let mut prefix = "";
        let path: String;
        let mut state = String::new();
        let mut stateflags_special = false;
        let mut modified_marker = false;
        match mode {
            Mode::Help(_) => {
                path = "Help".to_string();
            }
            Mode::Linter(_) => {
                prefix = "Linting --";
                path = if doc.filename.as_os_str().is_empty() { "New Buffer".into() } else { doc.filename.to_string_lossy().to_string() };
            }
            Mode::Browser(b) => {
                prefix = "DIR:";
                path = b.path.to_string_lossy().to_string();
            }
            Mode::Preview => {
                path = if doc.filename.as_os_str().is_empty() { "New Buffer".into() } else { doc.filename.to_string_lossy().to_string() };
                modified_marker = doc.modified;
                if self.settings.stateflags && !self.settings.view {
                    state = "+.xxxxx".into();
                    stateflags_special = true;
                } else {
                    state = "Preview".into();
                }
            }
            _ => {
                path = if doc.filename.as_os_str().is_empty() { "New Buffer".into() } else { doc.filename.to_string_lossy().to_string() };
                modified_marker = doc.modified;
                if self.settings.view {
                    state = "View".into();
                } else if self.settings.stateflags {
                    state = "+.xxxxx".into();
                    stateflags_special = true;
                } else if doc.modified {
                    state = "Modified".into();
                } else if self.settings.restricted {
                    state = "Restricted".into();
                }
            }
        }
        let verlen0 = w(&upperleft) + 3;
        let prefixlen = if prefix.is_empty() { 0 } else { w(prefix) + 1 };
        let state_w = if stateflags_special { 7 } else { w(&state) };
        let mut statelen = if state.is_empty() { 0 } else { state_w + 2 };
        let pathlen = w(&path) + if !state.is_empty() { 1 } else { 0 };
        let pluglen0 = if state.is_empty() && !stateflags_special && !self.settings.view && !self.settings.restricted { w("Modified") + 3 } else { 0 };
        let mut verlen = verlen0;
        let mut pluglen = pluglen0;
        let total = |v: usize, pl: usize, st: usize, p: usize| v + prefixlen + p + pl + st;
        if total(verlen, pluglen, statelen, pathlen) > cols {
            verlen = 2;
            if total(verlen, pluglen, statelen, pathlen) > cols {
                pluglen = 0;
            }
            if total(verlen, pluglen, statelen, pathlen) > cols {
                verlen = 0;
                statelen = statelen.saturating_sub(2);
            }
        }
        let us = |x: usize, s: &str, max_x: usize, scr: &mut Screen| -> usize {
            if x >= cols {
                return x;
            }
            let max_x = max_x.min(cols);
            let mut cx = x as u16;
            // Fill-style text on the title bar uses the title style for every cell.
            cx = scr.put_str(cx, y, s, style, max_x as u16);
            cx as usize
        };
        let mut path_end = 0usize;
        if total(verlen, pluglen, statelen, pathlen) <= cols {
            if verlen > 2 {
                us(2, &upperleft, cols, screen);
            }
            let inner = cols;
            let offset = if verlen > 0 {
                verlen + (inner.saturating_sub(verlen + pluglen + statelen + prefixlen + pathlen)) / 2
            } else {
                0
            };
            let mut x = offset;
            if !prefix.is_empty() {
                x = us(x, prefix, cols, screen);
                x = us(x, " ", cols, screen);
            }
            path_end = us(x, &path, cols, screen);
        } else if 5 + statelen <= cols {
            let avail = cols.saturating_sub(statelen + 3);
            let tail = tail_fit(&path, avail);
            let x = us(0, "...", cols, screen);
            path_end = us(x, &tail, cols, screen);
        }
        if stateflags_special {
            if modified_marker {
                let x = us(path_end, " *", cols, screen);
                let _ = x;
            }
            let flags = format!(
                "{}{}{}{}{}",
                if self.settings.autoindent { 'I' } else { ' ' },
                if doc.mark.is_some() { 'M' } else { ' ' },
                if self.settings.breaklonglines { 'L' } else { ' ' },
                if self.recording { 'R' } else { ' ' },
                if self.settings.softwrap { 'S' } else { ' ' },
            );
            let x = cols.saturating_sub(7);
            us(x, &flags, cols, screen);
        } else if statelen > 0 {
            if statelen <= cols {
                let x = cols - statelen;
                us(x, &state, cols, screen);
            } else {
                us(0, &state, cols, screen);
            }
        }
    }

    // ----- edit window -----

    fn render_edit_area(&mut self, screen: &mut Screen, l: &Layout) {
        self.ensure_highlight();
        self.ensure_cursor_visible(l);
        let opts = self.edit_opts();
        let cols = self.edit_cols(l);
        let margin = if self.settings.linenumbers { self.margin_width() } else { 0 };
        let text_x = margin as u16;
        let vis = self.visual_rows_for(cols);
        let last_line = self.doc().lines.len().saturating_sub(1);
        let view = self.views[self.current].clone();
        let top_line = view.top_line.min(last_line);
        let start_idx = match vis.iter().position(|r| r.line >= top_line) {
            Some(i) => i,
            None => vis.len().saturating_sub(1),
        };
        let shared_left = if self.settings.softwrap { 0 } else { view.left_col };
        let cur_line = self.doc().cursor.line;
        let cur = self.doc().cursor;
        let cur_disp = self.display_col_up_to(&self.doc().lines[cur_line], cur.col, &opts);
        let selected = self.doc().selected_range();
        let selected_style = self.settings.colors.selected;
        let number_style = self.settings.colors.number;
        let ws_chars: Vec<char> = self.settings.whitespace.chars().collect();
        let ws_tab = ws_chars.first().copied().unwrap_or('»');
        let ws_space = ws_chars.get(1).copied().unwrap_or('·');
        let stripe = self.settings.guidestripe;
        let stripe_style = self.settings.colors.stripe;
        let show_ws = self.show_whitespace;
        let hl = self.highlight.as_ref().map(|c| c.styles.clone()).unwrap_or_default();
        let doc = &self.buffers[self.current];
        let h = l.edit_h as usize;
        for row in 0..h {
            let y = l.edit_top + row as u16;
            let Some(vr) = vis.get(start_idx + row).copied() else { break };
            if margin > 0 {
                for x in 0..margin as u16 {
                    screen.set(x, y, " ", number_style);
                }
                if vr.start == 0 {
                    let num = (vr.line + 1).to_string();
                    let nx = margin.saturating_sub(1).saturating_sub(num.len());
                    screen.put_str(nx as u16, y, &num, number_style, margin as u16);
                    if doc.anchors.get(vr.line).copied().unwrap_or(false) {
                        let ax = if nx > 1 { 0 } else { 0 };
                        screen.put_str(ax as u16, y, "•", number_style, margin as u16);
                    }
                }
            }
            let line = &doc.lines[vr.line];
            let styles = hl.get(vr.line);
            let left_col = if self.settings.softwrap {
                0
            } else if self.settings.solosidescroll {
                if vr.line == cur_line { super::solo_page_start(cur_disp, cols, false) } else { 0 }
            } else {
                shared_left
            };
            paint_segment(
                screen, text_x, y, vr.line, line, vr, styles, selected, selected_style, left_col, cols as usize, &opts,
                show_ws, ws_tab, ws_space, self.settings.softwrap,
            );
            if !self.settings.softwrap {
                let total_w = self.display_col_up_to(line, line.len(), &opts);
                let arrow_style = self.settings.colors.arrow;
                if left_col > 0 && left_col < total_w && (text_x as usize) < screen.width as usize {
                    screen.put_str(text_x, y, "<", arrow_style, text_x + 1);
                }
                if total_w > left_col + cols as usize {
                    let mx = text_x + cols as u16 - 1;
                    if mx < screen.width { screen.put_str(mx, y, ">", arrow_style, mx + 1); }
                }
            }
            if stripe > 0 {
                let sx = text_x as i32 + stripe as i32 - 1 - left_col as i32;
                if sx >= text_x as i32 && sx < (text_x as i32 + cols as i32) && (sx as u16) < screen.width {
                    let idx = y as usize * screen.width as usize + sx as usize;
                    if idx < screen.cells.len() {
                        if let Some(bg) = stripe_style.bg {
                            screen.cells[idx].style.bg = Some(bg);
                        } else {
                            screen.cells[idx].style.reverse = !screen.cells[idx].style.reverse;
                        }
                    }
                }
            }
        }
        // Scroll indicator on the rightmost column.
        if self.settings.indicator && l.edit_h > 1 {
            let total = doc.lines.len().max(1);
            let hh = l.edit_h as usize;
            let bar_len = ((hh * hh) / total.max(hh)).max(1).min(hh);
            let bar_start = (top_line * hh) / total.max(1);
            let x = screen.width - 1;
            for row in 0..hh {
                let y = l.edit_top + row as u16;
                if row >= bar_start && row < bar_start + bar_len {
                    screen.set(x, y, "█", self.settings.colors.scroller.overlay(Style::new().fg(Color::Ansi(8))));
                }
            }
        }
        // Place the terminal cursor.
        let ci = self.cursor_visual_index(&vis);
        if ci >= start_idx && ci < start_idx + h {
            let y = l.edit_top + (ci - start_idx) as u16;
            let cur = doc.cursor;
            let cur_left = if self.settings.softwrap {
                0
            } else if self.settings.solosidescroll {
                super::solo_page_start(cur_disp, cols, false)
            } else {
                shared_left
            };
            let xoff = if self.settings.softwrap {
                let row_start = vis[ci].start.min(cur.col);
                display_width(&doc.lines[cur.line][row_start..cur.col])
            } else {
                self.display_col_up_to(&doc.lines[cur.line], cur.col, &opts).saturating_sub(cur_left)
            };
            let x = (text_x as usize + xoff).min((text_x as usize + cols).saturating_sub(1));
            screen.set_cursor(x as u16, y);
        }
    }

    // ----- preview -----

    fn build_preview_if_needed(&mut self, l: &Layout) {
        let mode = self.image_mode;
        let proto = if matches!(mode, ImageMode::Auto | ImageMode::Graphics) { self.graphics } else { None };
        let avail_w = l.width as usize;
        let avail_h = l.edit_h as usize;
        let dirty = self.preview.dirty
            || self.preview.built_width != avail_w
            || self.preview.built_height != avail_h
            || self.preview.built_mode != Some(mode)
            || self.preview.built_proto != Some(proto);
        if !dirty {
            return;
        }
        let base_dir = {
            let path = &self.doc().filename;
            match path.parent() {
                Some(p) if !p.as_os_str().is_empty() => {
                    if p.is_absolute() { p.to_path_buf() } else { std::env::current_dir().map(|c| c.join(p)).unwrap_or_else(|_| PathBuf::from(".")) }
                }
                _ => std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            }
        };
        let cfg = PreviewConfig {
            width: avail_w.max(20),
            height: avail_h,
            mode,
            graphics: proto,
            base_dir,
            cell_px: image_render::terminal_cell_px(),
        };
        let doc = markdown::render_markdown(&self.doc().text(), &cfg);
        let mut rows = Vec::new();
        for row in doc.rows {
            match row {
                PreviewRow::Line(l) => rows.push(PreviewRowVisual::Line(l)),
                PreviewRow::Image(b) => {
                    let span = b.height_cells.max(1) as usize;
                    rows.push(PreviewRowVisual::ImageTop(b));
                    for _ in 1..span {
                        rows.push(PreviewRowVisual::Spacer);
                    }
                }
            }
        }
        self.preview.rows = rows;
        self.preview.warnings = doc.warnings;
        self.preview.built_width = avail_w;
        self.preview.built_height = avail_h;
        self.preview.built_mode = Some(mode);
        self.preview.built_proto = Some(proto);
        self.preview.dirty = false;
        let max_scroll = self.preview.rows.len().saturating_sub(l.edit_h.max(1) as usize);
        if self.preview.scroll > max_scroll {
            self.preview.scroll = max_scroll;
        }
    }

    fn render_preview_area(&mut self, screen: &mut Screen, l: &Layout, images: &mut Vec<PaintImage>) {
        let h = l.edit_h as usize;
        let max_scroll = self.preview.rows.len().saturating_sub(h.max(1));
        if self.preview.scroll > max_scroll {
            self.preview.scroll = max_scroll;
        }
        let scroll = self.preview.scroll;
        let proto = self.graphics;
        for row in 0..h {
            let y = l.edit_top + row as u16;
            let idx = scroll + row;
            let Some(vr) = self.preview.rows.get(idx).cloned() else { break };
            match vr {
                PreviewRowVisual::Line(line) => {
                    screen.put_line(0, y, &line, l.width);
                }
                PreviewRowVisual::ImageTop(block) => {
                    let fully_visible = idx + block.height_cells.max(1) as usize <= scroll + h;
                    if fully_visible && proto.is_some() {
                        let x = l.width.saturating_sub(block.width_cells) / 2;
                        images.push(PaintImage { block: block.clone(), x_cell: x, y_cell: y });
                    } else {
                        let txt = format!("[ image: {} ({}×{} cells){} ]", block.alt, block.width_cells, block.height_cells, if proto.is_none() { " — no graphics protocol" } else { "" });
                        screen.put_str_clipped(2, y, &txt, Style::new().fg(Color::Ansi(8)).italic(), l.width.saturating_sub(4));
                    }
                }
                PreviewRowVisual::Spacer => {}
            }
        }
    }

    // ----- help & browser areas -----

    fn render_help_area(&self, screen: &mut Screen, l: &Layout, hs: &HelpState) {
        let h = l.edit_h as usize;
        let top = hs.top.min(hs.lines.len().saturating_sub(1));
        for row in 0..h {
            let Some(line) = hs.lines.get(top + row) else { break };
            let y = l.edit_top + row as u16;
            screen.put_str_clipped(0, y, line, Style::new(), l.width);
        }
    }

    fn render_browser_area(&self, screen: &mut Screen, l: &Layout, b: &BrowserState) {
        let h = l.edit_h as usize;
        let margin = if self.settings.linenumbers { self.margin_width() } else { 0 };
        let text_x = margin as u16;
        let cols = self.edit_cols(l);
        let entries = &b.entries;
        let n = entries.len();
        let (ncols, cell_w) = super::browser_grid(entries, cols.max(1));
        let total_rows = (n + ncols.max(1) - 1) / ncols.max(1);
        let sel_row = b.selected / ncols.max(1);
        let mut top = b.col_offset;
        if top >= total_rows { top = 0; }
        if sel_row < top {
            top = sel_row;
        } else if sel_row >= top + h {
            top = sel_row + 1 - h;
        }
        let sel_style = self.settings.colors.selected;
        for r in 0..h {
            let y = l.edit_top + r as u16;
            let row_idx = top + r;
            if row_idx >= total_rows { break; }
            for c in 0..ncols {
                let idx = row_idx * ncols + c;
                if idx >= n { break; }
                let e = &entries[idx];
                let x = text_x as usize + c * cell_w;
                if x >= text_x as usize + cols { break; }
                let cell_max = (x + cell_w).min(text_x as usize + cols);
                let mut style = Style::new();
                if e.is_dir {
                    style = style.fg(Color::Ansi(12)).bold();
                }
                if idx == b.selected {
                    style = style.overlay(sel_style);
                    // Fill the selected cell so the highlight is a solid bar.
                    for xx in x..cell_max.saturating_sub(1) {
                        screen.set(xx as u16, y, " ", Style::new().overlay(sel_style));
                    }
                }
                let meta = super::browser_meta(e);
                let mw = display_width(&meta);
                let meta_x = (x + cell_w).saturating_sub(2 + mw).max(x);
                let name_max = meta_x.saturating_sub(x).max(1);
                let name = fit_width(&e.name, name_max);
                let name_trim = name.trim_end();
                screen.put_str_clipped(x as u16, y, name_trim, style, (x + name_max) as u16);
                if meta_x >= x && meta_x + mw <= cell_max {
                    let meta_style = if idx == b.selected { style.overlay(sel_style) } else { style };
                    screen.put_str_clipped(meta_x as u16, y, &meta, meta_style, (meta_x + mw) as u16);
                }
            }
        }
    }

    // ----- status / prompt / minibar -----

    fn paint_status(&self, screen: &mut Screen, l: &Layout, mode: &Mode) {
        if let Some(sy) = l.status_y {
            self.paint_status_at(screen, sy);
        } else {
            // Zero mode: prompts overlay the bottom row, messages briefly at the bottom.
            let y = l.height - 1;
            match mode {
                Mode::Prompt(p) => {
                    if let PromptKind::SaveConfirm { .. } | PromptKind::SaveAsConfirm { .. } = p.kind {
                        self.paint_save_confirm(screen, y, &p.kind);
                    } else {
                        self.paint_prompt(screen, y, p);
                    }
                }
                Mode::Browser(b) if b.dir_input.is_some() => {
                    if let Some(di) = &b.dir_input {
                        self.paint_prompt_line(screen, y, "Go to directory: ", &di.input, di.cursor, false);
                    }
                }
                Mode::ConfirmReplace(_) => {
                    self.paint_confirm_replace(screen, y);
                }
                _ => {}
            }
        }
    }

    fn paint_status_at(&self, screen: &mut Screen, sy: u16) {
        let cols = screen.width as usize;
        let mode = &self.mode;
        match mode {
            Mode::Prompt(p) => {
                if matches!(p.kind, PromptKind::SaveConfirm { .. } | PromptKind::SaveAsConfirm { .. }) {
                    self.paint_save_confirm(screen, sy, &p.kind);
                } else {
                    self.paint_prompt(screen, sy, p);
                }
            }
            Mode::Browser(b) if b.dir_input.is_some() => {
                if let Some(di) = &b.dir_input {
                    self.paint_prompt_line(screen, sy, "Go to directory: ", &di.input, di.cursor, false);
                }
            }
            Mode::ConfirmReplace(_) => self.paint_confirm_replace(screen, sy),
            Mode::Preview => {
                if !self.status.is_empty() {
                    self.paint_message(screen, sy, &self.status, self.status_is_error);
                } else {
                    let proto = match (&self.image_mode, self.graphics) {
                        (ImageMode::Off, _) | (ImageMode::Blocks, _) => String::new(),
                        (_, Some(p)) => format!(" ({})", image_render::protocol_label(p)),
                        (_, None) => String::new(),
                    };
                    let info = format!(
                        "[ Markdown preview · {} rows · images: {}{} · M-1 to edit ]",
                        self.preview.rows.len(),
                        self.image_mode.label(),
                        proto
                    );
                    let w = display_width(&info);
                    let x = cols.saturating_sub(w) / 2;
                    screen.put_str_clipped(x as u16, sy, &info, self.settings.colors.status, cols as u16);
                }
            }
            _ => {
                if !self.status.is_empty() {
                    self.paint_message(screen, sy, &self.status, self.status_is_error);
                } else if self.settings.minibar {
                    self.paint_minibar(screen, sy);
                } else if self.settings.constantshow {
                    let info = self.cursor_info_string();
                    self.paint_message(screen, sy, &info, false);
                }
            }
        }
    }

    fn paint_message(&self, screen: &mut Screen, y: u16, msg: &str, is_error: bool) {
        let cols = screen.width as usize;
        let style = if is_error { self.settings.colors.error } else { self.settings.colors.status };
        let w = display_width(msg);
        let text = if w > cols { fit_width(msg, cols) } else { msg.to_string() };
        let tw = display_width(&text);
        let x = cols.saturating_sub(tw) / 2;
        screen.put_str_clipped(x as u16, y, &text, style, cols as u16);
    }

    fn paint_save_confirm(&self, screen: &mut Screen, y: u16, kind: &PromptKind) {
        let style = self.settings.colors.prompt.unwrap_or(self.settings.colors.title);
        screen.fill_row(y, style);
        let text = match kind {
            PromptKind::SaveAsConfirm { .. } => "Save file under DIFFERENT NAME?",
            _ => "Save modified buffer?",
        };
        screen.put_str_clipped(0, y, text, style, screen.width);
        screen.hide_cursor();
    }

    fn paint_confirm_replace(&self, screen: &mut Screen, y: u16) {
        let style = self.settings.colors.prompt.unwrap_or(self.settings.colors.title);
        screen.fill_row(y, style);
        let text = "Replace this instance?";
        screen.put_str_clipped(0, y, text, style, screen.width);
        screen.hide_cursor();
    }

    fn paint_prompt(&self, screen: &mut Screen, y: u16, p: &Prompt) {
        let label = p.label();
        self.paint_prompt_line(screen, y, &label, &p.input, p.cursor, true);
    }

    fn paint_prompt_line(&self, screen: &mut Screen, y: u16, label: &str, input: &str, cursor: usize, show_cursor: bool) {
        let style = self.settings.colors.prompt.unwrap_or(self.settings.colors.title);
        screen.fill_row(y, style);
        let cols = screen.width as usize;
        let label_w = display_width(label);
        let avail = cols.saturating_sub(label_w);
        screen.put_str_clipped(0, y, &fit_width(label, cols), style, cols as u16);
        let (visible, cursor_cells) = prompt_window(input, cursor, avail);
        if avail > 0 {
            screen.put_str_clipped(label_w as u16, y, &visible, style, cols as u16);
        }
        if show_cursor {
            let x = (label_w + cursor_cells).min(cols.saturating_sub(1));
            screen.set_cursor(x as u16, y);
        } else {
            screen.hide_cursor();
        }
    }

    fn paint_minibar(&self, screen: &mut Screen, y: u16) {
        let cols = screen.width as usize;
        let style = self.settings.colors.mini.unwrap_or(self.settings.colors.title);
        screen.fill_row(y, style);
        let doc = self.doc();
        let opts = self.edit_opts();
        let name = if doc.filename.as_os_str().is_empty() { "(nameless)".to_string() } else { doc.filename.to_string_lossy().to_string() };
        let namewidth = display_width(&name);
        let padding = if namewidth + 19 > cols { 0 } else { 2 };
        let mut curx = 0usize;
        if cols > 4 {
            curx = padding;
            if namewidth > cols.saturating_sub(2) {
                curx = screen.put_str(curx as u16, y, "...", style, cols as u16) as usize;
                let from_col = namewidth + 5 - cols;
                let tail = slice_display_cols(&name, from_col, cols.saturating_sub(5));
                curx = screen.put_str(curx as u16, y, &tail, style, cols as u16) as usize;
            } else {
                let shown = slice_display_cols(&name, 0, cols.saturating_sub(2));
                curx = screen.put_str(curx as u16, y, &shown, style, cols as u16) as usize;
            }
            let mark = if doc.modified { " *" } else { "  " };
            curx = screen.put_str(curx as u16, y, mark, style, cols as u16) as usize;
        }
        let location = format!("{},{}", doc.cursor.line + 1, doc.cursor_display_col(&opts) + 1);
        let placewidth = display_width(&location);
        let mut tallywidth = 0usize;
        if self.rows_report && cols > 35 {
            let count = doc.lines.len() - if doc.lines.last().map(|l| l.is_empty()).unwrap_or(false) { 1 } else { 0 };
            let phrase = if doc.format == crate::document::FileFormat::Dos {
                if count == 1 { format!(" ({} line, DOS)", count) } else { format!(" ({} lines, DOS)", count) }
            } else if count == 1 {
                format!(" ({} line)", count)
            } else {
                format!(" ({} lines)", count)
            };
            let tw = display_width(&phrase);
            if namewidth + tw + 11 < cols {
                screen.put_str(curx as u16, y, &phrase, style, cols as u16);
                tallywidth = tw;
            }
        } else if self.more_than_one && cols > 35 {
            let ranking = format!(" [{}/{}]", self.current + 1, self.buffers.len());
            let rw = display_width(&ranking);
            if namewidth + placewidth + rw + 32 < cols {
                screen.put_str(curx as u16, y, &ranking, style, cols as u16);
            }
        }
        if self.settings.constantshow && namewidth + tallywidth + placewidth + 32 < cols {
            let x = cols.saturating_sub(27 + placewidth);
            screen.put_str(x as u16, y, &location, style, cols as u16);
        }
        if self.settings.constantshow && namewidth + tallywidth + 28 < cols {
            let line = &doc.lines[doc.cursor.line];
            let byte = doc.cursor.col.min(line.len());
            let cur_ch = line[byte..].chars().next();
            let hex = match cur_ch {
                None => {
                    if doc.cursor.line + 1 < doc.lines.len() { "U+000A".to_string() } else { "  ----".to_string() }
                }
                Some(c) => format!("U+{:04X}", c as u32),
            };
            let x = cols.saturating_sub(23);
            screen.put_str(x as u16, y, &hex, style, cols as u16);
        }
        if self.settings.stateflags && namewidth + tallywidth + 14 + 2 * padding < cols {
            let flags = format!(
                "{}{}{}{}{}",
                if self.settings.autoindent { 'I' } else { ' ' },
                if doc.mark.is_some() { 'M' } else { ' ' },
                if self.settings.breaklonglines { 'L' } else { ' ' },
                if self.recording { 'R' } else { ' ' },
                if self.settings.softwrap { 'S' } else { ' ' },
            );
            let x = cols.saturating_sub(11 + padding);
            screen.put_str(x as u16, y, &flags, style, cols as u16);
        }
        if doc.anchors.get(doc.cursor.line).copied().unwrap_or(false) && namewidth + 7 < cols {
            let x = cols.saturating_sub(5 + padding);
            screen.put_str(x as u16, y, "\u{2020}", style, cols as u16);
        }
        if namewidth + 6 < cols {
            let pct = 100 * (doc.cursor.line + 1) / doc.lines.len().max(1);
            let text = format!("{:3}%", pct);
            let x = cols.saturating_sub(4 + padding);
            screen.put_str(x as u16, y, &text, style, cols as u16);
        }
    }

    // ----- bottom help lines -----

    pub(super) fn help_spec(&self, mode: &Mode) -> Option<(&'static [(&'static str, &'static str)], &'static [(&'static str, &'static str)], usize, bool)> {
        let modern = self.keymap.is_modern();
        let spec = match mode {
            Mode::ConfirmReplace(_) => return None,
            Mode::Prompt(p) if matches!(p.kind, PromptKind::SaveConfirm { .. } | PromptKind::SaveAsConfirm { .. }) => return None,
            Mode::Help(_) => if modern { (MODERN_HELP_HELP_1, MODERN_HELP_HELP_2, 6, true) } else { (HELP_HELP_1, HELP_HELP_2, 6, true) },
            Mode::Browser(b) => {
                if b.dir_input.is_some() {
                    if modern { (MODERN_DIR_INPUT_HELP_1, DIR_INPUT_HELP_2, 1, false) } else { (DIR_INPUT_HELP_1, DIR_INPUT_HELP_2, 1, false) }
                } else if modern {
                    (MODERN_BROWSER_HELP_1, MODERN_BROWSER_HELP_2, 6, true)
                } else {
                    (BROWSER_HELP_1, BROWSER_HELP_2, 6, true)
                }
            }
            Mode::Linter(_) => (LINTER_HELP_1, LINTER_HELP_2, 2, false),
            Mode::Preview => (PREVIEW_HELP_1, PREVIEW_HELP_2, 4, false),
            Mode::Prompt(p) => match &p.kind {
                PromptKind::WhereIs { .. } => if modern { (MODERN_SEARCH_HELP_1, SEARCH_HELP_2, 4, false) } else { (SEARCH_HELP_1, SEARCH_HELP_2, 4, false) },
                PromptKind::ReplaceWith { .. } => if modern { (MODERN_REPLACEWITH_HELP_1, REPLACEWITH_HELP_2, 2, false) } else { (REPLACEWITH_HELP_1, REPLACEWITH_HELP_2, 2, false) },
                PromptKind::GoToLine { text_mode, .. } => {
                    if *text_mode { (SEARCH_HELP_1, SEARCH_HELP_2, 4, false) } else if modern { (MODERN_GOTO_HELP_1, GOTO_HELP_2, 3, false) } else { (GOTO_HELP_1, GOTO_HELP_2, 3, false) }
                }
                PromptKind::WriteFile { .. } => if modern { (MODERN_WRITE_HELP_1, WRITE_HELP_2, 4, false) } else { (WRITE_HELP_1, WRITE_HELP_2, 4, false) },
                PromptKind::ReadFile { .. } => if modern { (MODERN_READ_HELP_1, READ_HELP_2, 3, false) } else { (READ_HELP_1, READ_HELP_2, 3, false) },
                PromptKind::Execute { .. } => if modern { (MODERN_EXEC_HELP_1, EXEC_HELP_2, 6, false) } else { (EXEC_HELP_1, EXEC_HELP_2, 6, false) },
                PromptKind::SaveConfirm { .. } | PromptKind::SaveAsConfirm { .. } => return None,
            },
            Mode::Edit => if modern { (MODERN_MAIN_HELP_1, MODERN_MAIN_HELP_2, 6, true) } else { (MAIN_HELP_1, MAIN_HELP_2, 6, true) },
        };
        Some(spec)
    }

    fn paint_help(&self, screen: &mut Screen, l: &Layout, hy: u16, mode: &Mode) {
        let cols = l.width as usize;
        let key_style = self.settings.colors.key;
        let func_style = self.settings.colors.function;
        if let Mode::ConfirmReplace(_) = mode {
            paint_entry(screen, hy, 1, "Y", "Yes", cols, key_style, func_style);
            paint_entry(screen, hy, 17, "A", "All", cols, key_style, func_style);
            paint_entry(screen, hy + 1, 1, "N", "No", cols, key_style, func_style);
            paint_entry(screen, hy + 1, 16, "^C", "Cancel", cols, key_style, func_style);
            return;
        }
        if let Mode::Prompt(p) = mode {
            if matches!(p.kind, PromptKind::SaveConfirm { .. } | PromptKind::SaveAsConfirm { .. }) {
                // nano's Y/N/C menu.
                paint_entry(screen, hy, 1, "Y", "Yes", cols, key_style, func_style);
                paint_entry(screen, hy + 1, 1, "N", "No", (16).min(cols), key_style, func_style);
                paint_entry(screen, hy + 1, 16, "^C", "Cancel", cols, key_style, func_style);
                return;
            }
        }
        let (row1, row2, per_row_orig, main_style) = self.help_spec(mode).unwrap();
        let step;
        let per_row = if main_style {
            let pr = if cols >= 78 {
                (cols / 13).min(7).max(1)
            } else if cols >= 55 {
                5.min((cols / 10).max(1))
            } else if cols >= 30 {
                (cols / 10).max(1)
            } else {
                3.min((cols / 7).max(1))
            };
            step = if cols >= 78 { 13 } else { (cols / pr).max(1) };
            pr
        } else {
            step = (cols / per_row_orig.max(1)).max(1);
            per_row_orig
        };
        let is_main_menu = matches!(mode, Mode::Edit);
        for (ry, row) in [(hy, row1), (hy + 1, row2)] {
            if ry >= l.height {
                continue;
            }
            for i in 0..per_row {
                let Some((key, raw_label)) = row.get(i) else { break };
                let label = if is_main_menu && ry == hy + 1 && i == 0 && self.buffers.len() > 1 { "Close" } else { *raw_label };
                let x = i * step;
                let max_x = if i + 1 == per_row { cols } else { ((i + 1) * step).min(cols) };
                paint_entry(screen, ry, x, key, label, max_x, key_style, func_style);
            }
        }
    }
}

pub(super) fn help_grid(cols: usize, per_row: usize, main_style: bool) -> (usize, usize) {
    if main_style {
        let pr = if cols >= 78 {
            (cols / 13).min(7).max(1)
        } else if cols >= 55 {
            5.min((cols / 10).max(1))
        } else if cols >= 30 {
            (cols / 10).max(1)
        } else {
            3.min((cols / 7).max(1))
        };
        let step = if cols >= 78 { 13 } else { (cols / pr).max(1) };
        (pr, step)
    } else {
        let pr = per_row.max(1);
        (pr, (cols / pr).max(1))
    }
}

fn paint_entry(screen: &mut Screen, y: u16, x: usize, key: &str, label: &str, max_x: usize, key_style: Style, func_style: Style) {
    if x >= max_x || y >= screen.height || x >= screen.width as usize {
        return;
    }
    let limit = max_x.min(screen.width as usize) as u16;
    let mut cx = x as u16;
    let kw = display_width(key) as u16;
    let key_fit = fit_width(key, kw as usize);
    cx = screen.put_str(cx, y, &key_fit, key_style, limit);
    if cx < limit {
        cx = screen.put_str(cx, y, " ", Style::new(), limit);
    }
    if cx < limit {
        let _ = screen.put_str(cx, y, label, func_style, limit);
    }
}

fn slice_display_cols(s: &str, start_col: usize, span: usize) -> String {
    let mut out = String::new();
    let mut col = 0usize;
    let mut used = 0usize;
    for g in s.graphemes(true) {
        let gw = display_width(g);
        if col + gw <= start_col {
            col += gw;
            continue;
        }
        if col < start_col {
            // Started in the middle of a wide grapheme.
            let remain = col + gw - start_col;
            if used + remain > span { break; }
            out.push_str(g);
            used += remain;
            col += gw;
            continue;
        }
        if used + gw > span {
            break;
        }
        out.push_str(g);
        used += gw;
        col += gw;
    }
    out
}

fn tail_fit(s: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    if display_width(s) <= width {
        return s.to_string();
    }
    let mut tail: Vec<&str> = Vec::new();
    let mut w = 0usize;
    for g in s.graphemes(true).rev() {
        let gw = display_width(g);
        if w + gw > width.saturating_sub(3) {
            break;
        }
        tail.push(g);
        w += gw;
    }
    tail.reverse();
    format!("...{}", tail.concat())
}

/// Compute the visible input window for a prompt so the cursor stays visible.
fn prompt_window(input: &str, cursor: usize, avail: usize) -> (String, usize) {
    if avail == 0 {
        return (String::new(), 0);
    }
    let chars: Vec<char> = input.chars().collect();
    let cursor = cursor.min(chars.len());
    let cw = |c: char| unicode_width::UnicodeWidthChar::width(c).unwrap_or(0).max(1);
    // Start at the cursor and walk backwards while the text still fits, leaving
    // one column for the cursor itself.
    let budget = avail.saturating_sub(1).max(1);
    let mut start = cursor;
    let mut w = 0usize;
    while start > 0 {
        let cwv = cw(chars[start - 1]);
        if w + cwv > budget {
            break;
        }
        w += cwv;
        start -= 1;
    }
    // Then extend forwards from the cursor within the remaining budget.
    let mut end = cursor;
    let mut cur_off = display_width(&chars[start..cursor].iter().collect::<String>());
    let mut w2 = cur_off;
    while end < chars.len() {
        let cwv = cw(chars[end]);
        if w2 + cwv > avail.saturating_sub(1).max(avail.saturating_sub(1)) {
            break;
        }
        if w2 + cwv > avail.saturating_sub(1).max(1) && avail > 1 {
            break;
        }
        w2 += cwv;
        end += 1;
    }
    if cursor == start && cur_off == 0 && avail > 0 {
        cur_off = 0;
    }
    let _ = &mut cur_off;
    let cur_off = display_width(&chars[start..cursor].iter().collect::<String>());
    (chars[start..end].iter().collect(), cur_off)
}

/// Paint one logical line segment with syntax styles, selection, whitespace
/// markers and horizontal scrolling.
#[allow(clippy::too_many_arguments)]
fn paint_segment(
    screen: &mut Screen,
    text_x: u16,
    y: u16,
    line_idx: usize,
    line: &str,
    vr: VisRow,
    styles: Option<&Vec<Style>>,
    selected: Option<(Pos, Pos)>,
    selected_style: Style,
    left_col: usize,
    cols: usize,
    opts: &EditOpts,
    show_ws: bool,
    ws_tab: char,
    ws_space: char,
    softwrap: bool,
) {
    let text_end = text_x as usize + cols;
    let mut disp = 0usize;
    let mut char_idx = 0usize;
    let seg_end = vr.end.min(line.len());
    for (byte, ch) in line.char_indices() {
        if byte >= seg_end {
            break;
        }
        if byte < vr.start {
            // Keep the logical character index for styles/selection. On a
            // soft-wrapped continuation row, columns restart at the left edge.
            if !softwrap {
                let w = char_width(ch, disp, opts);
                disp += w;
            }
            char_idx += 1;
            continue;
        }
        let mut w = char_width(ch, disp, opts);
        // Combining marks attach to the previous cell and take no width.
        let raw_w = if ch == '\t' { 1 } else if ch.is_control() { 2 } else { unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0) };
        if raw_w == 0 {
            let sx = text_x as i32 + disp as i32 - 1 - left_col as i32;
            if sx >= text_x as i32 && (sx as usize) < text_end && (sx as usize) < screen.width as usize {
                let idx = y as usize * screen.width as usize + sx as usize;
                if idx < screen.cells.len() {
                    screen.cells[idx].symbol.push(ch);
                }
            }
            char_idx += 1;
            continue;
        }
        if raw_w == 2 && ch != '\t' && !ch.is_control() {
            w = 2;
        }
        let mut style = styles.and_then(|s| s.get(char_idx)).copied().unwrap_or_default();
        if let Some((a, b)) = selected {
            let p = Pos { line: line_idx, col: byte };
            if p >= a && p < b {
                style = style.overlay(selected_style);
            }
        }
        let sx_i = text_x as i32 + disp as i32 - left_col as i32;
        let sx = sx_i.max(0) as usize;
        if ch == '\t' {
            for k in 0..w {
                let x = text_x as i32 + (disp + k) as i32 - left_col as i32;
                if x >= text_x as i32 && (x as usize) < text_end && (x as usize) < screen.width as usize {
                    let sym = if show_ws && k == 0 { ws_tab.to_string() } else { " ".to_string() };
                    screen.put_str(x as u16, y, &sym, style, (x + 1) as u16);
                }
            }
        } else if ch == ' ' {
            if sx >= text_x as usize && sx < text_end {
                let sym = if show_ws { ws_space.to_string() } else { " ".to_string() };
                screen.put_str(sx as u16, y, &sym, style, (sx + 1) as u16);
            }
        } else if ch.is_control() {
            if sx >= text_x as usize && sx + 2 <= text_end {
                let vis = if (ch as u32) < 32 { ((ch as u8) + 64) as char } else { '?' };
                screen.put_str(sx as u16, y, "^", style, (sx + 1) as u16);
                screen.put_str((sx + 1) as u16, y, &vis.to_string(), style, (sx + 2) as u16);
            }
        } else {
            let sw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(1).max(1);
            if sx_i >= text_x as i32 && sx + sw <= text_end && sx < screen.width as usize {
                let sym = ch.to_string();
                screen.put_str(sx as u16, y, &sym, style, (sx + sw) as u16);
            } else if sx_i < text_x as i32 && sx_i + sw as i32 > text_x as i32 {
                // Partially scrolled-off wide character: leave blank cells.
            }
        }
        if disp.saturating_sub(left_col) >= cols && sx_i >= text_end as i32 {
            break;
        }
        disp += w;
        char_idx += 1;
    }
    let _ = line;
    let _ = line_idx;
}
