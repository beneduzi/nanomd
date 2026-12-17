//! Interactive nano-compatible editor state machine.

mod render;

use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicI32, AtomicPtr, Ordering};
use std::time::Instant;

use crossterm::cursor::{Hide, Show};
use crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers,
};
use crossterm::execute;
use crossterm::terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen};

use crate::config::{Config, SyntaxDef};
use crate::document::{CutBuffer, CutOutcome, Document, EditOpts, FileFormat, Pos};
use crate::image_render;
use crate::keys::{self, Action, BoundBinding, KeyMaps, Menu};
use crate::options::{Cli, FileArg};
use crate::preview::{GraphicsProtocol, ImageBlock, ImageMode, Line};
use crate::settings::Settings;
use crate::style::Style;
use crate::syntax;
use crate::ui::{display_width, Renderer};

pub const BRANDING: &str = "GNU nano 9.4";
static EMERGENCY_APP: AtomicPtr<App> = AtomicPtr::new(std::ptr::null_mut());
static ORIG_TERMIOS_PTR: AtomicPtr<libc::termios> = AtomicPtr::new(std::ptr::null_mut());
static SIGNAL_STABS: AtomicI32 = AtomicI32::new(0);


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryKind {
    None,
    Search,
    Replace,
    Execute,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseThen {
    ExitOrClose,
}

#[derive(Debug, Clone)]
pub enum PromptKind {
    WhereIs { regex: bool, case_sensitive: bool, backwards: bool, replace: bool },
    ReplaceWith { find: String, regex: bool, case_sensitive: bool, backwards: bool },
    GoToLine { text_mode: bool, regex: bool, case_sensitive: bool, backwards: bool },
    WriteFile { dos: bool, append: bool, prepend: bool, backup: bool },
    ReadFile { new_buffer: bool, noconvert: bool },
    Execute { new_buffer: bool, pipe: bool, insert_output: bool },
    SaveConfirm { then: CloseThen },
    SaveAsConfirm { path: String, dos: bool, append: bool, prepend: bool, backup: bool },
}

impl PromptKind {
    fn history_kind(&self) -> HistoryKind {
        match self {
            PromptKind::WhereIs { .. } | PromptKind::GoToLine { .. } => HistoryKind::Search,
            PromptKind::ReplaceWith { .. } => HistoryKind::Replace,
            PromptKind::Execute { .. } => HistoryKind::Execute,
            _ => HistoryKind::None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Prompt {
    pub kind: PromptKind,
    pub input: String,
    /// Cursor position as a character index into `input`.
    pub cursor: usize,
    pub hist_index: Option<usize>,
    pub saved_input: String,
    pub from_dir: String,
}

impl Prompt {
    fn new(kind: PromptKind, input: String, from_dir: String) -> Self {
        let cursor = input.chars().count();
        Self { kind, input, cursor, hist_index: None, saved_input: String::new(), from_dir }
    }

    pub fn label(&self) -> String {
        fn tags(flags: &[&str]) -> String {
            flags.iter().map(|f| format!(" [{}]", f)).collect::<Vec<_>>().join("")
        }
        match &self.kind {
            PromptKind::WhereIs { regex, case_sensitive, backwards, replace } => {
                let mut flags = Vec::new();
                if *case_sensitive { flags.push("Case sensitive"); }
                if *regex { flags.push("Reg.exp."); }
                if *backwards { flags.push("Backwards"); }
                let base = if *replace { "Search (to replace)" } else { "Search" };
                format!("{}{}: ", base, tags(&flags))
            }
            PromptKind::ReplaceWith { .. } => "Replace with: ".to_string(),
            PromptKind::GoToLine { text_mode, regex, case_sensitive, backwards } => {
                if *text_mode {
                    let mut flags = Vec::new();
                    if *case_sensitive { flags.push("Case sensitive"); }
                    if *regex { flags.push("Reg.exp."); }
                    if *backwards { flags.push("Backwards"); }
                    format!("Search{}: ", tags(&flags))
                } else {
                    "Enter line number, column number: ".to_string()
                }
            }
            PromptKind::WriteFile { dos, append, prepend, backup } => {
                let base = if *append {
                    "Append to File"
                } else if *prepend {
                    "Prepend to File"
                } else {
                    "Write to File"
                };
                let mut flags = Vec::new();
                if *dos { flags.push("DOS Format"); }
                if *backup { flags.push("Backup"); }
                format!("{}{}: ", base, tags(&flags))
            }
            PromptKind::ReadFile { new_buffer, noconvert } => {
                let base = match (*new_buffer, *noconvert) {
                    (true, true) => "File to read unconverted into new buffer".to_string(),
                    (true, false) => "File to read into new buffer".to_string(),
                    (false, true) => "File to insert unconverted".to_string(),
                    (false, false) => "File to insert".to_string(),
                };
                format!("{} [from {}]: ", base, self.from_dir)
            }
            PromptKind::Execute { new_buffer, pipe, insert_output: _ } => {
                let base = if *new_buffer { "Command to execute in new buffer" } else { "Command to execute" };
                if *pipe { format!("{}: |", base) } else { format!("{}: ", base) }
            }
            PromptKind::SaveConfirm { .. } => "Save modified buffer?".to_string(),
            PromptKind::SaveAsConfirm { .. } => "Save file under DIFFERENT NAME?".to_string(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct BrowserEntry {
    pub name: String,
    pub is_dir: bool,
    pub is_parent: bool,
    pub size: u64,
}

#[derive(Debug, Clone)]
pub struct BrowserDirInput {
    pub input: String,
    pub cursor: usize,
}

#[derive(Debug, Clone)]
pub struct BrowserState {
    pub path: PathBuf,
    pub entries: Vec<BrowserEntry>,
    pub selected: usize,
    pub col_offset: usize,
    pub return_prompt: Prompt,
    pub dir_input: Option<BrowserDirInput>,
    pub pending_search: Option<(String, bool, bool, bool)>, // unused placeholder for compatibility
}

#[derive(Debug, Clone)]
pub struct HelpState {
    pub lines: Vec<String>,
    pub top: usize,
    pub search: Option<String>,
    pub last_search: String,
}

#[derive(Debug, Clone)]
pub struct ReplaceState {
    pub find: String,
    pub replace: String,
    pub regex: bool,
    pub case_sensitive: bool,
    pub backwards: bool,
    pub next_from: Pos,
    pub start: Pos,
    pub wrapped: bool,
    pub had_match: bool,
    pub count: usize,
    pub current_match: Option<(Pos, Pos)>,
    pub started: bool,
}

#[derive(Debug, Clone)]
pub struct LinterMsg {
    pub line: usize,
    pub col: usize,
    pub msg: String,
}

#[derive(Debug, Clone)]
pub struct LinterState {
    pub messages: Vec<LinterMsg>,
    pub index: usize,
}

#[derive(Debug, Clone)]
pub enum Mode {
    Edit,
    Preview,
    Help(HelpState),
    Linter(LinterState),
    Prompt(Prompt),
    Browser(BrowserState),
    ConfirmReplace(ReplaceState),
}

#[derive(Debug, Clone, Default)]
pub struct ViewState {
    pub top_line: usize,
    pub left_col: usize,
}

#[derive(Debug, Clone)]
pub struct VerbatimState {
    pub digits: String,
}

/// A visual row of the preview: images occupy their top row plus spacer rows.
#[derive(Debug, Clone)]
pub enum PreviewRowVisual {
    Line(Line),
    ImageTop(ImageBlock),
    Spacer,
}

#[derive(Debug, Clone)]
pub struct PreviewState {
    pub scroll: usize,
    pub rows: Vec<PreviewRowVisual>,
    pub warnings: Vec<String>,
    pub dirty: bool,
    pub built_width: usize,
    pub built_height: usize,
    pub built_mode: Option<ImageMode>,
    pub built_proto: Option<Option<GraphicsProtocol>>,
    pub doc_rows: usize,
}

impl Default for PreviewState {
    fn default() -> Self {
        Self {
            scroll: 0,
            rows: Vec::new(),
            warnings: Vec::new(),
            dirty: true,
            built_width: 0,
            built_height: 0,
            built_mode: None,
            built_proto: None,
            doc_rows: 0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PaintImage {
    pub block: ImageBlock,
    pub x_cell: u16,
    pub y_cell: u16,
}

pub struct Layout {
    pub width: u16,
    pub height: u16,
    pub title_y: Option<u16>,
    pub edit_top: u16,
    pub edit_h: u16,
    pub status_y: Option<u16>,
    pub help_y: Option<u16>,
    pub help_h: u16,
}

#[derive(Debug, Clone)]
pub(crate) struct HighlightCache {
    edit_counter: u64,
    buffer: usize,
    no_syntax: bool,
    forced: Option<String>,
    syntax_comment: Option<String>,
    linter: Option<String>,
    formatter: Option<String>,
    styles: Vec<Vec<Style>>,
}

#[derive(Debug, Clone)]
pub struct PositionEntry {
    pub path: PathBuf,
    pub line: usize,
    pub col: usize,
    pub anchors: Vec<usize>,
}

pub struct App {
    pub settings: Settings,
    pub syntaxes: Vec<SyntaxDef>,
    pub keymap: KeyMaps,
    pub buffers: Vec<Document>,
    pub current: usize,
    pub views: Vec<ViewState>,
    pub locks: Vec<Option<PathBuf>>,
    pub cutbuffer: CutBuffer,
    pub mode: Mode,
    pub running: bool,
    pub exit_code: i32,
    pub screen_w: u16,
    pub screen_h: u16,
    pub renderer: Renderer,
    pub status: String,
    pub status_is_error: bool,
    pub status_ttl: u32,
    pub edit_counter: u64,
    pub show_whitespace: bool,
    pub mark_from_shift: bool,
    pub(crate) highlight: Option<HighlightCache>,
    pub search_history: Vec<String>,
    pub replace_history: Vec<String>,
    pub execute_history: Vec<String>,
    pub positions: Vec<PositionEntry>,
    pub search: SearchSettings,
    pub last_replace: String,
    pub recording: bool,
    pub recorded: Vec<KeyEvent>,
    pub previous_macro: Vec<KeyEvent>,
    pub macro_playing: bool,
    pub macro_depth: usize,
    pub macro_abort: bool,
    pub foretext: String,
    pub verbatim: Option<VerbatimState>,
    pub image_mode: ImageMode,
    pub graphics: Option<GraphicsProtocol>,
    pub preview: PreviewState,
    pub confirm_needed_after_save: Option<CloseThen>,
    pub last_click: Option<(u16, u16, Instant)>,
    pub rows_report: bool,
    pub cycle_aim: u8,
    pub center_on_restore: bool,
    pub write_backup_persist: bool,
    pub more_than_one: bool,
}

#[derive(Debug, Clone)]
pub struct SearchSettings {
    pub last: String,
    pub regex: bool,
    pub case_sensitive: bool,
    pub backwards: bool,
}

impl SearchSettings {
    fn from_settings(s: &Settings) -> Self {
        Self { last: String::new(), regex: s.regexp, case_sensitive: s.casesensitive, backwards: false }
    }
}

fn absolute_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else if let Ok(cwd) = std::env::current_dir() {
        cwd.join(path)
    } else {
        path.to_path_buf()
    }
}

fn lock_path_for(path: &Path) -> PathBuf {
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from("."));
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "buffer".into());
    parent.join(format!(".{}.swp", name))
}

fn state_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if let Some(h) = &home {
        let legacy = h.join(".nano");
        if legacy.is_dir() {
            return Some(legacy);
        }
    }
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
        let dir = PathBuf::from(xdg).join("nano");
        let _ = std::fs::create_dir_all(&dir);
        return Some(dir);
    }
    if let Some(h) = home {
        let dir = h.join(".local/share/nano");
        let _ = std::fs::create_dir_all(&dir);
        return Some(dir);
    }
    None
}

fn load_history_file(name: &str) -> Vec<String> {
    let Some(dir) = state_dir() else { return Vec::new() };
    match std::fs::read_to_string(dir.join(name)) {
        Ok(text) => text.lines().map(|l| l.trim_end_matches('\r').to_string()).filter(|l| !l.is_empty()).collect(),
        Err(_) => Vec::new(),
    }
}

fn save_history_file(name: &str, items: &[String]) {
    let Some(dir) = state_dir() else { return };
    let _ = std::fs::create_dir_all(&dir);
    let start = items.len().saturating_sub(100);
    let mut text = items[start..].join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    let _ = std::fs::write(dir.join(name), text);
}

fn load_positions() -> Vec<PositionEntry> {
    let Some(dir) = state_dir() else { return Vec::new() };
    let Ok(text) = std::fs::read_to_string(dir.join("filepos_history")) else { return Vec::new() };
    let mut out = Vec::new();
    for line in text.lines() {
        let mut parts = line.rsplitn(3, ' ');
        let col = parts.next().and_then(|s| s.parse::<usize>().ok());
        let ln = parts.next().and_then(|s| s.parse::<usize>().ok());
        let head = parts.next();
        if let (Some(head), Some(ln), Some(col)) = (head, ln, col) {
            // Anchors (if any) are written as line numbers separated by spaces
            // before the absolute filename.
            let mut anchors = Vec::new();
            let mut rest = head;
            while !rest.starts_with('/') {
                let Some((tok, tail)) = rest.split_once(' ') else { break };
                if let Ok(n) = tok.parse::<usize>() {
                    anchors.push(n);
                    rest = tail;
                } else {
                    break;
                }
            }
            out.push(PositionEntry { path: PathBuf::from(rest), line: ln, col, anchors });
        }
    }
    out
}

fn save_positions(positions: &[PositionEntry]) {
    let Some(dir) = state_dir() else { return };
    let _ = std::fs::create_dir_all(&dir);
    let start = positions.len().saturating_sub(200);
    let mut text = String::new();
    for entry in &positions[start..] {
        for a in &entry.anchors {
            text.push_str(&format!("{} ", a));
        }
        text.push_str(&format!("{} {} {}\n", entry.path.display(), entry.line, entry.col));
    }
    let _ = std::fs::write(dir.join("filepos_history"), text);
}

fn push_history(list: &mut Vec<String>, value: &str) {
    if value.is_empty() {
        return;
    }
    if let Some(pos) = list.iter().position(|s| s == value) {
        list.remove(pos);
    }
    list.push(value.to_string());
}

fn byte_index(input: &str, char_idx: usize) -> usize {
    input.char_indices().nth(char_idx).map(|(i, _)| i).unwrap_or(input.len())
}

fn char_len(input: &str) -> usize {
    input.chars().count()
}

fn line_phrase(n: usize) -> String {
    format!("{} {}", n, if n == 1 { "line" } else { "lines" })
}

fn output_line_count(s: &str) -> usize {
    if s.is_empty() { 0 } else if s.ends_with('\n') { s.matches('\n').count() } else { s.matches('\n').count() + 1 }
}

fn reported_lines(doc: &Document) -> usize {
    let trailing_empty = doc.lines.last().map(|l| l.is_empty()).unwrap_or(false) && doc.lines.len() >= 1;
    if trailing_empty { doc.lines.len() - 1 } else { doc.lines.len() }
}

impl App {
    pub fn new(cli: &Cli, cfg: Config) -> Self {
        let settings = cfg.settings.clone();
        let show_whitespace = settings.whitespacedisplay;
        let syntaxes = cfg.syntaxes.clone();
        let mut keymap = KeyMaps::new();
        keymap.set_modern(settings.modernbindings);
        let mut bind_warnings = keymap.apply_bindings(&cfg.bindings);
        let mut startup_warnings: Vec<String> = cfg.warnings.clone();
        startup_warnings.append(&mut bind_warnings);
        let historylog = settings.historylog;
        let positionlog = settings.positionlog;
        let search_history = if historylog { load_history_file("search_history") } else { Vec::new() };
        let replace_history = if historylog { load_history_file("replace_history") } else { Vec::new() };
        let execute_history = if historylog { load_history_file("execute_history") } else { Vec::new() };
        let positions = if positionlog { load_positions() } else { Vec::new() };
        let mut app = App {
            settings,
            syntaxes,
            keymap,
            buffers: Vec::new(),
            current: 0,
            views: Vec::new(),
            locks: Vec::new(),
            cutbuffer: CutBuffer::default(),
            mode: Mode::Edit,
            running: true,
            exit_code: 0,
            screen_w: 80,
            screen_h: 24,
            renderer: Renderer::new(),
            status: String::new(),
            status_is_error: false,
            status_ttl: 0,
            edit_counter: 1,
            show_whitespace,
            mark_from_shift: false,
            highlight: None,
            search_history,
            replace_history,
            execute_history,
            positions,
            search: SearchSettings::from_settings(&cfg.settings),
            last_replace: String::new(),
            recording: false,
            recorded: Vec::new(),
            previous_macro: Vec::new(),
            macro_playing: false,
            macro_depth: 0,
            macro_abort: false,
            foretext: String::new(),
            verbatim: None,
            image_mode: ImageMode::Auto,
            graphics: image_render::detect_protocol(),
            preview: PreviewState::default(),
            confirm_needed_after_save: None,
            last_click: None,
            rows_report: false,
            cycle_aim: 0,
            center_on_restore: false,
            write_backup_persist: false,
            more_than_one: cli.files.len() > 1,
        };
        // Load command-line files (or start with one empty buffer).
        let mut files = cli.files.clone();
        if app.settings.colonparsing {
            for fa in &mut files {
                if fa.line.is_none() && fa.column.is_none() && fa.search.is_none() {
                    if let Some((path, line, col)) = split_colon_filename(&fa.path) {
                        fa.path = path;
                        fa.line = Some(line);
                        fa.column = col;
                    }
                }
            }
        }
        if files.is_empty() {
            files.push(FileArg { path: String::new(), line: None, column: None, search: None });
        }
        let mut first_status: Option<String> = None;
        for (idx, fa) in files.iter().enumerate() {
            let (doc, view, lock, msg, err) = app.load_file_arg(fa);
            app.buffers.push(doc);
            app.views.push(view);
            app.locks.push(lock);
            if idx == 0 {
                first_status = Some(msg.clone());
                app.status = msg;
                app.status_is_error = err;
                app.status_ttl = if err { 0 } else if app.settings.quickblank { 1 } else { 20 };
            }
        }
        if app.settings.positionlog {
            // Restore positions and anchors for every loaded buffer (CLI +line overrides below).
            for i in 0..app.buffers.len() {
                if let Some((line, col, anchors)) = app.position_for_buffer(i) {
                    let opts = app.edit_opts();
                    if line >= 1 {
                        app.buffers[i].set_cursor_display(line - 1, col.saturating_sub(1), &opts);
                    }
                    if !anchors.is_empty() {
                        let n = app.buffers[i].lines.len();
                        app.buffers[i].anchors = vec![false; n];
                        for a in anchors {
                            if a >= 1 && a <= n {
                                app.buffers[i].anchors[a - 1] = true;
                            }
                        }
                    }
                }
            }
        }
        for (i, fa) in files.iter().enumerate().take(app.buffers.len()) {
            if fa.line.is_some() || fa.column.is_some() || fa.search.is_some() {
                let mut doc = std::mem::replace(&mut app.buffers[i], Document::new(PathBuf::new()));
                app.apply_start_position(&mut doc, fa);
                app.buffers[i] = doc;
            }
        }
        app.rows_report = files.iter().any(|f| !f.path.is_empty());
        if app.settings.minibar {
            app.status.clear();
            app.status_is_error = false;
        }
        if !startup_warnings.is_empty() {
            app.status = startup_warnings[0].clone();
            app.status_is_error = true;
            app.status_ttl = 0;
        }
        let _ = first_status;
        // Open a lock file for the first buffer if locking is enabled.
        for i in 0..app.buffers.len() {
            if app.settings.locking && app.locks[i].is_none() && !app.buffers[i].filename.as_os_str().is_empty() {
                app.locks[i] = app.create_lock(&app.buffers[i].filename);
            }
        }
        app
    }

    fn position_for_buffer(&self, idx: usize) -> Option<(usize, usize, Vec<usize>)> {
        let full = absolute_path(&self.buffers[idx].filename);
        self.positions.iter().find(|p| p.path == full).map(|p| (p.line, p.col, p.anchors.clone()))
    }

    fn load_file_arg(&mut self, fa: &FileArg) -> (Document, ViewState, Option<PathBuf>, String, bool) {
        if fa.path == "-" {
            let mut bytes = Vec::new();
            let _ = io::stdin().read_to_end(&mut bytes);
            let mut doc = Document::from_content(&bytes, PathBuf::new(), self.settings.noconvert, FileFormat::Unix);
            if self.settings.unix {
                doc.format = FileFormat::Unix;
            }
            let n = reported_lines(&doc);
            doc.modified = true;
            return (doc, ViewState::default(), None, format!("[ Read {} ]", line_phrase(n)), false);
        }
        let path = PathBuf::from(&fa.path);
        let exists = path.exists();
        let is_dir = path.is_dir();
        if is_dir {
            let mut doc = Document::new(PathBuf::new());
            doc.filename = PathBuf::new();
            return (doc, ViewState::default(), None, format!("[ {} is a directory ]", fa.path), true);
        }
        let bytes: Vec<u8> = if exists && !self.settings.noread {
            match std::fs::read(&path) {
                Ok(b) => b,
                Err(e) => {
                    let mut doc = Document::new(PathBuf::new());
                    doc.filename = PathBuf::new();
                    return (doc, ViewState::default(), None, format!("[ Error reading {}: {} ]", fa.path, e), true);
                }
            }
        } else {
            Vec::new()
        };
        let mut doc = Document::from_content(&bytes, path.clone(), self.settings.noconvert, FileFormat::Unix);
        if self.settings.unix {
            doc.format = FileFormat::Unix;
        }
        let n = reported_lines(&doc);
        let (msg, err) = if exists && !self.settings.noread {
            (format!("[ Read {} ]", line_phrase(n)), false)
        } else {
            ("[ New File ]".to_string(), false)
        };
        let lock = if self.settings.locking && exists {
            self.create_lock(&path)
        } else {
            None
        };
        (doc, ViewState::default(), lock, msg, err)
    }

    fn create_lock(&self, path: &Path) -> Option<PathBuf> {
        if path.as_os_str().is_empty() {
            return None;
        }
        let lp = lock_path_for(path);
        let host = std::env::var("HOSTNAME").unwrap_or_else(|_| "localhost".into());
        let user = std::env::var("USER").unwrap_or_else(|_| "user".into());
        let content = format!("{}.{}@{} {}\n", std::process::id(), 0, host, user);
        std::fs::write(&lp, content).ok()?;
        Some(lp)
    }

    fn remove_lock(&mut self, idx: usize) {
        if let Some(Some(lp)) = self.locks.get(idx) {
            let _ = std::fs::remove_file(lp);
            if let Some(slot) = self.locks.get_mut(idx) {
                *slot = None;
            }
        }
    }

    fn apply_start_position(&mut self, doc: &mut Document, fa: &FileArg) {
        let opts = self.edit_opts();
        if let Some(search) = &fa.search {
            let regex = search.regex.unwrap_or(self.settings.regexp);
            let cs = search.case_sensitive.unwrap_or(self.search.case_sensitive);
            let res = if search.forward {
                doc.find_forward(Pos::default(), &search.pattern, regex, cs)
            } else {
                doc.find_backward(Pos { line: doc.lines.len() - 1, col: doc.lines.last().map(|s| s.len()).unwrap_or(0) }, &search.pattern, regex, cs)
            };
            if let Some((a, _)) = res {
                doc.set_cursor(a);
                self.wipe_status();
            }
        } else if let Some(line) = fa.line {
            let target = doc.resolve_line(line);
            let col0 = match fa.column {
                Some(c) if c > 0 => (c - 1) as usize,
                Some(c) if c < 0 => {
                    let len = doc.lines[target].chars().count() as isize;
                    (len + c + 1).max(1) as usize - 1
                }
                _ => 0,
            };
            let col = doc.col_for_display(target, col0, &opts);
            doc.set_cursor(Pos { line: target, col });
        }
    }

    pub fn doc(&self) -> &Document {
        &self.buffers[self.current]
    }

    pub fn doc_mut(&mut self) -> &mut Document {
        &mut self.buffers[self.current]
    }

    pub fn edit_opts(&self) -> EditOpts {
        let s = &self.settings;
        EditOpts {
            autoindent: s.autoindent,
            tabstospaces: s.tabstospaces,
            tabsize: s.tabsize,
            cutfromcursor: s.cutfromcursor,
            zap: s.zap,
            nonewlines: s.nonewlines,
            wordbounds: s.wordbounds,
            wordchars: s.wordchars.clone(),
            afterends: s.afterends,
            smarthome: s.smarthome,
            bookstyle: s.bookstyle,
            trimblanks: s.trimblanks,
            fill: s.fill,
            quotestr: s.quotestr.clone(),
            atblanks: s.atblanks,
        }
    }

    pub fn layout(&self) -> Layout {
        let w = self.screen_w.max(1);
        let h = self.screen_h.max(1);
        let mut l = Layout { width: w, height: h, title_y: None, edit_top: 0, edit_h: h, status_y: None, help_y: None, help_h: 0 };
        if self.settings.zero {
            // In zero mode prompts simply overlay the last row.
            return l;
        }
        let help_h: u16 = if self.settings.nohelp { 0 } else { 2.min(h.saturating_sub(1)) };
        l.help_h = help_h;
        if self.settings.minibar {
            l.edit_top = 0;
            let sy = h.saturating_sub(help_h + 1);
            l.status_y = Some(sy);
            l.help_y = if help_h > 0 { Some(h - help_h) } else { None };
            l.edit_h = sy.max(1);
        } else {
            l.title_y = Some(0);
            l.edit_top = 1 + if self.settings.emptyline { 1 } else { 0 };
            let sy = h.saturating_sub(help_h + 1);
            l.status_y = Some(sy);
            l.help_y = if help_h > 0 { Some(h - help_h) } else { None };
            l.edit_h = sy.saturating_sub(l.edit_top).max(1);
        }
        l
    }

    pub fn edit_width(&self) -> usize {
        let l = self.layout();
        self.edit_cols(&l).max(1)
    }

    fn edit_cols(&self, l: &Layout) -> usize {
        let w = l.width as usize;
        let margin = if self.settings.linenumbers { self.margin_width() } else { 0 };
        let ind = if self.settings.indicator && l.edit_h > 1 { 1 } else { 0 };
        w.saturating_sub(margin + ind)
    }

    pub fn margin_width(&self) -> usize {
        let max_line = self.doc().lines.len();
        let digits = max_line.to_string().len().max(2);
        digits + 1
    }

    fn page_rows(&self) -> usize {
        let h = self.layout().edit_h;
        if self.settings.jumpyscrolling { (h / 2).max(1) as usize } else { h.saturating_sub(1).max(1) as usize }
    }

    // ----- status -----

    pub fn set_status(&mut self, msg: impl Into<String>) {
        self.status = msg.into();
        self.status_is_error = false;
        self.status_ttl = if self.settings.quickblank { 1 } else { 20 };
    }

    pub fn set_error(&mut self, msg: impl Into<String>) {
        self.status = msg.into();
        self.status_is_error = true;
        self.status_ttl = if self.settings.quickblank { 1 } else { 20 };
        self.macro_abort = true;
    }

    pub fn wipe_status(&mut self) {
        self.status.clear();
        self.status_is_error = false;
        self.status_ttl = 0;
    }

    fn after_edit(&mut self) {
        if self.settings.breaklonglines && !self.settings.view {
            let width = self.edit_width();
            let opts = self.edit_opts();
            if self.doc_mut().hard_wrap_current(&opts, width) {
                self.wipe_status();
            }
        }
        self.edit_counter = self.edit_counter.wrapping_add(1);
        self.preview.dirty = true;
        self.doc_mut().clamp_cursor();
    }

    fn editable(&mut self) -> bool {
        !self.settings.view
    }

    pub fn ensure_highlight(&mut self) {
        let valid = match &self.highlight {
            Some(c) => {
                c.edit_counter == self.edit_counter
                    && c.buffer == self.current
                    && c.no_syntax == self.settings.no_syntax
                    && c.forced == self.settings.syntax_override
            }
            None => false,
        };
        if valid {
            return;
        }
        let first_line = self.buffers[self.current].lines.first().map(|s| s.as_str()).unwrap_or("").to_string();
        let filename = self.buffers[self.current].filename.to_string_lossy().to_string();
        let syn = syntax::match_syntax(&self.syntaxes, &filename, &first_line, self.settings.syntax_override.as_deref());
        let info = (
            syn.and_then(|s| s.comment.clone()),
            syn.and_then(|s| s.linter.clone()),
            syn.and_then(|s| s.formatter.clone()),
        );
        let styles = if self.settings.no_syntax {
            self.buffers[self.current].lines.iter().map(|l| vec![Style::new(); l.chars().count()]).collect()
        } else {
            syntax::highlight(syn, &self.buffers[self.current].lines)
        };
        self.highlight = Some(HighlightCache {
            edit_counter: self.edit_counter,
            buffer: self.current,
            no_syntax: self.settings.no_syntax,
            forced: self.settings.syntax_override.clone(),
            syntax_comment: info.0,
            linter: info.1,
            formatter: info.2,
            styles,
        });
    }

    fn syntax_comment(&self) -> Option<String> {
        self.highlight.as_ref().and_then(|c| c.syntax_comment.clone())
    }

    // ----- macros and key handling -----

    pub fn handle_key(&mut self, ev: KeyEvent, replayed: bool) {
        if ev.kind == KeyEventKind::Release {
            return;
        }
        self.rows_report = false;
        if self.status_ttl > 0 {
            self.status_ttl -= 1;
            if self.status_ttl == 0 {
                self.status.clear();
                self.status_is_error = false;
            }
        }
        if self.verbatim.is_some() {
            self.handle_verbatim_key(ev);
            return;
        }
        let chord = keys::chord_of(&ev).unwrap_or_default();
        if self.recording && !replayed {
            let is_stop = matches!(self.mode, Mode::Edit) && chord == "M-:";
            if !is_stop {
                self.recorded.push(ev);
            }
        }
        let mode = std::mem::replace(&mut self.mode, Mode::Edit);
        match mode {
            Mode::Edit => self.handle_edit_key(ev),
            Mode::Preview => {
                self.mode = Mode::Preview;
                self.handle_preview_key(ev);
            }
            Mode::Help(h) => self.handle_help_key(h, ev),
            Mode::Linter(l) => self.handle_linter_key(l, ev),
            Mode::Prompt(p) => self.handle_prompt_key(p, ev),
            Mode::Browser(b) => self.handle_browser_key(b, ev),
            Mode::ConfirmReplace(r) => self.handle_replace_confirm_key(r, ev),
        }
    }

    fn handle_shift_motion(&mut self, ev: KeyEvent) {
        let action = match ev.code {
            KeyCode::Left => Action::Left,
            KeyCode::Right => Action::Right,
            KeyCode::Up => Action::Up,
            KeyCode::Down => Action::Down,
            KeyCode::Home => Action::Home,
            KeyCode::End => Action::End,
            KeyCode::PageUp => Action::PageUp,
            KeyCode::PageDown => Action::PageDown,
            _ => return,
        };
        if self.doc().mark.is_none() {
            let c = self.doc().cursor;
            self.doc_mut().mark = Some(c);
        }
        self.mark_from_shift = true;
        self.wipe_status();
        self.dispatch_action(action);
    }

    fn handle_edit_key(&mut self, ev: KeyEvent) {
        let mods_wo_shift = ev.modifiers.difference(KeyModifiers::SHIFT);
        if mods_wo_shift.is_empty() && ev.modifiers.contains(KeyModifiers::SHIFT)
            && matches!(ev.code, KeyCode::Left | KeyCode::Right | KeyCode::Up | KeyCode::Down | KeyCode::Home | KeyCode::End | KeyCode::PageUp | KeyCode::PageDown)
        {
            self.handle_shift_motion(ev);
            return;
        }
        let chord = keys::chord_of(&ev).unwrap_or_default();
        if chord == "^Z" && !self.keymap.is_modern() {
            self.set_status("To suspend, type ^T then ^Z");
            return;
        }
        if let Some(binding) = self.keymap.resolve(Menu::Main, &ev) {
            match binding {
                BoundBinding::Text(text) => {
                    let saved = self.macro_abort;
                    self.macro_abort = false;
                    self.run_string_bind(&text);
                    self.macro_abort = saved;
                }
                BoundBinding::Action(action) => {
                    if self.settings.preserve && matches!(action, Action::SaveFile | Action::WhereWas) && chord == "^Q" {
                        return;
                    }
                    let is_motion = matches!(
                        action,
                        Action::Left | Action::Right | Action::Up | Action::Down | Action::WordLeft | Action::WordRight
                            | Action::Home | Action::End | Action::PageUp | Action::PageDown | Action::FirstLine
                            | Action::LastLine | Action::PrevBlock | Action::NextBlock | Action::ParaBegin | Action::ParaEnd
                    );
                    if self.mark_from_shift && is_motion && !ev.modifiers.contains(KeyModifiers::SHIFT) {
                        self.doc_mut().clear_mark();
                        self.mark_from_shift = false;
                    }
                    let keeps_cut_chain = matches!(
                        action,
                        Action::Cut | Action::Copy | Action::ToggleZero | Action::ToggleNoHelp
                            | Action::ToggleConstShow | Action::ToggleSoftWrap | Action::ToggleLineNumbers
                            | Action::ToggleWhitespace | Action::ToggleNoSyntax | Action::ToggleSmartHome
                            | Action::ToggleAutoIndent | Action::ToggleBreakLongLines | Action::ToggleTabsToSpaces
                            | Action::ToggleMouse
                    );
                    if !keeps_cut_chain {
                        self.doc_mut().break_cut_sequence();
                    }
                    self.dispatch_action(action);
                }
            }
            return;
        }
        if let KeyCode::Char(c) = ev.code {
            if ev.modifiers.is_empty() || ev.modifiers == KeyModifiers::SHIFT {
                if self.editable() {
                    let opts = self.edit_opts();
                    self.doc_mut().insert_text(&c.to_string(), &opts);
                    self.doc_mut().clear_mark();
                    self.mark_from_shift = false;
                    self.after_edit();
                    if self.settings.constantshow { self.wipe_status(); }
                }
            }
        }
    }

    fn run_string_bind(&mut self, text: &str) {
        let bytes = text.as_bytes();
        let mut i = 0usize;
        let mut literal = String::new();
        while i < bytes.len() {
            if self.macro_abort || !self.running {
                break;
            }
            let ch = text[i..].chars().next().unwrap();
            if ch == '{' {
                if text[i..].starts_with("{{}") {
                    i += 3;
                    literal.push('{');
                    continue;
                }
                if text[i..].starts_with("{}}") {
                    i += 3;
                    literal.push('}');
                    continue;
                }
                if let Some(rel) = text[i + 1..].find('}') {
                    let name = text[i + 1..i + 1 + rel].trim();
                    if !literal.is_empty() && self.editable() {
                        let opts = self.edit_opts();
                        self.doc_mut().insert_text(&literal, &opts);
                        literal.clear();
                        self.after_edit();
                    }
                    if let Some(action) = Action::from_func_name(name) {
                        self.dispatch_action(action);
                    }
                    i += rel + 2;
                    continue;
                }
            }
            literal.push(ch);
            i += ch.len_utf8();
        }
        if !literal.is_empty() && self.editable() {
            let opts = self.edit_opts();
            self.doc_mut().insert_text(&literal, &opts);
            self.after_edit();
        }
    }

    fn dispatch_action(&mut self, action: Action) {
        use Action::*;
        if self.settings.constantshow && matches!(action, Left | Right | Up | Down | WordLeft | WordRight | Home | End | PageUp | PageDown | FirstLine | LastLine | PrevBlock | NextBlock | ParaBegin | ParaEnd | ScrollUp | ScrollDown | Enter | Tab | Backspace | Delete | FindBracket) {
            self.wipe_status();
        }
        let opts = self.edit_opts();
        let edit_w = self.edit_width();
        let page = self.page_rows();
        match action {
            Help => self.enter_help(),
            Exit => self.request_close_current(),
            WriteOut => self.open_write_prompt(),
            SaveFile => { self.save_current_direct(); }
            ReadFile => self.open_read_prompt(),
            WhereIs => self.open_search_prompt(false, false),
            WhereWas => self.open_search_prompt(true, false),
            Replace => self.open_search_prompt(false, true),
            FindNext => self.repeat_search(false),
            FindPrev => self.repeat_search(true),
            Cut => {
                if self.editable() {
                    let mut cb = std::mem::take(&mut self.cutbuffer);
                    let out = self.doc_mut().cut(&mut cb, &opts);
                    self.cutbuffer = cb;
                    match out {
                        CutOutcome::Cut => { self.after_edit(); self.wipe_status(); }
                        CutOutcome::Nothing => self.set_status("[ Nothing was cut ]"),
                    }
                }
            }
            Copy => {
                let mut cb = std::mem::take(&mut self.cutbuffer);
                let out = self.doc_mut().copy(&mut cb, &opts);
                self.cutbuffer = cb;
                if out == CutOutcome::Nothing {
                    self.set_status("[ Copied nothing ]");
                } else {
                    self.wipe_status();
                }
            }
            Paste => {
                if self.editable() {
                    let cb = self.cutbuffer.clone();
                    match self.doc_mut().paste(&cb, &opts) {
                        Ok(()) => { self.after_edit(); self.wipe_status(); }
                        Err(e) => self.set_status(format!("[ {} ]", e)),
                    }
                }
            }
            Execute => self.open_execute_prompt(self.settings.multibuffer, false, self.settings.multibuffer),
            Justify => {
                if self.editable() {
                    let comment = self.syntax_comment();
                    if self.doc_mut().justify_with_width(&opts, comment.as_deref(), false, edit_w) {
                        self.after_edit();
                        self.set_status("[ Justified paragraph ]");
                    }
                }
            }
            FullJustify => {
                if self.editable() {
                    let comment = self.syntax_comment();
                    if self.doc_mut().justify_with_width(&opts, comment.as_deref(), true, edit_w) {
                        self.after_edit();
                        self.set_status("[ Justified entire file ]");
                    } else {
                        self.set_status("[ Nothing to justify ]");
                    }
                }
            }
            CursorPos => {
                let info = self.cursor_info_string();
                self.set_status(info);
            }
            GoToLine => self.open_goto_prompt(),
            Undo => {
                if self.doc_mut().undo() { self.after_edit(); self.set_status("[ Undid addition ]"); } else { self.set_status("[ Nothing to undo ]"); }
            }
            Redo => {
                if self.doc_mut().redo() { self.after_edit(); self.set_status("[ Redid addition ]"); } else { self.set_status("[ Nothing to redo ]"); }
            }
            Mark => { self.doc_mut().toggle_mark(); self.mark_from_shift = false; }
            Left => self.doc_mut().move_left(),
            Right => self.doc_mut().move_right(),
            Up => self.doc_mut().move_up(&opts),
            Down => self.doc_mut().move_down(&opts),
            WordLeft => self.doc_mut().move_word_left(&opts),
            WordRight => self.doc_mut().move_word_right(&opts),
            Home => self.doc_mut().move_home(&opts),
            End => self.doc_mut().move_end(),
            PageUp => self.doc_mut().move_page_up(page, &opts),
            PageDown => self.doc_mut().move_page_down(page, &opts),
            FirstLine => self.doc_mut().move_first_line(),
            LastLine => self.doc_mut().move_last_line(),
            PrevBlock => self.doc_mut().move_prev_block(page, &opts),
            NextBlock => self.doc_mut().move_next_block(page, &opts),
            ParaBegin => self.doc_mut().move_para_begin(),
            ParaEnd => self.doc_mut().move_para_end(),
            FindBracket => {
                let mb = self.settings.matchbrackets.clone();
                if !self.doc_mut().move_find_bracket(&mb) {
                    self.set_status("No matching bracket");
                }
            }
            ScrollUp => {
                let view = self.views.get_mut(self.current).unwrap();
                if view.top_line > 0 { view.top_line -= 1; }
            }
            ScrollDown => {
                let last = self.doc().lines.len().saturating_sub(1);
                let view = self.views.get_mut(self.current).unwrap();
                if view.top_line < last { view.top_line += 1; }
            }
            Center => {
                let cur = self.doc().cursor.line;
                let half = (self.layout().edit_h / 2) as usize;
                let view = self.views.get_mut(self.current).unwrap();
                view.top_line = cur.saturating_sub(half);
                self.renderer.invalidate();
            }
            Cycle => {
                let cur = self.doc().cursor.line;
                let h = self.layout().edit_h.max(1) as usize;
                let view = self.views.get_mut(self.current).unwrap();
                match self.cycle_aim {
                    0 => view.top_line = cur.saturating_sub(h / 2),
                    1 => view.top_line = cur,
                    _ => view.top_line = cur.saturating_sub(h.saturating_sub(1)),
                }
                self.cycle_aim = (self.cycle_aim + 1) % 3;
                self.renderer.invalidate();
            }
            ScrollLeft => {
                if self.settings.softwrap || self.settings.solosidescroll {
                    self.set_error(format!("[ Not possible with '{}' ]", if self.settings.softwrap { "--softwrap" } else { "--solo" }));
                } else {
                    let ts = if self.settings.tabsize < 2 { 2 } else { self.settings.tabsize };
                    let cols = edit_w;
                    let view = self.views.get_mut(self.current).unwrap();
                    view.left_col = view.left_col.saturating_sub(ts);
                    let brink = view.left_col;
                    let target_disp = brink + cols.saturating_sub(4);
                    let cur = self.doc().cursor;
                    let bcol = self.doc().col_for_display(cur.line, target_disp, &opts);
                    if cur.col > bcol {
                        self.doc_mut().set_cursor(Pos { line: cur.line, col: bcol });
                    }
                }
            }
            ScrollRight => {
                if self.settings.softwrap || self.settings.solosidescroll {
                    self.set_error(format!("[ Not possible with '{}' ]", if self.settings.softwrap { "--softwrap" } else { "--solo" }));
                } else {
                    let ts = if self.settings.tabsize < 2 { 2 } else { self.settings.tabsize };
                    let l = self.layout();
                    let last_line = self.doc().lines.len().saturating_sub(1);
                    let top = self.views[self.current].top_line.min(last_line);
                    let sill = (top + l.edit_h.max(1) as usize).min(self.doc().lines.len());
                    let view = self.views.get_mut(self.current).unwrap();
                    view.left_col += ts;
                    let brink = view.left_col;
                    let mut line = self.doc().cursor.line;
                    while line > top {
                        let w = self.display_col_up_to(&self.doc().lines[line], self.doc().lines[line].len(), &opts);
                        if w >= brink + 3 { break; }
                        line -= 1;
                    }
                    while line + 1 < sill {
                        let w = self.display_col_up_to(&self.doc().lines[line], self.doc().lines[line].len(), &opts);
                        let next_w = self.display_col_up_to(&self.doc().lines[line + 1], self.doc().lines[line + 1].len(), &opts);
                        if w >= brink + 3 || next_w < brink + 3 { break; }
                        line += 1;
                    }
                    let w = self.display_col_up_to(&self.doc().lines[line], self.doc().lines[line].len(), &opts);
                    if line < sill && w >= brink + 3 {
                        let bcol = self.doc().col_for_display(line, brink + 3, &opts);
                        let cur = self.doc().cursor;
                        if line != cur.line || bcol > cur.col {
                            self.doc_mut().set_cursor(Pos { line, col: bcol });
                        }
                    }
                }
            }
            TopRow => self.to_row_edge(true),
            BottomRow => self.to_row_edge(false),
            Refresh => self.renderer.invalidate(),
            PrevBuffer => self.switch_buffer(-1),
            NextBuffer => self.switch_buffer(1),
            Enter => { if self.editable() { self.doc_mut().do_enter(&opts); self.doc_mut().clear_mark(); self.mark_from_shift = false; self.after_edit(); } }
            Tab => { if self.editable() { self.doc_mut().do_tab(&opts); self.after_edit(); } }
            Backspace => { if self.editable() { self.doc_mut().do_backspace(&opts); self.mark_from_shift = false; self.after_edit(); } }
            Delete => { if self.editable() { self.doc_mut().do_delete(&opts); self.mark_from_shift = false; self.after_edit(); } }
            ChopWordLeft => { if self.editable() { self.doc_mut().chop_word_left(&opts); self.after_edit(); } }
            ChopWordRight => { if self.editable() { self.doc_mut().chop_word_right(&opts); self.after_edit(); } }
            CutTillEof => {
                if self.editable() {
                    let mut cb = std::mem::take(&mut self.cutbuffer);
                    let out = self.doc_mut().cut_till_eof(&mut cb, &opts);
                    self.cutbuffer = cb;
                    if out == CutOutcome::Nothing { self.set_status("[ Nothing was cut ]"); } else { self.after_edit(); self.wipe_status(); }
                }
            }
            Zap => {
                if self.editable() {
                    if self.doc_mut().zap(&opts) == CutOutcome::Nothing { self.set_status("[ Nothing was cut ]"); } else { self.after_edit(); self.wipe_status(); }
                }
            }
            Verbatim => {
                self.verbatim = Some(VerbatimState { digits: String::new() });
                self.status = "Verbatim input: type hex digits, Space/Enter to finish".into();
                self.status_is_error = false;
                self.status_ttl = 0;
            }
            Indent => { if self.editable() { self.doc_mut().indent(&opts); self.after_edit(); } }
            Unindent => { if self.editable() { self.doc_mut().unindent(&opts); self.after_edit(); } }
            Comment => {
                if self.editable() {
                    let comment = self.syntax_comment();
                    if comment.is_none() {
                        self.set_status("No comment character for this syntax");
                    } else if self.doc_mut().toggle_comment(comment.as_deref(), &opts) {
                        self.after_edit();
                    }
                }
            }
            Complete => {
                if self.editable() {
                    if self.doc_mut().complete_word(&opts) { self.after_edit(); self.wipe_status(); } else { self.set_status("[ No completion available ]"); }
                }
            }
            WordCount => self.show_word_count(),
            RecordMacro => {
                if self.recording {
                    self.recording = false;
                    if self.recorded.is_empty() {
                        self.recorded = std::mem::take(&mut self.previous_macro);
                        self.set_status("[ Cancelled ]");
                    } else {
                        self.previous_macro.clear();
                        self.set_status("[ Stopped recording ]");
                    }
                } else {
                    self.previous_macro = std::mem::take(&mut self.recorded);
                    self.recording = true;
                    self.set_status("[ Recording a macro... ]");
                }
            }
            RunMacro => {
                if self.recording {
                    self.set_status("[ Cannot run macro while recording ]");
                } else if !self.macro_playing {
                    if self.recorded.is_empty() {
                        self.set_status("[ Macro is empty ]");
                    } else if self.macro_depth == 0 {
                        let keys = self.recorded.clone();
                        self.macro_playing = true;
                        self.macro_depth = 1;
                        self.macro_abort = false;
                        for k in keys {
                            self.handle_key(k, true);
                            if !self.running { break; }
                            if self.macro_abort { break; }
                            if !matches!(self.mode, Mode::Edit | Mode::Preview) { break; }
                        }
                        self.macro_depth = 0;
                        self.macro_playing = false;
                        self.macro_abort = false;
                    }
                }
            }
            Anchor => {
                self.doc_mut().toggle_anchor();
                let placed = self.doc().anchors.get(self.doc().cursor.line).copied().unwrap_or(false);
                self.set_status(if placed { "[ Placed anchor ]" } else { "[ Removed anchor ]" });
            }
            PrevAnchor => {
                if self.doc_mut().move_prev_anchor() { self.set_status("[ Jumped to anchor ]"); }
                else if self.doc().anchors.iter().any(|a| *a) { self.set_status("[ No anchor before this position ]"); }
                else { self.set_status("[ There are no anchors ]"); }
            }
            NextAnchor => {
                if self.doc_mut().move_next_anchor() { self.set_status("[ Jumped to anchor ]"); }
                else if self.doc().anchors.iter().any(|a| *a) { self.set_status("[ No anchor after this position ]"); }
                else { self.set_status("[ There are no anchors ]"); }
            }
            Spell => self.run_spell(),
            Linter => self.run_linter(),
            Formatter => self.run_formatter(),
            ToggleZero => { self.settings.zero = !self.settings.zero; let on = self.settings.zero; self.set_status(format!("[ Hidden interface {} ]", if on { "enabled" } else { "disabled" })); self.renderer.invalidate(); }
            ToggleNoHelp => { self.settings.nohelp = !self.settings.nohelp; let on = self.settings.nohelp; self.set_status(format!("[ Help mode {} ]", if on { "disabled" } else { "enabled" })); }
            ToggleConstShow => { self.settings.constantshow = !self.settings.constantshow; let on = self.settings.constantshow; self.set_status(format!("[ Constant cursor position display {} ]", if on { "enabled" } else { "disabled" })); }
            ToggleSoftWrap => { self.settings.softwrap = !self.settings.softwrap; let on = self.settings.softwrap; self.views[self.current].left_col = 0; self.set_status(format!("[ Soft wrapping of overlong lines {} ]", if on { "enabled" } else { "disabled" })); }
            ToggleLineNumbers => { self.settings.linenumbers = !self.settings.linenumbers; let on = self.settings.linenumbers; self.set_status(format!("[ Line numbering {} ]", if on { "enabled" } else { "disabled" })); }
            ToggleWhitespace => { self.show_whitespace = !self.show_whitespace; self.settings.whitespacedisplay = self.show_whitespace; let on = self.show_whitespace; self.set_status(format!("[ Whitespace display {} ]", if on { "enabled" } else { "disabled" })); }
            ToggleNoSyntax => { self.settings.no_syntax = !self.settings.no_syntax; let on = !self.settings.no_syntax; self.set_status(format!("[ Color syntax highlighting {} ]", if on { "enabled" } else { "disabled" })); }
            ToggleSmartHome => { self.settings.smarthome = !self.settings.smarthome; let on = self.settings.smarthome; self.set_status(format!("[ Smart home key {} ]", if on { "enabled" } else { "disabled" })); }
            ToggleAutoIndent => { self.settings.autoindent = !self.settings.autoindent; let on = self.settings.autoindent; self.set_status(format!("[ Auto indent {} ]", if on { "enabled" } else { "disabled" })); }
            ToggleCutFromCursor => { self.settings.cutfromcursor = !self.settings.cutfromcursor; let on = self.settings.cutfromcursor; self.set_status(format!("[ Cut to end {} ]", if on { "enabled" } else { "disabled" })); }
            ToggleBreakLongLines => { self.settings.breaklonglines = !self.settings.breaklonglines; let on = self.settings.breaklonglines; self.set_status(format!("[ Hard wrapping of overlong lines {} ]", if on { "enabled" } else { "disabled" })); }
            ToggleTabsToSpaces => { self.settings.tabstospaces = !self.settings.tabstospaces; let on = self.settings.tabstospaces; self.set_status(format!("[ Conversion of typed tabs to spaces {} ]", if on { "enabled" } else { "disabled" })); }
            ToggleMouse => {
                self.settings.mouse = !self.settings.mouse;
                let on = self.settings.mouse;
                let mut out = io::stdout();
                if on { let _ = execute!(out, EnableMouseCapture); } else { let _ = execute!(out, DisableMouseCapture); }
                self.set_status(format!("[ Mouse support {} ]", if on { "enabled" } else { "disabled" }));
            }
            Preview => self.enter_preview(),
            CycleImageMode => self.cycle_image_mode(),
            DiscardBuffer => self.close_buffer_without_saving(),
            Suspend => self.suspend(),
            NoOp => {}
            _ => {}
        }
    }

    fn to_row_edge(&mut self, top: bool) {
        let l = self.layout();
        let cols = self.edit_cols(&l);
        let opts = self.edit_opts();
        let vis = self.visual_rows_for(cols);
        let h = l.edit_h.max(1) as usize;
        let last_line = self.doc().lines.len().saturating_sub(1);
        let top_line = self.views[self.current].top_line.min(last_line);
        let start_idx = vis.iter().position(|r| r.line >= top_line).unwrap_or(0);
        let target_idx = if top { start_idx } else { (start_idx + h - 1).min(vis.len().saturating_sub(1)) };
        let vr = vis[target_idx];
        let cur = self.doc().cursor;
        let cur_disp = self.display_col_up_to(&self.doc().lines[cur.line], cur.col, &opts);
        let bcol = if self.settings.softwrap {
            let base = self.display_col_up_to(&self.doc().lines[vr.line], vr.start, &opts);
            let line_disp = self.display_col_up_to(&self.doc().lines[vr.line], self.doc().lines[vr.line].len(), &opts);
            let want = cur_disp.min(line_disp.saturating_sub(base));
            self.doc().col_for_display(vr.line, base + want, &opts)
        } else {
            self.doc().col_for_display(vr.line, cur_disp, &opts)
        };
        let maxcol = self.doc().lines[vr.line].len();
        self.doc_mut().set_cursor(Pos { line: vr.line, col: bcol.min(maxcol) });
    }

    fn snug_search_viewport(&mut self, end: Pos) {
        if self.settings.softwrap || self.settings.solosidescroll {
            return;
        }
        let opts = self.edit_opts();
        let cols = self.edit_width();
        let line = &self.doc().lines[end.line];
        let light_to = self.display_col_up_to(line, end.col, &opts);
        let old = self.views[self.current].left_col;
        let left = if light_to < cols.saturating_sub(3) {
            0
        } else {
            united_page_start(light_to, old, cols, self.settings.jumpyscrolling)
        };
        self.views[self.current].left_col = left;
    }

    fn cursor_info_string(&self) -> String {
        let doc = self.doc();
        let opts = self.edit_opts();
        let total_lines = doc.lines.len().max(1);
        let line = doc.cursor.line + 1;
        let linepct = 100 * line / total_lines;
        let col = doc.cursor_display_col(&opts) + 1;
        let fullwidth = unicode_width::UnicodeWidthStr::width(doc.lines[doc.cursor.line].as_str()) + 1;
        let colpct = 100 * col / fullwidth.max(1);
        let totalchars = doc.total_chars();
        let ch = doc.cursor_char_offset();
        let charpct = if totalchars == 0 { 0 } else { 100 * ch / totalchars };
        let lw = total_lines.to_string().len().max(2);
        let cw = totalchars.to_string().len();
        format!(
            "[ line {:>lw$}/{} ({:2}%), col {:>2}/{:<2} ({:3}%), char {:>cw$}/{} ({:2}%) ]",
            line, total_lines, linepct, col, fullwidth, colpct, ch, totalchars, charpct
        )
    }

    fn show_word_count(&mut self) {
        let doc = self.doc();
        let (prefix, lines, words, chars) = if doc.mark.is_some() {
            let (lines, text, words) = match doc.selected_range() {
                Some((a, b)) => {
                    let mut text = String::new();
                    if a.line == b.line {
                        text.push_str(&doc.lines[a.line][a.col..b.col]);
                    } else {
                        text.push_str(&doc.lines[a.line][a.col..]);
                        for l in &doc.lines[a.line + 1..b.line] {
                            text.push('\n');
                            text.push_str(l);
                        }
                        text.push('\n');
                        text.push_str(&doc.lines[b.line][..b.col]);
                    }
                    let lines = (b.line - a.line) + if b.col == 0 { 0 } else { 1 };
                    let words = text.split_whitespace().count();
                    (lines, text, words)
                }
                None => (0, String::new(), 0),
            };
            ("In Selection:  ", lines, words, text.chars().count())
        } else {
            let lines = doc.lines.len().saturating_sub(1);
            let words = doc.text().split_whitespace().count();
            ("", lines, words, doc.total_chars())
        };
        let lw = if lines == 1 { "line" } else { "lines" };
        let ww = if words == 1 { "word" } else { "words" };
        let cw = if chars == 1 { "character" } else { "characters" };
        self.set_status(format!("[ {}{} {},  {} {},  {} {} ]", prefix, lines, lw, words, ww, chars, cw));
    }

    // ----- buffers -----

    fn switch_buffer(&mut self, delta: isize) {
        let n = self.buffers.len();
        if n <= 1 {
            self.set_status("Only one buffer");
            return;
        }
        let cur = self.current as isize;
        self.current = (((cur + delta) % n as isize + n as isize) % n as isize) as usize;
        self.edit_counter = self.edit_counter.wrapping_add(1);
        let name = if self.doc().filename.as_os_str().is_empty() { "New Buffer".to_string() } else { self.doc().filename.to_string_lossy().to_string() };
        let lines = reported_lines(self.doc());
        self.set_status(format!("[ {} -- {} ]", name, line_phrase(lines)));
    }

    fn request_close_current(&mut self) {
        if self.buffers.len() == 1 && self.buffers[0].modified && !self.settings.view {
            if self.settings.saveonexit && !self.settings.backup && !self.settings.preserve {
                if self.buffers[0].filename.as_os_str().is_empty() {
                    self.open_write_prompt_with_then(Some(CloseThen::ExitOrClose));
                } else {
                    if self.save_current_direct() {
                        self.close_current_now();
                    }
                }
            } else {
                let kind = PromptKind::SaveConfirm { then: CloseThen::ExitOrClose };
                self.mode = Mode::Prompt(Prompt::new(kind, String::new(), self.from_dir_string()));
            }
            return;
        }
        if self.doc().modified && !self.settings.view {
            if self.settings.saveonexit && !self.settings.backup && !self.settings.preserve {
                if self.doc().filename.as_os_str().is_empty() {
                    self.open_write_prompt_with_then(Some(CloseThen::ExitOrClose));
                } else if self.save_current_direct() {
                    self.close_current_now();
                }
            } else {
                let kind = PromptKind::SaveConfirm { then: CloseThen::ExitOrClose };
                self.mode = Mode::Prompt(Prompt::new(kind, String::new(), self.from_dir_string()));
            }
            return;
        }
        self.close_current_now();
    }

    fn record_position(&mut self, idx: usize) {
        if !self.settings.positionlog || idx >= self.buffers.len() {
            return;
        }
        let path = self.buffers[idx].filename.clone();
        if path.as_os_str().is_empty() {
            return;
        }
        let full = absolute_path(&path);
        let opts = self.edit_opts();
        let line = self.buffers[idx].cursor.line + 1;
        let col = self.buffers[idx].cursor_display_col(&opts) + 1;
        let anchors: Vec<usize> = self.buffers[idx]
            .anchors
            .iter()
            .enumerate()
            .filter_map(|(i, on)| if *on { Some(i + 1) } else { None })
            .collect();
        if line == 1 && col == 1 && anchors.is_empty() {
            self.positions.retain(|p| p.path != full);
        } else {
            self.positions.retain(|p| p.path != full);
            self.positions.push(PositionEntry { path: full, line, col, anchors });
        }
    }

    fn close_current_now(&mut self) {
        let idx = self.current;
        self.record_position(idx);
        self.remove_lock(idx);
        self.buffers.remove(idx);
        self.views.remove(idx);
        self.locks.remove(idx);
        if self.buffers.is_empty() {
            self.running = false;
            return;
        }
        if self.current >= self.buffers.len() {
            self.current = self.buffers.len() - 1;
        }
        self.edit_counter = self.edit_counter.wrapping_add(1);
        self.highlight = None;
        let name = if self.doc().filename.as_os_str().is_empty() { "New Buffer".to_string() } else { self.doc().filename.to_string_lossy().to_string() };
        let lines = reported_lines(self.doc());
        self.set_status(format!("[ {} -- {} ]", name, line_phrase(lines)));
    }

    fn close_buffer_without_saving(&mut self) {
        self.mode = Mode::Edit;
        self.close_current_now();
    }

    fn from_dir_string(&self) -> String {
        match &self.settings.operatingdir {
            Some(d) if !d.is_empty() => d.clone(),
            _ => "./".to_string(),
        }
    }

    fn open_write_prompt(&mut self) {
        self.open_write_prompt_with_then(None);
    }

    fn open_write_prompt_with_then(&mut self, then: Option<CloseThen>) {
        self.confirm_needed_after_save = then;
        let input = self.doc().filename.to_string_lossy().to_string();
        let dos = self.doc().format == FileFormat::Dos && !self.settings.unix;
        let backup = self.write_backup_persist || self.settings.backup;
        let kind = PromptKind::WriteFile { dos, append: false, prepend: false, backup };
        self.mode = Mode::Prompt(Prompt::new(kind, input, self.from_dir_string()));
    }

    fn save_current_direct(&mut self) -> bool {
        let filename = self.doc().filename.clone();
        if filename.as_os_str().is_empty() {
            self.open_write_prompt();
            return false;
        }
        let dos = self.doc().format == FileFormat::Dos && !self.settings.unix;
        let backup = self.settings.backup || self.settings.backupdir.is_some();
        let res = self.write_buffer_to(&filename, dos, false, false, backup);
        if res.is_ok() {
            self.confirm_needed_after_save = None;
        }
        res.is_ok()
    }

    /// Write the current buffer to `path`. Returns Ok(()) or sets an error status.
    pub(crate) fn write_buffer_to(&mut self, path: &Path, dos: bool, append: bool, prepend: bool, backup: bool) -> Result<(), String> {
        if path.as_os_str().is_empty() {
            let msg = "Cannot write: no filename".to_string();
            self.set_error(msg.clone());
            return Err(msg);
        }
        if self.settings.restricted {
            let allowed = self.buffers.iter().any(|b| !b.filename.as_os_str().is_empty() && absolute_path(&b.filename) == absolute_path(path));
            if !allowed {
                let msg = format!("Restricted mode: cannot write to {}", path.display());
                self.set_error(msg.clone());
                return Err(msg);
            }
        }
        if let Some(dir) = &self.settings.operatingdir {
            if !dir.is_empty() {
                let base = absolute_path(Path::new(dir));
                let target = absolute_path(path);
                if !target.starts_with(&base) {
                    let msg = format!("Cannot write outside of the operating directory ({})", dir);
                    self.set_error(msg.clone());
                    return Err(msg);
                }
            }
        }
        let idx = self.current;
        let mut fmt = self.buffers[idx].format;
        if self.settings.unix {
            fmt = FileFormat::Unix;
        } else if dos {
            fmt = FileFormat::Dos;
        }
        let old_fmt = self.buffers[idx].format;
        self.buffers[idx].format = fmt;
        let new_bytes = self.buffers[idx].render_bytes();
        self.buffers[idx].format = old_fmt;
        let existing = std::fs::read(path).ok();
        let use_backup = backup || self.settings.backup || self.settings.backupdir.is_some();
        if use_backup {
            if let Some(dir) = &self.settings.backupdir {
                if !dir.is_empty() {
                    let _ = make_numbered_backup(path, Path::new(dir));
                } else {
                    let _ = make_simple_backup(path);
                }
            } else {
                let _ = make_simple_backup(path);
            }
        }
        let mut final_bytes = Vec::new();
        if let Some(old) = &existing {
            if append {
                final_bytes.extend_from_slice(old);
                final_bytes.extend_from_slice(&new_bytes);
            } else if prepend {
                final_bytes.extend_from_slice(&new_bytes);
                final_bytes.extend_from_slice(old);
            } else {
                final_bytes.extend_from_slice(&new_bytes);
            }
        } else {
            final_bytes.extend_from_slice(&new_bytes);
        }
        // Preserve permissions of an existing target, then write atomically.
        let perms = std::fs::metadata(path).ok().map(|m| m.permissions());
        let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from("."));
        if let Err(e) = std::fs::create_dir_all(&parent) {
            let msg = format!("Error writing {}: {}", path.display(), e);
            self.set_error(msg.clone());
            return Err(msg);
        }
        let temp = parent.join(format!(".{}.nanomd.tmp.{}", path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "file".into()), std::process::id()));
        let write_res = std::fs::write(&temp, &final_bytes).and_then(|_| {
            if let Some(p) = &perms {
                let _ = std::fs::set_permissions(&temp, p.clone());
            }
            std::fs::rename(&temp, path)
        });
        if let Err(e) = write_res {
            let _ = std::fs::remove_file(&temp);
            let msg = format!("Error writing {}: {}", path.display(), e);
            self.set_error(msg.clone());
            return Err(msg);
        }
        let lines = reported_lines(&self.buffers[idx]);
        // If the target is the current buffer's file, adopt path/format and clear modified.
        let old_path = self.buffers[idx].filename.clone();
        if absolute_path(&old_path) == absolute_path(path) || old_path.as_os_str().is_empty() {
            let lock_idx = idx;
            if self.settings.locking && old_path != PathBuf::from(path) {
                self.remove_lock(lock_idx);
                self.locks[idx] = self.create_lock(path);
            }
            self.buffers[idx].filename = path.to_path_buf();
            self.buffers[idx].format = fmt;
            self.buffers[idx].modified = false;
        } else {
            // Writing to a different file via Write Out leaves the buffer's name intact.
            self.buffers[idx].format = fmt;
            self.buffers[idx].modified = false;
            self.buffers[idx].filename = path.to_path_buf();
            if self.settings.locking {
                self.remove_lock(idx);
                self.locks[idx] = self.create_lock(path);
            }
        }
        let suffix = match fmt {
            FileFormat::Dos if dos => " (DOS format)",
            _ => "",
        };
        self.rows_report = true;
        self.set_status(format!("[ Wrote {}{} ]", line_phrase(lines), suffix));
        self.edit_counter = self.edit_counter.wrapping_add(1);
        self.preview.dirty = true;
        self.confirm_needed_after_save = None;
        Ok(())
    }

    // ----- search & replace core -----

    fn open_search_prompt(&mut self, backwards: bool, replace: bool) {
        let kind = PromptKind::WhereIs {
            regex: self.search.regex,
            case_sensitive: self.search.case_sensitive,
            backwards,
            replace,
        };
        let prompt = Prompt::new(kind, String::new(), self.from_dir_string());
        self.mode = Mode::Prompt(prompt);
    }

    fn open_goto_prompt(&mut self) {
        let kind = PromptKind::GoToLine {
            text_mode: false,
            regex: self.search.regex,
            case_sensitive: self.search.case_sensitive,
            backwards: false,
        };
        self.mode = Mode::Prompt(Prompt::new(kind, String::new(), self.from_dir_string()));
    }

    fn open_read_prompt(&mut self) {
        let kind = PromptKind::ReadFile { new_buffer: self.settings.multibuffer, noconvert: self.settings.noconvert };
        self.mode = Mode::Prompt(Prompt::new(kind, String::new(), self.from_dir_string()));
    }

    fn open_execute_prompt(&mut self, new_buffer: bool, pipe: bool, insert_output: bool) {
        let kind = PromptKind::Execute { new_buffer, pipe, insert_output };
        let input = std::mem::take(&mut self.foretext);
        self.mode = Mode::Prompt(Prompt::new(kind, input, self.from_dir_string()));
    }

    fn repeat_search(&mut self, backward: bool) {
        if self.search.last.is_empty() {
            self.open_search_prompt(backward, false);
            return;
        }
        let needle = self.search.last.clone();
        let regex = self.search.regex;
        let cs = self.search.case_sensitive;
        let doc = self.doc();
        let (found, wrapped) = if backward {
            if doc.cursor == Pos::default() {
                (doc.find_backward(self.end_pos(), &needle, regex, cs), true)
            } else {
                let from = self.step_back_pos(doc.cursor);
                if let Some(m) = doc.find_backward(from, &needle, regex, cs) {
                    (Some(m), false)
                } else if let Some(m) = doc.find_backward(self.end_pos(), &needle, regex, cs) {
                    (Some(m), true)
                } else {
                    (None, false)
                }
            }
        } else {
            let from = self.step_forward_pos(doc.cursor);
            if let Some(m) = doc.find_forward(from, &needle, regex, cs) {
                (Some(m), false)
            } else if let Some(m) = doc.find_forward(Pos::default(), &needle, regex, cs) {
                (Some(m), true)
            } else {
                (None, false)
            }
        };
        self.search.backwards = backward;
        if let Some((a, b)) = found {
            self.doc_mut().clear_mark();
            self.doc_mut().set_cursor(a);
            self.snug_search_viewport(b);
            if wrapped { self.set_status("[ Search Wrapped ]"); } else { self.wipe_status(); }
        } else {
            self.set_error(format!("[ \"{}\" not found ]", needle));
        }
    }

    fn step_forward_pos(&self, p: Pos) -> Pos {
        let line = &self.doc().lines[p.line];
        if p.col < line.len() {
            let next = line[p.col..].char_indices().nth(1).map(|(i, _)| i).unwrap_or(line.len() - p.col);
            Pos { line: p.line, col: p.col + next }
        } else if p.line + 1 < self.doc().lines.len() {
            Pos { line: p.line + 1, col: 0 }
        } else {
            p
        }
    }

    fn step_back_pos(&self, p: Pos) -> Pos {
        if p.col > 0 {
            let line = &self.doc().lines[p.line];
            let prev = line[..p.col].char_indices().next_back().map(|(i, _)| i).unwrap_or(0);
            Pos { line: p.line, col: prev }
        } else if p.line > 0 {
            Pos { line: p.line - 1, col: self.doc().lines[p.line - 1].len() }
        } else {
            p
        }
    }

    fn end_pos(&self) -> Pos {
        let last = self.doc().lines.len() - 1;
        Pos { line: last, col: self.doc().lines[last].len() }
    }

    fn find_from_cursor(&self, needle: &str, regex: bool, cs: bool, backward: bool) -> (Option<(Pos, Pos)>, bool) {
        let doc = self.doc();
        if backward {
            if doc.cursor == Pos::default() {
                if let Some(m) = doc.find_backward(self.end_pos(), needle, regex, cs) {
                    return (Some(m), true);
                }
                return (None, false);
            }
            let from = self.step_back_pos(doc.cursor);
            if let Some(m) = doc.find_backward(from, needle, regex, cs) {
                return (Some(m), false);
            }
            if let Some(m) = doc.find_backward(self.end_pos(), needle, regex, cs) {
                return (Some(m), true);
            }
            (None, false)
        } else {
            let from = self.step_forward_pos(doc.cursor);
            if let Some(m) = doc.find_forward(from, needle, regex, cs) {
                return (Some(m), false);
            }
            if let Some(m) = doc.find_forward(Pos::default(), needle, regex, cs) {
                return (Some(m), true);
            }
            (None, false)
        }
    }

    fn do_search(&mut self, needle: &str, regex: bool, cs: bool, backward: bool) {
        self.search.last = needle.to_string();
        self.search.regex = regex;
        self.search.case_sensitive = cs;
        self.search.backwards = backward;
        if !needle.is_empty() {
            push_history(&mut self.search_history, needle);
        }
        let (found, wrapped) = self.find_from_cursor(needle, regex, cs, backward);
        if let Some((a, b)) = found {
            self.doc_mut().clear_mark();
            self.doc_mut().set_cursor(a);
            self.snug_search_viewport(b);
            if wrapped { self.set_status("[ Search Wrapped ]"); } else { self.wipe_status(); }
        } else {
            self.set_error(format!("[ \"{}\" not found ]", needle));
        }
    }

    fn start_replace_flow(&mut self, find: String, replace: String, regex: bool, cs: bool, backwards: bool) {
        if find.is_empty() {
            self.mode = Mode::Edit;
            return;
        }
        self.search.last = find.clone();
        self.last_replace = replace.clone();
        self.search.regex = regex;
        self.search.case_sensitive = cs;
        self.search.backwards = backwards;
        push_history(&mut self.search_history, &find);
        push_history(&mut self.replace_history, &replace);
        let mut state = ReplaceState {
            find,
            replace,
            regex,
            case_sensitive: cs,
            backwards,
            next_from: self.doc().cursor,
            start: self.doc().cursor,
            wrapped: false,
            had_match: false,
            count: 0,
            current_match: None,
            started: false,
        };
        if self.advance_replace_match(&mut state) {
            self.show_replace_match(&state);
            self.mode = Mode::ConfirmReplace(state);
        } else {
            self.finish_replace(state);
        }
    }

    fn advance_replace_match(&mut self, state: &mut ReplaceState) -> bool {
        let doc = self.doc();
        let found: Option<((Pos, Pos), bool)> = if state.backwards {
            let from = self.step_back_pos(state.next_from);
            if let Some(m) = doc.find_backward(from, &state.find, state.regex, state.case_sensitive) {
                Some((m, false))
            } else if !state.wrapped {
                doc.find_backward(self.end_pos(), &state.find, state.regex, state.case_sensitive).map(|m| (m, true))
            } else {
                None
            }
        } else {
            if let Some(m) = doc.find_forward(state.next_from, &state.find, state.regex, state.case_sensitive) {
                Some((m, false))
            } else if !state.wrapped {
                doc.find_forward(Pos::default(), &state.find, state.regex, state.case_sensitive).map(|m| (m, true))
            } else {
                None
            }
        };
        match found {
            Some(((a, b), wrapped)) => {
                if wrapped {
                    // Never revisit text that the initial pass already traversed.
                    let revisit = if state.backwards { a < state.start } else { a >= state.start };
                    if revisit {
                        state.current_match = None;
                        return false;
                    }
                }
                state.wrapped |= wrapped;
                state.current_match = Some((a, b));
                state.started = true;
                state.next_from = b;
                state.had_match = true;
                true
            }
            None => {
                state.current_match = None;
                false
            }
        }
    }

    // ----- execute / spell / linter / formatter -----

    fn execute_command(&mut self, cmdline: &str, new_buffer: bool, pipe: bool, insert_output: bool) {
        if cmdline.trim().is_empty() {
            self.mode = Mode::Edit;
            return;
        }
        push_history(&mut self.execute_history, cmdline);
        let (should_pipe, capture_output, real_cmd) = if let Some(rest) = cmdline.strip_prefix("||") {
            (true, false, rest)
        } else if let Some(rest) = cmdline.strip_prefix('|') {
            (true, true, rest)
        } else {
            (pipe, true, cmdline)
        };
        let doc = self.doc();
        let selection = doc.selected_range();
        let input_text = if should_pipe {
            selection.map(|(a, b)| {
                // Rebuild the selected text from the current document.
                let mut s = String::new();
                if a.line == b.line {
                    s.push_str(&doc.lines[a.line][a.col..b.col]);
                } else {
                    s.push_str(&doc.lines[a.line][a.col..]);
                    for l in &doc.lines[a.line + 1..b.line] {
                        s.push('\n');
                        s.push_str(l);
                    }
                    s.push('\n');
                    s.push_str(&doc.lines[b.line][..b.col]);
                }
                s
            }).unwrap_or_else(|| doc.text())
        } else {
            String::new()
        };
        let mut cmd = Command::new("sh");
        cmd.arg("-c").arg(real_cmd);
        if capture_output {
            cmd.stdout(Stdio::piped());
        } else {
            cmd.stdout(Stdio::inherit());
        }
        cmd.stderr(Stdio::piped());
        if should_pipe {
            cmd.stdin(Stdio::piped());
        } else {
            cmd.stdin(Stdio::null());
        }
        let child = cmd.spawn();
        let output = match child {
            Ok(mut child) => {
                if should_pipe {
                    if let Some(mut stdin) = child.stdin.take() {
                        let _ = stdin.write_all(input_text.as_bytes());
                    }
                }
                child.wait_with_output()
            }
            Err(e) => Err(e),
        };
        match output {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                if should_pipe {
                    let opts = self.edit_opts();
                    if let Some((a, b)) = selection {
                        // Select the same region again, then replace via paste-like insertion.
                        let d = self.doc_mut();
                        d.mark = Some(a);
                        d.cursor = b;
                        let _ = d.delete_selection();
                        d.set_cursor(a);
                        d.insert_text(&stdout, &opts);
                    } else {
                        let end = self.end_pos();
                        let d = self.doc_mut();
                        let _ = d.replace_range(Pos::default(), end, &stdout);
                    }
                    self.after_edit();
                    if !out.status.success() {
                        if !stderr.is_empty() { self.set_error(stderr); } else { self.set_error("[ Error: --- ]"); }
                    } else {
                        let n = output_line_count(&stdout);
                        self.set_status(format!("[ Read {} ]", line_phrase(n)));
                    }
                } else if new_buffer {
                    let mut d = Document::from_content(stdout.as_bytes(), PathBuf::new(), self.settings.noconvert, FileFormat::Unix);
                    if self.settings.unix { d.format = FileFormat::Unix; }
                    d.modified = true;
                    self.buffers.push(d);
                    self.views.push(ViewState::default());
                    self.locks.push(None);
                    self.more_than_one = true;
                    self.current = self.buffers.len() - 1;
                    self.edit_counter += 1;
                    self.highlight = None;
                    self.wipe_status();
                } else {
                    if insert_output || !new_buffer {
                        let opts = self.edit_opts();
                        self.doc_mut().insert_text(&stdout, &opts);
                        self.after_edit();
                    }
                    if !out.status.success() {
                        self.set_error("[ Error: --- ]");
                    } else {
                        let n = output_line_count(&stdout);
                        self.set_status(format!("[ Read {} ]", line_phrase(n)));
                    }
                }
            }
            Err(e) => self.set_error(format!("Error executing command: {}", e)),
        }
        self.mode = Mode::Edit;
        if self.settings.locking && !self.settings.view {
            // nothing extra
        }
    }

    fn run_spell(&mut self) {
        if self.settings.restricted {
            self.set_error("Spell checking is disabled in restricted mode");
            return;
        }
        let opts = self.edit_opts();
        let marked = self.doc().selected_range();
        let text = if let Some((a, b)) = marked {
            let d = self.doc();
            let mut s = String::new();
            if a.line == b.line { s.push_str(&d.lines[a.line][a.col..b.col]); } else {
                s.push_str(&d.lines[a.line][a.col..]);
                for l in &d.lines[a.line + 1..b.line] { s.push('\n'); s.push_str(l); }
                s.push('\n');
                s.push_str(&d.lines[b.line][..b.col]);
            }
            s
        } else {
            self.doc().text()
        };
        let tmp = std::env::temp_dir().join(format!("nanomd-spell-{}.txt", std::process::id()));
        if let Err(e) = std::fs::write(&tmp, &text) {
            self.set_error(format!("Spell check failed: {}", e));
            return;
        }
        let speller = self.settings.speller.clone();
        // The configured speller may include arguments (e.g. "aspell -x -c").
        let mut parts = speller.split_whitespace();
        let prog = parts.next().unwrap_or("spell");
        let output = Command::new(prog).args(parts).arg(&tmp).output();
        match output {
            Ok(o) if o.status.success() => {
                let corrected = String::from_utf8_lossy(&std::fs::read(&tmp).unwrap_or_default()).into_owned();
                let _ = std::fs::remove_file(&tmp);
                if let Some((a, b)) = marked {
                    let d = self.doc_mut();
                    d.mark = Some(a);
                    d.cursor = b;
                    let _ = d.delete_selection();
                    d.set_cursor(a);
                    d.insert_text(&corrected, &opts);
                } else {
                    let end = self.end_pos();
                    let _ = self.doc_mut().replace_range(Pos::default(), end, &corrected);
                }
                self.after_edit();
                self.wipe_status();
            }
            Ok(o) => {
                let _ = std::fs::remove_file(&tmp);
                let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
                self.set_error(format!("Spell check failed: {}", if err.is_empty() { "speller exited with an error".into() } else { err }));
            }
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                self.set_error(format!("Spell check failed: {} ({})", e, speller));
            }
        }
    }

    fn run_linter(&mut self) {
        if self.settings.restricted {
            self.set_error("Linter is disabled in restricted mode");
            return;
        }
        let cmd = self.highlight.as_ref().and_then(|c| c.linter.clone());
        let Some(cmd) = cmd else {
            self.set_status("[ No linter is defined for this type of file ]");
            return;
        };
        let ext = self.doc().filename.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
        let tmp = std::env::temp_dir().join(format!("nanomd-lint-{}{}", std::process::id(), ext));
        if let Err(e) = std::fs::write(&tmp, self.doc().text()) {
            self.set_error(format!("Linter failed: {}", e));
            return;
        }
        let mut parts = cmd.split_whitespace();
        let prog = parts.next().unwrap_or("");
        let output = Command::new(prog).args(parts).arg(&tmp).output();
        let _ = std::fs::remove_file(&tmp);
        match output {
            Ok(o) => {
                let text = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
                let mut messages = Vec::new();
                for line in text.lines() {
                    let mut it = line.splitn(4, ':');
                    let _file = it.next();
                    let ln = it.next().and_then(|s| s.trim().parse::<usize>().ok());
                    let rest: Vec<&str> = it.collect();
                    if let Some(ln) = ln {
                        let (col, msg) = if rest.len() == 2 {
                            (rest[0].trim().parse::<usize>().ok(), rest[1].trim().to_string())
                        } else {
                            (None, rest.join(":").trim().to_string())
                        };
                        messages.push(LinterMsg { line: ln, col: col.unwrap_or(1), msg });
                    }
                }
                if messages.is_empty() {
                    if o.status.success() {
                        self.set_status(format!("[ Zero messages from '{}' ]", cmd));
                    } else {
                        self.set_status(format!("[ Linter exited with {} ]", o.status.code().unwrap_or(-1)));
                    }
                    return;
                }
                self.enter_linter(LinterState { messages, index: 0 });
            }
            Err(e) => self.set_error(format!("Linter failed: {} ({})", e, cmd)),
        }
    }

    fn enter_linter(&mut self, state: LinterState) {
        self.mode = Mode::Linter(state);
        self.apply_linter_message();
    }

    fn apply_linter_message(&mut self) {
        let (line, col, msg) = match &self.mode {
            Mode::Linter(state) => {
                let Some(m) = state.messages.get(state.index) else { return };
                (m.line, m.col, m.msg.clone())
            }
            _ => return,
        };
        let target = line.saturating_sub(1).min(self.doc().lines.len().saturating_sub(1));
        let opts = self.edit_opts();
        let bcol = self.doc().col_for_display(target, col.saturating_sub(1), &opts);
        self.doc_mut().set_cursor(Pos { line: target, col: bcol });
        self.doc_mut().clear_mark();
        let l = self.layout();
        let half = (l.edit_h / 2) as usize;
        self.views[self.current].top_line = target.saturating_sub(half);
        self.status = format!("[ {} ]", msg);
        self.status_is_error = false;
        self.status_ttl = 0;
        self.renderer.invalidate();
    }

    fn handle_linter_key(&mut self, mut state: LinterState, ev: KeyEvent) {
        let chord = keys::chord_of(&ev).unwrap_or_default();
        let modern = self.keymap.is_modern();
        match chord.as_str() {
            "Enter" | "^C" | "^X" | "Esc" => {
                self.mode = Mode::Edit;
                self.wipe_status();
                self.renderer.invalidate();
                return;
            }
            "PgUp" | "^Up" | "M-7" => {
                if state.index > 0 { state.index -= 1; }
                self.mode = Mode::Linter(state);
                self.apply_linter_message();
                return;
            }
            "^Y" if !modern => {
                if state.index > 0 { state.index -= 1; }
                self.mode = Mode::Linter(state);
                self.apply_linter_message();
                return;
            }
            "PgDn" | "^Down" | "M-8" => {
                if state.index + 1 < state.messages.len() { state.index += 1; }
                self.mode = Mode::Linter(state);
                self.apply_linter_message();
                return;
            }
            "^V" if !modern => {
                if state.index + 1 < state.messages.len() { state.index += 1; }
                self.mode = Mode::Linter(state);
                self.apply_linter_message();
                return;
            }
            "^G" if !modern => {
                self.mode = Mode::Linter(state);
                self.enter_help();
                return;
            }
            _ => {}
        }
        self.mode = Mode::Linter(state);
    }

    fn run_formatter(&mut self) {
        if self.settings.restricted {
            self.set_error("Formatter is disabled in restricted mode");
            return;
        }
        let cmd = self.highlight.as_ref().and_then(|c| c.formatter.clone());
        let Some(cmd) = cmd else {
            self.set_status("No formatter defined for this syntax");
            return;
        };
        let mut child = match Command::new("sh").arg("-c").arg(&cmd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
            Ok(c) => c,
            Err(e) => { self.set_error(format!("Formatter failed: {}", e)); return; }
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(self.doc().text().as_bytes());
        }
        match child.wait_with_output() {
            Ok(o) if o.status.success() => {
                let text = String::from_utf8_lossy(&o.stdout).into_owned();
                let end = self.end_pos();
                if self.doc_mut().replace_range(Pos::default(), end, &text).is_ok() {
                    if text.ends_with('\n') {
                        // replace_range splits properly; remove a duplicate empty trailing line if any.
                    }
                    self.after_edit();
                    self.wipe_status();
                }
            }
            Ok(o) => {
                let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
                self.set_error(format!("Formatter failed: {}", err));
            }
            Err(e) => self.set_error(format!("Formatter failed: {}", e)),
        }
    }

    // ----- prompt input -----

    fn current_history(&self, kind: HistoryKind) -> &Vec<String> {
        match kind {
            HistoryKind::Search => &self.search_history,
            HistoryKind::Replace => &self.replace_history,
            HistoryKind::Execute => &self.execute_history,
            HistoryKind::None => &self.replace_history,
        }
    }

    fn handle_prompt_key(&mut self, mut prompt: Prompt, ev: KeyEvent) {
        if let PromptKind::SaveConfirm { then } = prompt.kind.clone() {
            let chord = keys::chord_of(&ev).unwrap_or_default();
            let ch = match ev.code {
                KeyCode::Char(c) => Some(c.to_ascii_lowercase()),
                _ => None,
            };
            if let Some('y') = ch {
                self.mode = Mode::Edit;
                self.open_write_prompt_with_then(Some(then));
                return;
            }
            if let Some('n') = ch {
                self.mode = Mode::Edit;
                self.confirm_needed_after_save = None;
                self.close_current_now();
                return;
            }
            if chord == "^Q" || (chord == "^X" && !self.keymap.is_modern()) {
                self.mode = Mode::Edit;
                self.confirm_needed_after_save = None;
                self.exit_code = 2;
                self.close_current_now();
                return;
            }
            if chord == "^C" || chord == "Esc" || chord == "^G" || chord == "F2" {
                self.mode = Mode::Edit;
                self.confirm_needed_after_save = None;
                self.set_status("[ Cancelled ]");
                return;
            }
            self.mode = Mode::Prompt(prompt);
            return;
        }
        if let PromptKind::SaveAsConfirm { path, dos, append, prepend, backup } = prompt.kind.clone() {
            let ch = match ev.code {
                KeyCode::Char(c) => Some(c.to_ascii_lowercase()),
                _ => None,
            };
            if let Some('y') = ch {
                self.mode = Mode::Edit;
                let then = self.confirm_needed_after_save.take();
                if self.write_buffer_to(Path::new(&path), dos, append, prepend, backup).is_ok() && then.is_some() {
                    self.close_current_now();
                }
                return;
            }
            if let Some('n') = ch {
                let kind = PromptKind::WriteFile { dos, append, prepend, backup };
                self.mode = Mode::Prompt(Prompt::new(kind, path, self.from_dir_string()));
                return;
            }
            let chord = keys::chord_of(&ev).unwrap_or_default();
            if chord == "^C" || chord == "Esc" || chord == "^G" {
                self.mode = Mode::Edit;
                self.confirm_needed_after_save = None;
                self.set_status("[ Cancelled ]");
                return;
            }
            self.mode = Mode::Prompt(prompt);
            return;
        }
        let chord = keys::chord_of(&ev).unwrap_or_default();
        if chord == "^C" || chord == "Esc" || chord == "F2" {
            self.mode = Mode::Edit;
            self.confirm_needed_after_save = None;
            self.set_status("[ Cancelled ]");
            return;
        }
        let help_chord = if self.keymap.is_modern() { "^H" } else { "^G" };
        if chord == help_chord || chord == "F1" {
            self.mode = Mode::Edit;
            self.enter_help();
            return;
        }
        // History navigation (^P/Up older, ^N/Down newer).
        let hk = prompt.kind.history_kind();
        if hk != HistoryKind::None && matches!(chord.as_str(), "^P" | "Up" | "^N" | "Down") {
            let older = chord == "^P" || chord == "Up";
            let list = self.current_history(hk).clone();
            if !list.is_empty() {
                match prompt.hist_index {
                    None => {
                        if older {
                            prompt.saved_input = prompt.input.clone();
                            let idx = list.len() - 1;
                            prompt.hist_index = Some(idx);
                            prompt.input = list[idx].clone();
                            prompt.cursor = char_len(&prompt.input);
                        }
                    }
                    Some(idx) => {
                        if older {
                            if idx > 0 {
                                prompt.hist_index = Some(idx - 1);
                                prompt.input = list[idx - 1].clone();
                                prompt.cursor = char_len(&prompt.input);
                            }
                        } else if idx + 1 >= list.len() {
                            prompt.hist_index = None;
                            prompt.input = std::mem::take(&mut prompt.saved_input);
                            prompt.cursor = char_len(&prompt.input);
                        } else {
                            prompt.hist_index = Some(idx + 1);
                            prompt.input = list[idx + 1].clone();
                            prompt.cursor = char_len(&prompt.input);
                        }
                    }
                }
            }
            self.mode = Mode::Prompt(prompt);
            return;
        }
        // Prompt-specific toggles and transitions.
        let kind = prompt.kind.clone();
        match kind {
            PromptKind::WhereIs { regex, case_sensitive, backwards, replace } => match chord.as_str() {
                "M-C" => { prompt.kind = PromptKind::WhereIs { regex, case_sensitive: !case_sensitive, backwards, replace }; self.mode = Mode::Prompt(prompt); return; }
                "M-R" => { prompt.kind = PromptKind::WhereIs { regex: !regex, case_sensitive, backwards, replace }; self.mode = Mode::Prompt(prompt); return; }
                "M-B" => { prompt.kind = PromptKind::WhereIs { regex, case_sensitive, backwards: !backwards, replace }; self.mode = Mode::Prompt(prompt); return; }
                "^R" => { prompt.kind = PromptKind::WhereIs { regex, case_sensitive, backwards, replace: !replace }; self.mode = Mode::Prompt(prompt); return; }
                "^T" | "^_" => {
                    let nk = PromptKind::GoToLine { text_mode: false, regex, case_sensitive, backwards: false };
                    let mut np = Prompt::new(nk, prompt.input.clone(), self.from_dir_string());
                    np.cursor = prompt.cursor;
                    self.mode = Mode::Prompt(np);
                    return;
                }
                "^Y" => { self.mode = Mode::Edit; self.wipe_status(); self.dispatch_action(Action::FirstLine); return; }
                "^V" => { self.mode = Mode::Edit; self.wipe_status(); self.dispatch_action(Action::LastLine); return; }
                _ => { if self.prompt_text_edit(&mut prompt, ev) { self.mode = Mode::Prompt(prompt); } return; }
            },
            PromptKind::ReplaceWith { find, regex, case_sensitive, backwards } => match chord.as_str() {
                "M-C" => {
                    prompt.kind = PromptKind::WhereIs { regex, case_sensitive: !case_sensitive, backwards, replace: true };
                    prompt.input = find; prompt.cursor = char_len(&prompt.input);
                    self.mode = Mode::Prompt(prompt); return;
                }
                "M-R" => {
                    prompt.kind = PromptKind::WhereIs { regex: !regex, case_sensitive, backwards, replace: true };
                    prompt.input = find; prompt.cursor = char_len(&prompt.input);
                    self.mode = Mode::Prompt(prompt); return;
                }
                "^R" => {
                    prompt.kind = PromptKind::WhereIs { regex, case_sensitive, backwards, replace: false };
                    prompt.input = find; prompt.cursor = char_len(&prompt.input);
                    self.mode = Mode::Prompt(prompt); return;
                }
                _ => { if self.prompt_text_edit(&mut prompt, ev) { self.mode = Mode::Prompt(prompt); } return; }
            },
            PromptKind::GoToLine { text_mode, regex, case_sensitive, backwards } => match chord.as_str() {
                "^T" | "^_" => {
                    let nk = PromptKind::WhereIs { regex, case_sensitive, backwards: false, replace: false };
                    let mut np = Prompt::new(nk, prompt.input.clone(), self.from_dir_string());
                    np.cursor = prompt.cursor;
                    self.mode = Mode::Prompt(np);
                    return;
                }
                "^Y" => { self.mode = Mode::Edit; self.wipe_status(); self.dispatch_action(Action::FirstLine); return; }
                "^V" => { self.mode = Mode::Edit; self.wipe_status(); self.dispatch_action(Action::LastLine); return; }
                "^W" => { self.mode = Mode::Edit; self.wipe_status(); self.dispatch_action(Action::ParaBegin); return; }
                "^O" => { self.mode = Mode::Edit; self.wipe_status(); self.dispatch_action(Action::ParaEnd); return; }
                "M-C" if text_mode => {
                    prompt.kind = PromptKind::GoToLine { text_mode, regex, case_sensitive: !case_sensitive, backwards };
                    self.mode = Mode::Prompt(prompt); return;
                }
                "M-R" if text_mode => {
                    prompt.kind = PromptKind::GoToLine { text_mode, regex: !regex, case_sensitive, backwards };
                    self.mode = Mode::Prompt(prompt); return;
                }
                "M-B" if text_mode => {
                    prompt.kind = PromptKind::GoToLine { text_mode, regex, case_sensitive, backwards: !backwards };
                    self.mode = Mode::Prompt(prompt); return;
                }
                _ => { if self.prompt_text_edit(&mut prompt, ev) { self.mode = Mode::Prompt(prompt); } return; }
            },
            PromptKind::WriteFile { dos, append, prepend, backup } => match chord.as_str() {
                "M-D" => { prompt.kind = PromptKind::WriteFile { dos: !dos, append, prepend, backup }; self.mode = Mode::Prompt(prompt); return; }
                "M-A" => {
                    let new_append = !append;
                    prompt.kind = PromptKind::WriteFile { dos, append: new_append, prepend: if new_append { false } else { prepend }, backup };
                    if new_append { prompt.input.clear(); prompt.cursor = 0; prompt.hist_index = None; }
                    self.mode = Mode::Prompt(prompt); return;
                }
                "M-P" => {
                    let new_prepend = !prepend;
                    prompt.kind = PromptKind::WriteFile { dos, append: if new_prepend { false } else { append }, prepend: new_prepend, backup };
                    if new_prepend { prompt.input.clear(); prompt.cursor = 0; prompt.hist_index = None; }
                    self.mode = Mode::Prompt(prompt); return;
                }
                "M-B" => {
                    let nb = !backup;
                    self.write_backup_persist = nb;
                    prompt.kind = PromptKind::WriteFile { dos, append, prepend, backup: nb };
                    self.mode = Mode::Prompt(prompt); return;
                }
                "^T" => { self.open_browser_for_prompt(prompt); return; }
                "^Q" if !self.settings.preserve => {
                    self.mode = Mode::Edit;
                    self.exit_code = 2;
                    self.close_buffer_without_saving();
                    return;
                }
                _ => { if self.prompt_text_edit(&mut prompt, ev) { self.mode = Mode::Prompt(prompt); } return; }
            },
            PromptKind::ReadFile { new_buffer, noconvert } => match chord.as_str() {
                "M-F" => { prompt.kind = PromptKind::ReadFile { new_buffer: !new_buffer, noconvert }; self.mode = Mode::Prompt(prompt); return; }
                "M-N" => { prompt.kind = PromptKind::ReadFile { new_buffer, noconvert: !noconvert }; self.mode = Mode::Prompt(prompt); return; }
                "^X" => {
                    let nk = PromptKind::Execute { new_buffer, pipe: false, insert_output: true };
                    self.mode = Mode::Prompt(Prompt::new(nk, String::new(), self.from_dir_string()));
                    return;
                }
                "^T" => { self.open_browser_for_prompt(prompt); return; }
                _ => { if self.prompt_text_edit(&mut prompt, ev) { self.mode = Mode::Prompt(prompt); } return; }
            },
            PromptKind::Execute { new_buffer, pipe, insert_output } => match chord.as_str() {
                "M-F" => { prompt.kind = PromptKind::Execute { new_buffer: !new_buffer, pipe, insert_output }; self.mode = Mode::Prompt(prompt); return; }
                "M-\\" => { prompt.kind = PromptKind::Execute { new_buffer, pipe: !pipe, insert_output }; self.mode = Mode::Prompt(prompt); return; }
                "^X" => {
                    let nk = PromptKind::ReadFile { new_buffer, noconvert: self.settings.noconvert };
                    prompt.kind = nk;
                    self.mode = Mode::Prompt(prompt); return;
                }
                "^T" | "^S" => { self.foretext = prompt.input.clone(); self.mode = Mode::Edit; self.run_spell(); return; }
                "^J" => { self.foretext = prompt.input.clone(); self.mode = Mode::Edit; self.dispatch_action(Action::FullJustify); return; }
                "^V" => { self.foretext = prompt.input.clone(); self.mode = Mode::Edit; self.dispatch_action(Action::CutTillEof); return; }
                "^Y" => { self.foretext = prompt.input.clone(); self.mode = Mode::Edit; self.run_linter(); return; }
                "^O" => { self.foretext = prompt.input.clone(); self.mode = Mode::Edit; self.run_formatter(); return; }
                "^Z" => { self.foretext = prompt.input.clone(); self.suspend(); self.mode = Mode::Prompt(prompt); return; }
                _ => { if self.prompt_text_edit(&mut prompt, ev) { self.mode = Mode::Prompt(prompt); } return; }
            },
            PromptKind::SaveConfirm { .. } | PromptKind::SaveAsConfirm { .. } => { self.mode = Mode::Edit; }
        }
    }

    /// Edit prompt text. Returns `true` while the prompt stays open, or
    /// `false` when Enter has submitted it (the mode has then been set).
    fn prompt_text_edit(&mut self, prompt: &mut Prompt, ev: KeyEvent) -> bool {
        match ev.code {
            KeyCode::Left => { if prompt.cursor > 0 { prompt.cursor -= 1; } }
            KeyCode::Right => { let n = char_len(&prompt.input); if prompt.cursor < n { prompt.cursor += 1; } }
            KeyCode::Home => prompt.cursor = 0,
            KeyCode::End => prompt.cursor = char_len(&prompt.input),
            KeyCode::Backspace => {
                if prompt.cursor > 0 {
                    let start = byte_index(&prompt.input, prompt.cursor - 1);
                    let end = byte_index(&prompt.input, prompt.cursor);
                    prompt.input.replace_range(start..end, "");
                    prompt.cursor -= 1;
                    prompt.hist_index = None;
                }
            }
            KeyCode::Delete => {
                let n = char_len(&prompt.input);
                if prompt.cursor < n {
                    let start = byte_index(&prompt.input, prompt.cursor);
                    let end = byte_index(&prompt.input, prompt.cursor + 1);
                    prompt.input.replace_range(start..end, "");
                    prompt.hist_index = None;
                }
            }
            KeyCode::Char('k') if ev.modifiers.contains(KeyModifiers::CONTROL) => {
                let start = byte_index(&prompt.input, prompt.cursor);
                prompt.input.truncate(start);
                prompt.hist_index = None;
            }
            KeyCode::Char('u') if ev.modifiers.contains(KeyModifiers::CONTROL) => {
                let end = byte_index(&prompt.input, prompt.cursor);
                prompt.input.replace_range(..end, "");
                prompt.cursor = 0;
                prompt.hist_index = None;
            }
            KeyCode::Tab => {
                if matches!(prompt.kind, PromptKind::WriteFile { .. } | PromptKind::ReadFile { .. }) {
                    self.complete_prompt_filename(prompt);
                }
            }
            KeyCode::Enter => {
                let taken = prompt.clone();
                self.submit_prompt(taken);
                return false;
            }
            KeyCode::Char(c) => {
                if ev.modifiers.is_empty() || ev.modifiers == KeyModifiers::SHIFT {
                    let at = byte_index(&prompt.input, prompt.cursor);
                    prompt.input.insert(at, c);
                    prompt.cursor += 1;
                    prompt.hist_index = None;
                }
            }
            _ => {}
        }
        true
    }

    fn complete_prompt_filename(&mut self, prompt: &mut Prompt) {
        let input = prompt.input.clone();
        let (dir, prefix) = match input.rfind('/') {
            Some(pos) => (PathBuf::from(&input[..=pos]), input[pos + 1..].to_string()),
            None => (PathBuf::from("."), input.clone()),
        };
        let search_dir = if dir.as_os_str().is_empty() { PathBuf::from(".") } else { dir.clone() };
        let Ok(rd) = std::fs::read_dir(&search_dir) else { return };
        let mut names: Vec<(String, bool)> = Vec::new();
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with(&prefix) && (prefix.starts_with('.') || !name.starts_with('.')) {
                let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
                names.push((name, is_dir));
            }
        }
        names.sort_by(|a, b| a.0.cmp(&b.0));
        if names.is_empty() {
            return;
        }
        let common = names.iter().map(|(n, _)| n.as_str()).reduce(|a, b| {
            let mut k = 0;
            for (ca, cb) in a.chars().zip(b.chars()) {
                if ca == cb { k += ca.len_utf8(); } else { break; }
            }
            &a[..k]
        }).unwrap_or("").to_string();
        let replacement = if names.len() == 1 {
            let (name, is_dir) = &names[0];
            format!("{}{}{}", if input.rfind('/').is_some() { input[..=input.rfind('/').unwrap()].to_string() } else { String::new() }, name, if *is_dir { "/" } else { "" })
        } else {
            let base = match input.rfind('/') { Some(pos) => &input[..=pos], None => "" };
            format!("{}{}", base, common)
        };
        if replacement != prompt.input {
            prompt.input = replacement;
            prompt.cursor = char_len(&prompt.input);
        }
    }

    fn prompt_from_dir(&self) -> String {
        self.from_dir_string()
    }

    fn submit_prompt(&mut self, prompt: Prompt) {
        match prompt.kind {
            PromptKind::WhereIs { regex, case_sensitive, backwards, replace } => {
                // Keep toggle state even when the search is empty / cancelled.
                self.search.regex = regex;
                self.search.case_sensitive = case_sensitive;
                self.search.backwards = backwards;
                let needle = if prompt.input.is_empty() { self.search.last.clone() } else { prompt.input.clone() };
                if needle.is_empty() {
                    self.mode = Mode::Edit;
                    self.wipe_status();
                    return;
                }
                if replace {
                    let kind = PromptKind::ReplaceWith {
                        find: needle,
                        regex,
                        case_sensitive,
                        backwards,
                    };
                    self.mode = Mode::Prompt(Prompt::new(kind, String::new(), self.prompt_from_dir()));
                } else {
                    self.mode = Mode::Edit;
                    self.do_search(&needle, regex, case_sensitive, backwards);
                }
            }
            PromptKind::ReplaceWith { find, regex, case_sensitive, backwards } => {
                let replace = prompt.input.clone();
                self.mode = Mode::Edit;
                self.start_replace_flow(find, replace, regex, case_sensitive, backwards);
            }
            PromptKind::GoToLine { text_mode, regex, case_sensitive, backwards } => {
                self.mode = Mode::Edit;
                if text_mode {
                    if prompt.input.is_empty() {
                        self.wipe_status();
                        return;
                    }
                    self.do_search(&prompt.input, regex, case_sensitive, backwards);
                } else {
                    self.goto_line_column(&prompt.input);
                }
            }
            PromptKind::WriteFile { dos, append, prepend, backup } => {
                self.mode = Mode::Edit;
                let path = PathBuf::from(prompt.input.trim());
                if path.as_os_str().is_empty() {
                    self.set_error("Cannot write: no filename");
                    return;
                }
                let current = self.doc().filename.clone();
                let different = !current.as_os_str().is_empty() && absolute_path(&current) != absolute_path(&path) && !append && !prepend;
                if different {
                    let kind = PromptKind::SaveAsConfirm { path: prompt.input.clone(), dos, append, prepend, backup };
                    self.mode = Mode::Prompt(Prompt::new(kind, String::new(), self.from_dir_string()));
                    return;
                }
                let then = self.confirm_needed_after_save.take();
                if self.write_buffer_to(&path, dos, append, prepend, backup).is_ok() {
                    if then.is_some() {
                        self.close_current_now();
                    }
                }
                // write_buffer_to has already set the status / error.
            }
            PromptKind::ReadFile { new_buffer, noconvert } => {
                self.mode = Mode::Edit;
                let name = prompt.input.trim().to_string();
                if name.is_empty() {
                    return;
                }
                self.insert_file_from(&name, new_buffer, noconvert || self.settings.noconvert);
            }
            PromptKind::Execute { new_buffer, pipe, insert_output } => {
                self.mode = Mode::Edit;
                self.foretext.clear();
                self.execute_command(prompt.input.trim(), new_buffer, pipe, insert_output);
            }
            PromptKind::SaveConfirm { .. } | PromptKind::SaveAsConfirm { .. } => {}
        }
    }

    fn goto_line_column(&mut self, input: &str) {
        let input = input.trim();
        if input.is_empty() {
            self.set_status("[ Cancelled ]");
            return;
        }
        let mut relative = false;
        let mut body = input;
        if input.starts_with("++") || input.starts_with("--") {
            relative = true;
            body = &input[1..];
        }
        let split_at = body.find([',', '.', ':']);
        let (ls, cs) = match split_at {
            Some(i) => (body[..i].trim(), Some(body[i + 1..].trim())),
            None => (body, None),
        };
        let Ok(mut line) = ls.parse::<isize>() else {
            self.set_error("[ Invalid line or column number ]");
            return;
        };
        if relative {
            line += self.doc().cursor.line as isize + 1;
            if line < 1 { line = 1; }
        }
        let target = self.doc().resolve_line(line);
        let opts = self.edit_opts();
        let col0 = match cs {
            Some(c) => match c.parse::<isize>() {
                Ok(0) => 0,
                Ok(n) if n > 0 => (n - 1) as usize,
                Ok(n) => {
                    let len = self.doc().lines[target].chars().count() as isize;
                    (len + n + 1).max(1) as usize - 1
                }
                Err(_) => {
                    self.set_error("[ Invalid line or column number ]");
                    return;
                }
            },
            None => 0,
        };
        let bcol = self.doc().col_for_display(target, col0, &opts);
        self.doc_mut().clear_mark();
        self.doc_mut().set_cursor(Pos { line: target, col: bcol });
        self.rows_report = false;
        self.wipe_status();
    }

    fn insert_file_from(&mut self, name: &str, new_buffer: bool, noconvert: bool) {
        if self.settings.restricted {
            self.set_error(format!("Restricted mode: cannot read {}", name));
            return;
        }
        let path = if let Some(dir) = &self.settings.operatingdir {
            if !dir.is_empty() { Path::new(dir).join(name) } else { PathBuf::from(name) }
        } else {
            PathBuf::from(name)
        };
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                self.set_error(format!("Error reading {}: {}", path.display(), e));
                return;
            }
        };
        let mut incoming = Document::from_content(&bytes, path.clone(), noconvert, FileFormat::Unix);
        if self.settings.unix { incoming.format = FileFormat::Unix; }
        let text = incoming.text();
        if new_buffer {
            self.buffers.push(incoming);
            self.views.push(ViewState::default());
            self.locks.push(if self.settings.locking { self.create_lock(&path) } else { None });
            self.more_than_one = true;
            self.current = self.buffers.len() - 1;
            self.edit_counter += 1;
            self.highlight = None;
            self.set_status(format!("[ Read {} ]", line_phrase(reported_lines(&self.buffers[self.current]))));
        } else {
            let opts = self.edit_opts();
            let n = reported_lines(&incoming);
            self.doc_mut().insert_text(&text, &opts);
            self.after_edit();
            self.set_status(format!("[ Read {} ]", line_phrase(n)));
        }
    }

    // ----- replacement confirmation -----

    fn handle_replace_confirm_key(&mut self, mut state: ReplaceState, ev: KeyEvent) {
        if !state.started {
            state.start = self.doc().cursor;
            state.next_from = state.start;
            if !self.advance_replace_match(&mut state) {
                self.finish_replace(state);
                return;
            }
            self.show_replace_match(&state);
        }
        let ch = match ev.code {
            KeyCode::Char(c) => Some(c.to_ascii_lowercase()),
            _ => None,
        };
        let chord = keys::chord_of(&ev).unwrap_or_default();
        if chord == "^C" || chord == "Esc" || chord == "^G" || chord == "^X" || chord == "F2" {
            self.finish_replace(state);
            return;
        }
        match ch {
            Some('y') => {
                if let Some((a, b)) = state.current_match {
                    if self.doc_mut().replace_range(a, b, &state.replace).is_ok() {
                        state.count += 1;
                        self.after_edit();
                        if state.backwards {
                            state.next_from = a;
                        } else {
                            state.next_from = self.doc().cursor;
                        }
                    }
                }
                self.continue_replace(state);
            }
            Some('n') => {
                if let Some((a, b)) = state.current_match {
                    state.next_from = if state.backwards { a } else { b };
                }
                self.continue_replace(state);
            }
            Some('a') => {
                // "All" replaces from here to the end without wrapping back over
                // text that has already been visited (nano behaves the same way).
                state.wrapped = true;
                let mut guard = 0;
                while let Some((a, b)) = state.current_match {
                    guard += 1;
                    if guard > 100_000 { break; }
                    if self.doc_mut().replace_range(a, b, &state.replace).is_ok() {
                        state.count += 1;
                        self.after_edit();
                        if state.backwards {
                            state.next_from = a;
                        } else {
                            state.next_from = self.doc().cursor;
                        }
                    }
                    if !self.advance_replace_match(&mut state) {
                        break;
                    }
                }
                self.finish_replace(state);
            }
            _ => {
                self.show_replace_match(&state);
                self.mode = Mode::ConfirmReplace(state);
            }
        }
    }

    fn show_replace_match(&mut self, state: &ReplaceState) {
        if let Some((a, b)) = state.current_match {
            {
                let d = self.doc_mut();
                d.mark = Some(a);
                d.cursor = b;
                d.wanted_col = None;
            }
            self.snug_search_viewport(b);
        }
    }

    fn continue_replace(&mut self, mut state: ReplaceState) {
        self.doc_mut().clear_mark();
        if self.advance_replace_match(&mut state) {
            self.show_replace_match(&state);
            self.mode = Mode::ConfirmReplace(state);
        } else {
            self.finish_replace(state);
        }
    }

    fn finish_replace(&mut self, state: ReplaceState) {
        self.doc_mut().clear_mark();
        self.mode = Mode::Edit;
        self.doc_mut().set_cursor(state.start);
        if state.count > 0 || state.had_match {
            let word = if state.count == 1 { "occurrence" } else { "occurrences" };
            self.set_status(format!("[ Replaced {} {} ]", state.count, word));
        } else {
            self.set_error(format!("[ \"{}\" not found ]", state.find));
        }
    }

    // ----- preview -----

    // ----- preview -----

    fn enter_preview(&mut self) {
        self.mode = Mode::Preview;
        self.preview.dirty = true;
        self.preview.scroll = 0;
        self.wipe_status();
    }

    fn cycle_image_mode(&mut self) {
        self.image_mode = self.image_mode.cycle();
        self.preview.dirty = true;
        let proto = match (&self.image_mode, self.graphics) {
            (ImageMode::Off, _) | (ImageMode::Blocks, _) => String::new(),
            (_, Some(GraphicsProtocol::Kitty)) => " (kitty graphics)".into(),
            (_, Some(GraphicsProtocol::Iterm2)) => " (iTerm2 inline images)".into(),
            (_, Some(GraphicsProtocol::Sixel)) => " (sixel)".into(),
            (_, None) => " (half-block fallback)".into(),
        };
        self.set_status(format!("[ Image mode: {}{} ]", self.image_mode.label(), if self.image_mode == ImageMode::Auto && self.graphics.is_none() { " (half-block fallback)" } else { &proto }));
    }

    fn handle_preview_key(&mut self, ev: KeyEvent) {
        let chord = keys::chord_of(&ev).unwrap_or_default();
        if chord == "M-1" || chord == "Esc" || chord == "q" || chord == "Q" || chord == "^C" {
            self.mode = Mode::Edit;
            self.renderer.invalidate();
            self.wipe_status();
            return;
        }
        if chord == "M-2" {
            self.cycle_image_mode();
            return;
        }
        if chord == "^L" || chord == "F6" || chord == "M-W" {
            self.preview.dirty = true;
            self.set_status("[ Preview refreshed ]");
            return;
        }
        if chord == "^X" || chord == "F2" {
            // In preview, ^X goes back to editing instead of closing the buffer.
            self.mode = Mode::Edit;
            self.renderer.invalidate();
            self.wipe_status();
            return;
        }
        let page = self.layout().edit_h.max(2) as usize - 1;
        let max_scroll = self.preview.rows.len().saturating_sub(1);
        let mut sc = self.preview.scroll;
        match chord.as_str() {
            "Down" | "^N" | "j" => sc = sc.saturating_add(1),
            "Up" | "^P" | "k" => sc = sc.saturating_sub(1),
            "PgDn" | "^V" | "Space" | "F8" => sc = sc.saturating_add(page),
            "PgUp" | "^Y" | "Bsp" | "F7" => sc = sc.saturating_sub(page),
            "Home" | "M-\\" | "^Home" | "g" => sc = 0,
            "End" | "M-/" | "^End" | "G" => sc = max_scroll,
            _ => {}
        }
        self.preview.scroll = sc.min(max_scroll.max(0));
    }

    // ----- help -----

    fn enter_help(&mut self) {
        let width = self.edit_width().max(20);
        let raw = build_help_lines();
        let lines = wrap_plain_lines(&raw, width);
        self.mode = Mode::Help(HelpState { lines, top: 0, search: None, last_search: String::new() });
        self.wipe_status();
    }

    fn handle_help_key(&mut self, mut h: HelpState, ev: KeyEvent) {
        let chord = keys::chord_of(&ev).unwrap_or_default();
        let page = self.layout().edit_h.max(2) as usize;
        let max_top = h.lines.len().saturating_sub(1);
        if let Some(mut q) = h.search.take() {
            match chord.as_str() {
                "Enter" | "^M" => {
                    if !q.is_empty() {
                        h.last_search = q.clone();
                        match find_matching_line(&h.lines, h.top, true, &q) {
                            Some((idx, wrapped)) => {
                                h.top = idx.saturating_sub(1).min(max_top);
                                if wrapped { self.set_status("[ Search Wrapped ]"); } else { self.wipe_status(); }
                            }
                            None => {
                                self.set_status(format!("[ \"{}\" not found ]", q));
                            }
                        }
                    }
                    self.mode = Mode::Help(h);
                }
                "^C" | "Esc" | "^G" | "^X" => {
                    self.set_status("[ Cancelled ]");
                    self.mode = Mode::Help(h);
                }
                "Bsp" => {
                    q.pop();
                    h.search = Some(q);
                    self.mode = Mode::Help(h);
                }
                _ => {
                    if let KeyCode::Char(c) = ev.code {
                        if ev.modifiers.is_empty() || ev.modifiers == KeyModifiers::SHIFT {
                            q.push(c);
                        }
                    }
                    h.search = Some(q);
                    self.mode = Mode::Help(h);
                }
            }
            return;
        }
        let modern = self.keymap.is_modern();
        let closes = if modern {
            matches!(chord.as_str(), "^H" | "^Q" | "F2" | "Esc" | "^C" | "q" | "Q")
        } else {
            matches!(chord.as_str(), "^X" | "F2" | "q" | "Q" | "Esc" | "^C" | "^G" | "F1")
        };
        if closes {
            self.mode = Mode::Edit;
            self.wipe_status();
            return;
        }
        let search_key = if modern { "^F" } else { "^W" };
        if chord == search_key || chord == "F6" {
            h.search = Some(String::new());
            self.mode = Mode::Help(h);
            return;
        }
        let forward_key = if modern { "^G" } else { "M-W" };
        let backward_key = if modern { "^D" } else { "M-Q" };
        if chord == forward_key || chord == "M-F" || chord == backward_key || chord == "M-B" {
            let forward = chord == forward_key || chord == "M-F";
            if h.last_search.is_empty() {
                h.search = Some(String::new());
            } else {
                match find_matching_line(&h.lines, h.top, forward, &h.last_search) {
                    Some((idx, wrapped)) => {
                        h.top = idx.saturating_sub(1).min(max_top);
                        if wrapped { self.set_status("[ Search Wrapped ]"); } else { self.wipe_status(); }
                    }
                    None => self.set_status(format!("[ \"{}\" not found ]", h.last_search)),
                }
            }
            self.mode = Mode::Help(h);
            return;
        }
        match chord.as_str() {
            "Down" | "j" => h.top = (h.top + 1).min(max_top),
            "Up" | "k" => h.top = h.top.saturating_sub(1),
            "^N" if !modern => h.top = (h.top + 1).min(max_top),
            "^P" if !modern => h.top = h.top.saturating_sub(1),
            "PgDn" | "Space" | "F8" => h.top = (h.top + page).min(max_top),
            "^V" if !modern => h.top = (h.top + page).min(max_top),
            "PgUp" | "Bsp" | "F7" => h.top = h.top.saturating_sub(page),
            "^Y" if !modern => h.top = h.top.saturating_sub(page),
            "Home" | "M-\\" | "^Home" => h.top = 0,
            "End" | "M-/" | "^End" => h.top = h.lines.len().saturating_sub(self.layout().edit_h as usize),
            _ => {}
        }
        self.mode = Mode::Help(h);
    }

    // ----- browser -----

    fn open_browser_for_prompt(&mut self, prompt: Prompt) {
        let start_dir = if let Some(dir) = &self.settings.operatingdir {
            if !dir.is_empty() { PathBuf::from(dir) } else { std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")) }
        } else if !prompt.input.trim().is_empty() {
            let p = PathBuf::from(prompt.input.trim());
            let abs = absolute_path(&p);
            if abs.is_dir() {
                abs
            } else {
                abs.parent().map(|x| x.to_path_buf()).unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
            }
        } else {
            std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
        };
        let mut state = BrowserState {
            path: start_dir,
            entries: Vec::new(),
            selected: 0,
            col_offset: 0,
            return_prompt: prompt,
            dir_input: None,
            pending_search: None,
        };
        self.refresh_browser(&mut state);
        self.wipe_status();
        self.mode = Mode::Browser(state);
    }

    fn refresh_browser(&mut self, b: &mut BrowserState) {
        b.entries.clear();
        b.entries.push(BrowserEntry { name: "..".into(), is_dir: true, is_parent: true, size: 0 });
        let mut dirs = Vec::new();
        let mut files = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&b.path) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                let meta = e.metadata().ok();
                let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
                let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                if is_dir {
                    dirs.push(BrowserEntry { name, is_dir: true, is_parent: false, size });
                } else {
                    files.push(BrowserEntry { name, is_dir: false, is_parent: false, size });
                }
            }
        }
        dirs.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.name.cmp(&b.name)));
        files.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.name.cmp(&b.name)));
        b.entries.extend(dirs);
        b.entries.extend(files);
        if b.selected >= b.entries.len() { b.selected = b.entries.len().saturating_sub(1); }
        b.col_offset = 0;
    }

    fn handle_browser_key(&mut self, mut b: BrowserState, ev: KeyEvent) {
        // Interactive browser search (^W forward, ^Q backward).
        if let Some((mut q, forward, regex, cs)) = b.pending_search.take() {
            let chord = keys::chord_of(&ev).unwrap_or_default();
            match chord.as_str() {
                "Enter" | "^M" => {
                    if !q.is_empty() {
                        match find_matching_entry(&b.entries, b.selected, forward, &q) {
                            Some(i) => { b.selected = i; self.wipe_status(); }
                            None => self.set_status(format!("[ \"{}\" not found ]", q)),
                        }
                    }
                    self.mode = Mode::Browser(b);
                    return;
                }
                "^C" | "Esc" => {
                    self.set_status("[ Cancelled ]");
                    self.mode = Mode::Browser(b);
                    return;
                }
                "Bsp" => { q.pop(); b.pending_search = Some((q, forward, regex, cs)); self.mode = Mode::Browser(b); return; }
                _ => {
                    if let KeyCode::Char(c) = ev.code {
                        if ev.modifiers.is_empty() || ev.modifiers == KeyModifiers::SHIFT {
                            q.push(c);
                        }
                    }
                    b.pending_search = Some((q, forward, regex, cs));
                    self.mode = Mode::Browser(b);
                    return;
                }
            }
        }
        // "Go To Dir" mini prompt inside the browser.
        if let Some(mut di) = b.dir_input.take() {
            let chord = keys::chord_of(&ev).unwrap_or_default();
            match chord.as_str() {
                "^C" | "Esc" | "^G" | "^X" => {
                    if chord != "^G" {
                        self.set_status("[ Cancelled ]");
                    }
                    self.mode = Mode::Browser(b);
                    return;
                }
                "Enter" | "^M" => {
                    let raw = di.input.trim().to_string();
                    let raw = if let Some(rest) = raw.strip_prefix('~') {
                        format!("{}{}", std::env::var("HOME").unwrap_or_default(), rest)
                    } else { raw };
                    let target = if raw.is_empty() { b.path.clone() } else { PathBuf::from(&raw) };
                    let target = if target.is_absolute() { target } else { b.path.join(target) };
                    if target.is_dir() {
                        b.path = std::fs::canonicalize(&target).unwrap_or(target);
                        b.selected = 0;
                        self.refresh_browser(&mut b);
                    } else {
                        self.set_error(format!("Not a directory: {}", raw));
                    }
                    self.mode = Mode::Browser(b);
                    return;
                }
                "Left" => { if di.cursor > 0 { di.cursor -= 1; } }
                "Right" => { let n = char_len(&di.input); if di.cursor < n { di.cursor += 1; } }
                "Home" => di.cursor = 0,
                "End" => di.cursor = char_len(&di.input),
                "Bsp" => { if di.cursor > 0 { let s = byte_index(&di.input, di.cursor - 1); let e = byte_index(&di.input, di.cursor); di.input.replace_range(s..e, ""); di.cursor -= 1; } }
                "Del" => { let n = char_len(&di.input); if di.cursor < n { let s = byte_index(&di.input, di.cursor); let e = byte_index(&di.input, di.cursor + 1); di.input.replace_range(s..e, ""); } }
                "Tab" => {
                    let mut p = Prompt::new(PromptKind::ReadFile { new_buffer: false, noconvert: false }, di.input.clone(), String::new());
                    p.cursor = di.cursor;
                    self.complete_prompt_filename(&mut p);
                    di.input = p.input;
                    di.cursor = p.cursor;
                }
                _ => {
                    if let KeyCode::Char(c) = ev.code {
                        if ev.modifiers.is_empty() || ev.modifiers == KeyModifiers::SHIFT {
                            let at = byte_index(&di.input, di.cursor);
                            di.input.insert(at, c);
                            di.cursor += 1;
                        }
                    }
                }
            }
            b.dir_input = Some(di);
            self.mode = Mode::Browser(b);
            return;
        }
        let chord = keys::chord_of(&ev).unwrap_or_default();
        let modern = self.keymap.is_modern();
        let rows = self.layout().edit_h.max(1) as usize;
        if modern {
            if matches!(chord.as_str(), "^T" | "^C" | "F2" | "Esc" | "^Q" | "^H") {
                self.mode = Mode::Prompt(b.return_prompt);
                return;
            }
            if chord == "F1" {
                self.mode = Mode::Prompt(b.return_prompt);
                self.enter_help();
                return;
            }
        } else if matches!(chord.as_str(), "^T" | "^C" | "F2" | "Esc" | "^X") {
            self.mode = Mode::Prompt(b.return_prompt);
            return;
        } else if chord == "^G" || chord == "F1" {
            self.mode = Mode::Prompt(b.return_prompt);
            self.enter_help();
            return;
        }
        match chord.as_str() {
            "Enter" | "^M" => {
                if let Some(e) = b.entries.get(b.selected).cloned() {
                    if e.is_dir {
                        if e.name == ".." {
                            if let Some(parent) = b.path.parent() {
                                b.path = parent.to_path_buf();
                            }
                        } else {
                            b.path = b.path.join(&e.name);
                        }
                        b.selected = 0;
                        self.refresh_browser(&mut b);
                        self.mode = Mode::Browser(b);
                    } else {
                        let chosen = b.path.join(&e.name);
                        let mut prompt = b.return_prompt;
                        prompt.input = chosen.to_string_lossy().to_string();
                        prompt.cursor = char_len(&prompt.input);
                        self.mode = Mode::Edit;
                        self.submit_prompt(prompt);
                    }
                } else {
                    self.mode = Mode::Browser(b);
                }
                return;
            }
            "Down" => {
                let (ncols, _) = browser_grid(&b.entries, self.edit_cols(&self.layout()).max(1));
                let n = b.entries.len();
                if n > 0 {
                    let col = b.selected % ncols;
                    let next = b.selected.saturating_add(ncols);
                    if next < n { b.selected = next; } else if col < ncols && (b.selected / ncols + 1) * ncols + col < n { b.selected = next.min(n - 1); }
                }
            }
            "^N" if !modern => {
                let (ncols, _) = browser_grid(&b.entries, self.edit_cols(&self.layout()).max(1));
                let n = b.entries.len();
                if n > 0 {
                    let col = b.selected % ncols;
                    let next = b.selected.saturating_add(ncols);
                    if next < n { b.selected = next; } else if col < ncols && (b.selected / ncols + 1) * ncols + col < n { b.selected = next.min(n - 1); }
                }
            }
            "Up" => {
                let (ncols, _) = browser_grid(&b.entries, self.edit_cols(&self.layout()).max(1));
                b.selected = b.selected.saturating_sub(ncols);
            }
            "^P" if !modern => {
                let (ncols, _) = browser_grid(&b.entries, self.edit_cols(&self.layout()).max(1));
                b.selected = b.selected.saturating_sub(ncols);
            }
            "Right" => {
                let n = b.entries.len();
                if b.selected + 1 < n { b.selected += 1; }
            }
            "Left" => {
                b.selected = b.selected.saturating_sub(1);
            }
            "PgDn" | "F8" => {
                let (ncols, _) = browser_grid(&b.entries, self.edit_cols(&self.layout()).max(1));
                let rows = self.layout().edit_h.max(1) as usize;
                let n = b.entries.len();
                b.selected = (b.selected + ncols * rows).min(n.saturating_sub(1));
            }
            "^V" if !modern => {
                let (ncols, _) = browser_grid(&b.entries, self.edit_cols(&self.layout()).max(1));
                let rows = self.layout().edit_h.max(1) as usize;
                let n = b.entries.len();
                b.selected = (b.selected + ncols * rows).min(n.saturating_sub(1));
            }
            "PgUp" | "F7" | "Bsp" => {
                let (ncols, _) = browser_grid(&b.entries, self.edit_cols(&self.layout()).max(1));
                let rows = self.layout().edit_h.max(1) as usize;
                b.selected = b.selected.saturating_sub(ncols * rows);
            }
            "^Y" if !modern => {
                let (ncols, _) = browser_grid(&b.entries, self.edit_cols(&self.layout()).max(1));
                let rows = self.layout().edit_h.max(1) as usize;
                b.selected = b.selected.saturating_sub(ncols * rows);
            }
            "Home" | "M-\\" | "^Home" => b.selected = 0,
            "End" | "M-/" | "^End" => b.selected = b.entries.len().saturating_sub(1),
            "/" | "^_" | "M-G" => {
                b.dir_input = Some(BrowserDirInput { input: String::new(), cursor: 0 });
            }
            "^L" | "^R" => {
                self.refresh_browser(&mut b);
            }
            "^F" | "^W" | "F6" => {
                if chord == "^W" && modern { self.mode = Mode::Browser(b); return; }
                b.pending_search = Some((String::new(), true, false, false));
                self.mode = Mode::Browser(b);
                return;
            }
            "^B" | "^Q" => {
                if chord == "^Q" && modern { self.mode = Mode::Browser(b); return; }
                b.pending_search = Some((String::new(), false, false, false));
                self.mode = Mode::Browser(b);
                return;
            }
            "^D" | "^G" | "M-W" | "M-Q" | "M-F" | "M-B" => {
                let forward = chord == "M-W" || chord == "M-F" || chord == "^G";
                b.pending_search = Some((String::new(), forward, false, false));
                self.mode = Mode::Browser(b);
                return;
            }
            _ => {
                if let KeyCode::Char(c) = ev.code {
                    let lower = c.to_lowercase().to_string();
                    // Type-ahead: jump to an entry starting with this letter.
                    let start = b.selected + 1;
                    let n = b.entries.len();
                    for k in 0..n {
                        let i = (start + k) % n;
                        if b.entries[i].name.to_lowercase().starts_with(&lower) {
                            b.selected = i;
                            break;
                        }
                    }
                }
            }
        }
        // Scroll the grid so the selected row is visible.
        let (ncols, _) = browser_grid(&b.entries, self.edit_cols(&self.layout()).max(1));
        let sel_row = b.selected / ncols.max(1);
        let visible_rows = rows;
        if sel_row < b.col_offset {
            b.col_offset = sel_row;
        } else if sel_row >= b.col_offset + visible_rows {
            b.col_offset = sel_row + 1 - visible_rows;
        }
        self.mode = Mode::Browser(b);
    }

    // ----- verbatim input -----

    fn handle_verbatim_key(&mut self, ev: KeyEvent) {
        let mut st = self.verbatim.take().unwrap_or(VerbatimState { digits: String::new() });
        let finish = |app: &mut App, code: Option<char>, status: Option<String>| {
            if let Some(ch) = code {
                if app.editable() {
                    let opts = app.edit_opts();
                    app.doc_mut().insert_text(&ch.to_string(), &opts);
                    app.after_edit();
                }
            }
            app.verbatim = None;
            if let Some(s) = status { app.set_status(s); } else { app.wipe_status(); }
        };
        if let KeyCode::Char(c) = ev.code {
            if ev.modifiers.contains(KeyModifiers::CONTROL) && st.digits.is_empty() {
                // Insert a literal control code.
                let up = c.to_ascii_uppercase() as u32;
                let code = if up >= 64 && up <= 95 { Some(((up - 64) as u8) as char) } else { None };
                if let Some(ch) = code {
                    finish(self, Some(ch), None);
                } else {
                    finish(self, None, Some("Invalid control code".into()));
                }
                return;
            }
            if !ev.modifiers.contains(KeyModifiers::CONTROL) && !ev.modifiers.contains(KeyModifiers::ALT) {
                if c.is_ascii_hexdigit() && st.digits.len() < 6 {
                    st.digits.push(c);
                    self.verbatim = Some(st);
                    return;
                }
                if st.digits.is_empty() {
                    finish(self, Some(c), None);
                    return;
                }
                let code = u32::from_str_radix(&st.digits, 16).ok().and_then(char::from_u32);
                match code {
                    Some(ch) => { finish(self, Some(ch), None); }
                    None => { finish(self, None, Some("Invalid Unicode code point".into())); }
                }
                return;
            }
        }
        match ev.code {
            KeyCode::Enter | KeyCode::Char(' ') | KeyCode::Tab => {
                if st.digits.is_empty() {
                    finish(self, if matches!(ev.code, KeyCode::Enter | KeyCode::Tab) { None } else { Some(' ') }, None);
                } else {
                    let code = u32::from_str_radix(&st.digits, 16).ok().and_then(char::from_u32);
                    match code {
                        Some(ch) => finish(self, Some(ch), None),
                        None => finish(self, None, Some("Invalid Unicode code point".into())),
                    }
                }
            }
            KeyCode::Esc => { self.verbatim = None; self.wipe_status(); }
            _ => {
                if st.digits.is_empty() {
                    self.verbatim = None;
                    self.wipe_status();
                } else {
                    let code = u32::from_str_radix(&st.digits, 16).ok().and_then(char::from_u32);
                    match code {
                        Some(ch) => finish(self, Some(ch), None),
                        None => finish(self, None, Some("Invalid Unicode code point".into())),
                    }
                }
            }
        }
    }

    // ----- paste, mouse, suspend, persistence -----

    fn handle_paste(&mut self, text: &str) {
        match &mut self.mode {
            Mode::Edit => {
                if self.editable() {
                    let opts = self.edit_opts();
                    self.doc_mut().insert_text(text, &opts);
                    self.after_edit();
                    self.wipe_status();
                }
            }
            Mode::Prompt(p) => {
                let at = byte_index(&p.input, p.cursor);
                p.input.insert_str(at, text);
                p.cursor += text.chars().count();
                p.hist_index = None;
            }
            Mode::Browser(b) => {
                if let Some(di) = &mut b.dir_input {
                    let at = byte_index(&di.input, di.cursor);
                    di.input.insert_str(at, text);
                    di.cursor += text.chars().count();
                }
            }
            _ => {}
        }
    }

    fn try_footer_click(&mut self, col: u16, row: u16) -> bool {
        let l = self.layout();
        let Some(hy) = l.help_y else { return false };
        if l.help_h == 0 || self.settings.nohelp || row < hy || row >= hy + l.help_h {
            return false;
        }
        let cols = l.width as usize;
        let row_idx = (row - hy) as usize;
        let mode = self.mode.clone();
        if let Mode::ConfirmReplace(_) = mode {
            let ev = match (row_idx, col) {
                (0, c) if c < 17 => shortcut_event("Y"),
                (0, _) => shortcut_event("A"),
                (1, c) if c < 16 => shortcut_event("N"),
                (1, _) => shortcut_event("^C"),
                _ => None,
            };
            if let Some(ev) = ev {
                self.handle_key(ev, false);
                return true;
            }
            return false;
        }
        if let Mode::Prompt(p) = &mode {
            if matches!(p.kind, PromptKind::SaveConfirm { .. } | PromptKind::SaveAsConfirm { .. }) {
                let ev = match (row_idx, col) {
                    (0, _) => shortcut_event("Y"),
                    (1, c) if c < 16 => shortcut_event("N"),
                    (1, _) => shortcut_event("^C"),
                    _ => None,
                };
                if let Some(ev) = ev {
                    self.handle_key(ev, false);
                    return true;
                }
                return false;
            }
        }
        let Some((row1, row2, per_row_orig, main_style)) = self.help_spec(&mode) else { return false };
        let (per_row, step) = self::render::help_grid(cols, per_row_orig, main_style);
        if step == 0 { return false; }
        let mut cell = col as usize / step;
        if cell == per_row && (col as usize) % step < cols % step {
            cell = per_row - 1;
        }
        if cell >= per_row { return false; }
        let entries = if row_idx == 0 { row1 } else { row2 };
        let Some((key, _)) = entries.get(cell) else { return false };
        let Some(ev) = shortcut_event(key) else { return false };
        self.handle_key(ev, false);
        true
    }

    fn handle_mouse(&mut self, me: event::MouseEvent) {
        use event::MouseEventKind::*;
        if matches!(me.kind, Down(event::MouseButton::Left)) && self.try_footer_click(me.column, me.row) {
            return;
        }
        match me.kind {
            ScrollDown => {
                if matches!(self.mode, Mode::Preview) { self.preview.scroll = self.preview.scroll.saturating_add(3); }
                else if matches!(self.mode, Mode::Edit) { let last = self.doc().lines.len().saturating_sub(1); let v = &mut self.views[self.current]; v.top_line = (v.top_line + 3).min(last); }
            }
            ScrollUp => {
                if matches!(self.mode, Mode::Preview) { self.preview.scroll = self.preview.scroll.saturating_sub(3); }
                else if matches!(self.mode, Mode::Edit) { let v = &mut self.views[self.current]; v.top_line = v.top_line.saturating_sub(3); }
            }
            Down(event::MouseButton::Left) if matches!(self.mode, Mode::Edit) => {
                let l = self.layout();
                if self.settings.indicator && l.edit_h > 1 && me.column == self.screen_w.saturating_sub(1)
                    && me.row >= l.edit_top && me.row < l.edit_top + l.edit_h {
                    let midrow = (me.row - l.edit_top) as usize;
                    let mouse_y = if midrow > 0 { midrow + 1 } else { 0 };
                    let total = self.doc().lines.len();
                    let target = (total * mouse_y / l.edit_h as usize + 1).clamp(1, total.max(1));
                    let opts = self.edit_opts();
                    let col = self.doc().cursor_display_col(&opts);
                    let bcol = self.doc().col_for_display(target - 1, col, &opts);
                    self.doc_mut().set_cursor(Pos { line: target - 1, col: bcol });
                    return;
                }
                if me.row >= l.edit_top && me.row < l.edit_top + l.edit_h {
                    let margin = if self.settings.linenumbers { self.margin_width() } else { 0 } as u16;
                    if me.column >= margin {
                        let now = Instant::now();
                        let dbl = matches!(self.last_click, Some((cx, cy, t)) if cx == me.column && cy == me.row && now.duration_since(t).as_millis() < 450);
                        self.last_click = Some((me.column, me.row, now));
                        self.mouse_place_cursor(me.column, me.row);
                        if dbl {
                            let c = self.doc().cursor;
                            self.doc_mut().mark = Some(c);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn mouse_place_cursor(&mut self, col: u16, row: u16) {
        let l = self.layout();
        let margin = if self.settings.linenumbers { self.margin_width() } else { 0 } as u16;
        let text_x = margin;
        let screen_row = row.saturating_sub(l.edit_top) as usize;
        let opts = self.edit_opts();
        let edit_cols = self.edit_cols(&l);
        let vis = self.visual_rows_for(edit_cols);
        let top = self.views[self.current].top_line.min(self.doc().lines.len().saturating_sub(1));
        let start_idx = vis.iter().position(|r| r.line >= top).unwrap_or(0);
        let Some(vr) = vis.get(start_idx + screen_row) else { return };
        let line = self.doc().lines[vr.line].clone();
        let left_col = if self.settings.softwrap { 0 } else { self.views[self.current].left_col };
        let target_disp = (col.saturating_sub(text_x) as usize) + left_col;
        let base_disp = self.display_col_up_to(&line, vr.start, &opts);
        let mut best_byte = vr.start;
        let mut disp = base_disp;
        for (rel, ch) in line[vr.start..vr.end].char_indices() {
            let w = char_display_width(ch, disp, &opts);
            if disp + w / 2 > target_disp {
                break;
            }
            best_byte = vr.start + rel + ch.len_utf8();
            disp += w;
        }
        let c = Pos { line: vr.line, col: best_byte.min(line.len()) };
        self.doc_mut().set_cursor(c);
        self.doc_mut().clear_mark();
        self.mark_from_shift = false;
        self.wipe_status();
    }

    fn suspend(&mut self) {
        let mut out = io::stdout();
        let _ = disable_raw_mode();
        let _ = execute!(out, DisableMouseCapture, LeaveAlternateScreen, DisableBracketedPaste, Show);
        unsafe {
            libc::raise(libc::SIGTSTP);
        }
        // Resumed.
        let _ = enable_raw_mode();
        let _ = execute!(out, EnterAlternateScreen, EnableBracketedPaste);
        if self.settings.mouse {
            let _ = execute!(out, EnableMouseCapture);
        }
        self.renderer.invalidate();
    }

    pub fn on_exit(&mut self) {
        // Save search histories.
        if self.settings.historylog {
            save_history_file("search_history", &self.search_history);
            save_history_file("replace_history", &self.replace_history);
            save_history_file("execute_history", &self.execute_history);
        }
        if self.settings.positionlog {
            for i in 0..self.buffers.len() {
                self.record_position(i);
            }
            save_positions(&self.positions);
        }
        // Remove lock files owned by this session.
        for i in 0..self.locks.len() {
            self.remove_lock(i);
        }
    }

    // ----- terminal loop -----

    pub fn run_tui(&mut self) -> io::Result<()> {
        let mut stdout = io::stdout();
        unsafe {
            let mut term = std::mem::zeroed::<libc::termios>();
            if libc::tcgetattr(libc::STDIN_FILENO, &mut term) == 0 {
                let old = ORIG_TERMIOS_PTR.swap(Box::into_raw(Box::new(term)), Ordering::SeqCst);
                if !old.is_null() {
                    drop(Box::from_raw(old));
                }
            }
        }
        EMERGENCY_APP.store(self as *mut App, Ordering::SeqCst);
        install_emergency_signals();
        enable_raw_mode()?;
        execute!(stdout, EnterAlternateScreen, EnableBracketedPaste, Hide)?;
        if self.settings.mouse {
            let _ = execute!(stdout, EnableMouseCapture);
        }
        if let Ok((w, h)) = crossterm::terminal::size() {
            self.screen_w = w.max(1);
            self.screen_h = h.max(1);
        }
        let result = self.event_loop(&mut stdout);
        let _ = execute!(stdout, DisableMouseCapture, DisableBracketedPaste, LeaveAlternateScreen, Show, crossterm::style::ResetColor);
        let _ = disable_raw_mode();
        clear_emergency_signals();
        self.on_exit();
        result
    }

    fn event_loop<W: Write>(&mut self, out: &mut W) -> io::Result<()> {
        loop {
            if !self.running {
                break;
            }
            self.render(out)?;
            let ev = event::read()?;
            match ev {
                Event::Key(key) => self.handle_key(key, false),
                Event::Paste(text) => self.handle_paste(&text),
                Event::Resize(w, h) => {
                    self.screen_w = w.max(1);
                    self.screen_h = h.max(1);
                    self.renderer.invalidate();
                }
                Event::Mouse(me) => {
                    if self.settings.mouse {
                        self.handle_mouse(me);
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

fn split_colon_filename(path: &str) -> Option<(String, isize, Option<isize>)> {
    if !path.contains(':') || Path::new(path).exists() {
        return None;
    }
    let try_strip = |colon: usize| -> Option<(String, isize, Option<isize>)> {
        let name = &path[..colon];
        let spec = &path[colon + 1..];
        if name.is_empty() || spec.is_empty() || !Path::new(name).exists() {
            return None;
        }
        let first = spec.bytes().next()?;
        if !(first.is_ascii_digit() || first == b'-') {
            return None;
        }
        let split_at = spec.find([',', '.', ':']);
        let (ls, cs) = match split_at {
            Some(i) => (&spec[..i], Some(&spec[i + 1..])),
            None => (spec, None),
        };
        let line = ls.parse::<isize>().ok()?;
        let col = match cs {
            Some(c) => Some(c.parse::<isize>().ok()?),
            None => None,
        };
        Some((name.to_string(), line, col))
    };
    let mut colons: Vec<usize> = path.match_indices(':').map(|(i, _)| i).collect();
    while let Some(colon) = colons.pop() {
        if let Some(found) = try_strip(colon) {
            return Some(found);
        }
        if colons.is_empty() {
            break;
        }
    }
    None
}

pub(crate) fn united_page_start(column: usize, brink: usize, w: usize, jumpy: bool) -> usize {
    const CUSHION: usize = 3;
    if column < CUSHION {
        0
    } else if column < brink + CUSHION {
        if jumpy {
            if column > w / 2 { column - w / 2 } else { 0 }
        } else {
            column - CUSHION
        }
    } else if column > brink + w.saturating_sub(CUSHION + 1) {
        column + (if jumpy { w / 2 } else { CUSHION }) + 1 - w
    } else {
        brink
    }
}

pub(crate) fn solo_page_start(column: usize, w: usize, softwrap: bool) -> usize {
    if column == 0 || column + 2 < w || softwrap {
        0
    } else if w > 8 {
        column - 6 - (column - 6) % (w - 8)
    } else {
        column.saturating_sub(w - 2)
    }
}

fn shortcut_event(key: &str) -> Option<KeyEvent> {
    let key = key.trim();
    if let Some(rest) = key.strip_prefix('^') {
        let ch = rest.chars().next()?;
        let c = match ch {
            '/' | '_' => '/',
            '\\' => '\\',
            _ => ch.to_ascii_lowercase(),
        };
        return Some(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL));
    }
    if let Some(rest) = key.strip_prefix("M-") {
        if rest.eq_ignore_ascii_case("Space") {
            return Some(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::ALT));
        }
        let named = match rest {
            "Left" => Some(KeyCode::Left),
            "Right" => Some(KeyCode::Right),
            "Up" => Some(KeyCode::Up),
            "Down" => Some(KeyCode::Down),
            "Home" => Some(KeyCode::Home),
            "End" => Some(KeyCode::End),
            "PgUp" => Some(KeyCode::PageUp),
            "PgDn" => Some(KeyCode::PageDown),
            "Ins" => Some(KeyCode::Insert),
            "Del" => Some(KeyCode::Delete),
            "Bsp" => Some(KeyCode::Backspace),
            "Tab" => Some(KeyCode::Tab),
            "Enter" => Some(KeyCode::Enter),
            _ => None,
        };
        if let Some(code) = named {
            return Some(KeyEvent::new(code, KeyModifiers::ALT));
        }
        let ch = rest.chars().next()?;
        return Some(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::ALT));
    }
    let code = match key {
        "◂" | "Left" => Some(KeyCode::Left),
        "▸" | "Right" => Some(KeyCode::Right),
        "▴" | "Up" => Some(KeyCode::Up),
        "▾" | "Down" => Some(KeyCode::Down),
        "Home" => Some(KeyCode::Home),
        "End" => Some(KeyCode::End),
        "PgUp" => Some(KeyCode::PageUp),
        "PgDn" => Some(KeyCode::PageDown),
        "Ins" => Some(KeyCode::Insert),
        "Del" => Some(KeyCode::Delete),
        "Bsp" => Some(KeyCode::Backspace),
        "Tab" => Some(KeyCode::Tab),
        "Sh-Tab" => Some(KeyCode::BackTab),
        "Enter" => Some(KeyCode::Enter),
        "Esc" => Some(KeyCode::Esc),
        _ => {
            if let Some(num) = key.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()) {
                Some(KeyCode::F(num))
            } else if key.chars().count() == 1 {
                Some(KeyCode::Char(key.chars().next().unwrap()))
            } else {
                None
            }
        }
    }?;
    let mods = if matches!(key, "Sh-Tab") { KeyModifiers::SHIFT } else { KeyModifiers::NONE };
    Some(KeyEvent::new(code, mods))
}

fn char_display_width(ch: char, current_col: usize, opts: &EditOpts) -> usize {
    if ch == '\t' {
        let ts = opts.tabsize.max(1);
        ts - (current_col % ts)
    } else if ch.is_control() {
        2
    } else {
        unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0).max(1)
    }
}

fn preserve_timestamps(src: &Path, dst: &Path) {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::MetadataExt;
    if let Ok(meta) = std::fs::metadata(src) {
        if let Ok(cpath) = std::ffi::CString::new(dst.as_os_str().as_bytes()) {
            let times = [
                libc::timespec { tv_sec: meta.atime() as libc::time_t, tv_nsec: meta.atime_nsec() as libc::c_long },
                libc::timespec { tv_sec: meta.mtime() as libc::time_t, tv_nsec: meta.mtime_nsec() as libc::c_long },
            ];
            unsafe {
                libc::utimensat(libc::AT_FDCWD, cpath.as_ptr(), times.as_ptr(), 0);
            }
        }
    }
}

fn make_simple_backup(path: &Path) -> io::Result<()> {
    if !path.exists() {
        return Ok(());
    }
    let mut name = path.as_os_str().to_os_string();
    name.push("~");
    let backup = PathBuf::from(name);
    std::fs::copy(path, &backup)?;
    if let Ok(meta) = std::fs::metadata(path) {
        let _ = std::fs::set_permissions(&backup, meta.permissions());
    }
    preserve_timestamps(path, &backup);
    Ok(())
}

fn make_numbered_backup(path: &Path, dir: &Path) -> io::Result<()> {
    if !path.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    let base = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "file".into());
    for n in 1..100000u32 {
        let candidate = dir.join(format!("{}.~{}~", base, n));
        if !candidate.exists() {
            std::fs::copy(path, &candidate)?;
            if let Ok(meta) = std::fs::metadata(path) {
                let _ = std::fs::set_permissions(&candidate, meta.permissions());
            }
            preserve_timestamps(path, &candidate);
            return Ok(());
        }
    }
    Ok(())
}

/// Find a help line containing `query` (case-insensitively).
/// Starting at `top`, forward search begins below the current line and wraps;
/// backward search begins above it and wraps. Returns (line index, wrapped).
fn find_matching_line(lines: &[String], top: usize, forward: bool, query: &str) -> Option<(usize, bool)> {
    if lines.is_empty() {
        return None;
    }
    let q = query.to_lowercase();
    let n = lines.len();
    if forward {
        for k in 1..=n {
            let i = (top + k) % n;
            if lines[i].to_lowercase().contains(&q) {
                return Some((i, top + k >= n));
            }
        }
    } else {
        for k in 1..=n {
            let i = (top + n * 2 - k) % n;
            if lines[i].to_lowercase().contains(&q) {
                return Some((i, k > top + 1));
            }
        }
    }
    None
}

fn find_matching_entry(entries: &[BrowserEntry], selected: usize, forward: bool, query: &str) -> Option<usize> {
    if entries.is_empty() {
        return None;
    }
    let q = query.to_lowercase();
    let n = entries.len();
    if forward {
        for k in 1..=n {
            let i = (selected + k) % n;
            if entries[i].name.to_lowercase().contains(&q) {
                return Some(i);
            }
        }
    } else {
        for k in 1..=n {
            let i = (selected + n * 2 - k) % n;
            if entries[i].name.to_lowercase().contains(&q) {
                return Some(i);
            }
        }
    }
    None
}

fn browser_meta(e: &BrowserEntry) -> String {
    if e.is_parent {
        "(parent dir)".to_string()
    } else if e.is_dir {
        "(dir)".to_string()
    } else {
        format!("{}  B", e.size)
    }
}

/// Compute the browser grid: (number of columns, cell width in cells).
fn browser_grid(entries: &[BrowserEntry], cols: usize) -> (usize, usize) {
    if entries.is_empty() {
        return (1, 4);
    }
    let max_content = entries
        .iter()
        .map(|e| display_width(&e.name) + 1 + display_width(&browser_meta(e)))
        .max()
        .unwrap_or(1);
    let cell_w = max_content + 2;
    let ncols = (cols / cell_w.max(1)).max(1).min(entries.len());
    (ncols, cell_w)
}

fn wrap_plain_lines(lines: &[String], width: usize) -> Vec<String> {
    let width = width.max(10);
    let mut out = Vec::new();
    for line in lines {
        if display_width(line) <= width {
            out.push(line.clone());
            continue;
        }
        let indent: String = line.chars().take_while(|c| *c == ' ').take(8).collect();
        let mut cur = String::new();
        for word in line.split_whitespace() {
            let cand_w = display_width(&cur) + if cur.is_empty() || cur == indent { 0 } else { 1 } + display_width(word);
            if !cur.is_empty() && cur != indent && cand_w > width {
                out.push(std::mem::take(&mut cur));
            }
            if cur.is_empty() {
                cur.push_str(&indent);
            } else if cur != indent {
                cur.push(' ');
            }
            cur.push_str(word);
        }
        if !cur.is_empty() {
            out.push(cur);
        }
    }
    out
}

// ----- help text -----

pub fn build_help_lines() -> Vec<String> {
    let text = r#"Main nano help text

 The nanomd editor is designed to emulate the functionality and ease-of-use of GNU nano 9.4.
 The top line shows the program version, the current filename, and whether the file is modified.
 The editor window shows the file being edited. The status line shows messages and prompts.
 The bottom two lines show the most commonly used shortcuts.

 Shortcuts are written as follows: Control-key sequences are notated with a '^' and can be
 entered by using the Ctrl key or pressing Esc twice. Meta-key sequences are notated with
 an 'M-' and can be entered using Alt, Cmd or Esc. M-V starts verbatim Unicode/control input.

Main editor shortcuts (classic bindings):
  ^G (F1)   Display this help text                 ^X (F2)   Close the current buffer / exit
  ^O (F3)   Write the current buffer to disk       ^R (Ins)  Insert another file
  ^F / ^W   Search forward                        ^B / ^Q   Search backward
  ^\ (M-R)  Replace                               ^K (F9)   Cut line / marked region
  ^U (F10)  Paste the cutbuffer                    ^T        Execute a command
  ^J (F4)   Justify the current paragraph          ^C (F11)  Report cursor location
  ^/ (M-G)  Go to line and column                  ^S        Save file without prompting
  M-F / M-W Next search match                     M-B / M-Q Previous search match
  M-< / M-> Scroll viewport left/right             M-%       Cycle center/top/bottom
  M-Home    First row of viewport                  M-End     Last row of viewport
  M-" / M-Ins Place/remove anchor                  M-'       Jump to next anchor
  M-PgUp / M-PgDn Jump to previous / next anchor

Cursor movement:
  Left / Right     Back / forward one character    Home / End      Beginning / end of line
  ^A / ^E          Beginning / end of line         Up / ^P         Previous line
  Down / ^N        Next line                       ^Left / M-Space Previous word
  ^Right / ^Space  Next word                       ^Up / M-7       Previous block
  ^Down / M-8      Next block                       M-9 / M-(       Beginning of paragraph
  M-0 / M-)        End of paragraph                 PgUp / ^Y (F7)  Previous page
  PgDn / ^V (F8)   Next page                       M-\ / ^Home     First line
  M-/ / ^End       Last line                       M-]             Go to matching bracket
  M-Up / M-- / M-_ Scroll view up                  M-Down / M-+ / M-= Scroll view down

Marking, cutting and copying:
  ^6 / M-A / ^^    Set or unset the mark           M-6 / M-^       Copy line / marked region
  ^K (F9)          Cut line / marked region        M-T             Cut from cursor to EOF
  M-Del            Zap line / region (no cutbuffer) M-Bsp          Chop word to the left
  ^Del             Chop word to the right          ^U (F10)        Paste cutbuffer
  ^]               Complete the current word       M-3             Comment / uncomment lines
  M-} / Tab        Indent line / marked lines      M-{ / Sh-Tab    Unindent

Undo, macros, anchors and insertion:
  M-U              Undo the last operation         M-E             Redo
  M-:              Start / stop recording a macro  M-;             Run the last macro
  M-V              Insert the next keystroke verbatim (hex code point)
  ^T               Execute a command; ^T^Z suspends, ^T^Y lints, ^T^O formats

Files and buffers:
  M-,              Switch to previous buffer       M-.             Switch to next buffer
  M-Left / M-Right Switch to previous/next buffer
  ^O (F3)          Write Out (M-D DOS, M-A append, M-P prepend, M-B backup, ^Q discard, ^T browse)
  ^R (Ins, F5)     Read File (M-F new buffer, M-N no conversion, ^X execute command, ^T browse)
  ^X (F2)          Close current buffer; exits when the last buffer is closed
  M-D              Count lines, words and characters

Searching and replacing:
  ^F / ^W (F6)     Search forward                   ^B / ^Q         Search backward
  M-F / M-W        Next occurrence                  M-B / M-Q       Previous occurrence
  ^\ / M-R        Replace
  In search prompts: M-C case sensitivity, M-R regular expressions, M-B backwards,
  ^R toggles replace, ^T switches between Search and Go To Line, ^P/^N recall history.
  Go To Line accepts ++N/--N (relative) and ^W/^O paragraph jumps; ^Y/^V first/last line.

Modern bindings (-/ or set modernbindings):
  ^H help, ^Q exit, ^X cut, ^C copy, ^V paste, ^Z undo, ^Y redo, ^O open, ^W write,
  ^R replace, ^G find next, ^D find previous, ^A mark, ^T go to line, ^P location, ^E execute,
  ^F search forward, ^B search backward, ^S save.

Runtime toggles:
  M-C constant cursor position   M-S / M-$ soft wrapping       M-N / M-# line numbers
  M-P whitespace display         M-Y syntax highlighting       M-H smart home key
  M-I auto indent                M-K cut to end                M-L hard wrapping
  M-O tabs to spaces             M-M mouse support             M-X help lines
  M-Z hidden interface (zero)    F12 spell check
  Linter: ^T then ^Y (PgUp/PgDn cycle messages); Formatter: ^T then ^O

nanomd extras (not in GNU nano):
  M-1              Toggle rendered GitHub Markdown preview (Mermaid, KaTeX, images)
  M-2              Cycle image mode: auto -> graphics -> blocks -> off
  In preview: arrows/PgUp/PgDn/Home/End scroll, q/Esc/M-1/^X returns to editing.

Configuration:
  nanomd reads /etc/nanorc, then ~/.nanorc, $XDG_CONFIG_HOME/nano/nanorc or
  ~/.config/nano/nanorc, and supports set/unset, include, syntax, color, icolor,
  header, comment, tabgives, linter, formatter, extendsyntax, bind/unbind and string binds.
  Options include colonparsing (-@), solosidescroll (-1), listsyntaxes (-z), newbuffer (-F),
  modernbindings (-/), whitespace, arrowcolor, and anchors saved with positionlog.
  Use -f FILE for one specific rcfile, or -I to ignore all rcfiles. M-1 and M-2 can be
  rebound with: bind M-1 preview main   /   bind M-2 cycleimagemode main"#;
    text.lines().map(|l| l.to_string()).collect()
}

// ----- run entry point -----


fn emergency_candidate(base: &Path, suffix: &str, index: usize) -> PathBuf {
    let mut name = base.as_os_str().to_os_string();
    name.push(suffix);
    if index > 0 {
        name.push(format!(".{}", index));
    }
    PathBuf::from(name)
}

fn emergency_write_buffer(doc: &Document, base: &Path) {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    for index in 0..100_000usize {
        let candidate = emergency_candidate(base, ".save", index);
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&candidate);
        match file {
            Ok(mut f) => {
                let bytes = doc.render_bytes();
                let _ = f.write_all(&bytes);
                let _ = f.flush();
                let msg = format!("\nBuffer written to {}\n", candidate.display());
                unsafe { libc::write(2, msg.as_ptr() as *const libc::c_void, msg.len()); }
                return;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return,
        }
    }
    let msg = "\nToo many .save files\n";
    unsafe { libc::write(2, msg.as_ptr() as *const libc::c_void, msg.len()); }
}

fn emergency_message(text: &str) {
    unsafe { libc::write(2, text.as_ptr() as *const libc::c_void, text.len()); }
}

fn emergency_restore_terminal() {
    let ptr = ORIG_TERMIOS_PTR.load(Ordering::SeqCst);
    if !ptr.is_null() {
        unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, ptr); }
    }
    let seq = b"\x1b[?1000l\x1b[?1006l\x1b[?2004l\x1b[?1049l\x1b[?25h";
    unsafe { libc::write(libc::STDOUT_FILENO, seq.as_ptr() as *const libc::c_void, seq.len()); }
}

fn emergency_die(signal: libc::c_int, crashed: bool) -> ! {
    if SIGNAL_STABS.fetch_add(1, Ordering::SeqCst) > 0 {
        unsafe { libc::_exit(11); }
    }
    emergency_restore_terminal();
    if crashed {
        emergency_message(&format!("Sorry! Nano crashed!  Code: {}.  Please report a bug.\n", signal));
    } else {
        emergency_message("Received SIGHUP or SIGTERM\n");
    }
    let app_ptr = EMERGENCY_APP.load(Ordering::SeqCst);
    if !app_ptr.is_null() {
        let app = unsafe { &*app_ptr };
        for lock in &app.locks {
            if let Some(path) = lock {
                let _ = std::fs::remove_file(path);
            }
        }
        if !app.settings.restricted {
            for doc in &app.buffers {
                if doc.modified {
                    let base = if doc.filename.as_os_str().is_empty() {
                        PathBuf::from(format!("nano.{}", std::process::id()))
                    } else {
                        doc.filename.clone()
                    };
                    emergency_write_buffer(doc, &base);
                }
            }
        }
        let _ = app;
    }
    unsafe { libc::_exit(1); }
}

extern "C" fn handle_hupterm(signal: libc::c_int) {
    emergency_die(signal, false);
}

extern "C" fn handle_crash(signal: libc::c_int) {
    emergency_die(signal, true);
}

fn install_emergency_signals() {
    unsafe {
        libc::signal(libc::SIGINT, libc::SIG_IGN);
        libc::signal(libc::SIGQUIT, libc::SIG_IGN);
        let mut action: libc::sigaction = std::mem::zeroed();
        libc::sigemptyset(&mut action.sa_mask);
        action.sa_flags = 0;
        action.sa_sigaction = handle_hupterm as *const () as libc::sighandler_t;
        libc::sigaction(libc::SIGHUP, &action, std::ptr::null_mut());
        libc::sigaction(libc::SIGTERM, &action, std::ptr::null_mut());
        action.sa_sigaction = handle_crash as *const () as libc::sighandler_t;
        action.sa_flags = libc::SA_RESETHAND;
        libc::sigaction(libc::SIGSEGV, &action, std::ptr::null_mut());
        libc::sigaction(libc::SIGABRT, &action, std::ptr::null_mut());
    }
}

fn clear_emergency_signals() {
    EMERGENCY_APP.store(std::ptr::null_mut(), Ordering::SeqCst);
    unsafe {
        for sig in [libc::SIGHUP, libc::SIGTERM, libc::SIGSEGV, libc::SIGABRT] {
            libc::signal(sig, libc::SIG_DFL);
        }
        libc::signal(libc::SIGINT, libc::SIG_DFL);
        libc::signal(libc::SIGQUIT, libc::SIG_DFL);
    }
}

pub fn run(cli: Cli, cfg: Config) -> i32 {
    if !io::stdout().is_terminal() {
        eprintln!("Standard output is not a terminal");
        return 1;
    }
    if !io::stdin().is_terminal() && cli.files.iter().all(|f| f.path != "-") {
        // Piped stdin with a terminal stdout: behave as if `-` was passed.
    }
    let mut app = App::new(&cli, cfg);
    match app.run_tui() {
        Ok(()) => app.exit_code,
        Err(e) => {
            eprintln!("nanomd: {}", e);
            1
        }
    }
}
