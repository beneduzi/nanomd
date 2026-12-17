//! Key chords, actions and the default GNU nano 7.2 key map.

use std::collections::HashMap;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::config::BindingDef;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Menu {
    Main,
    Help,
    Browser,
    Whereis,
    Replace,
    ReplaceWith,
    GotoLine,
    Execute,
    WriteFile,
    InsertFile,
    YesNo,
    Linter,
    All,
}

impl Menu {
    pub fn from_name(name: &str) -> Option<Menu> {
        Some(match name {
            "main" => Menu::Main,
            "help" => Menu::Help,
            "browser" => Menu::Browser,
            "whereis" | "search" => Menu::Whereis,
            "replace" => Menu::Replace,
            "replacewith" => Menu::ReplaceWith,
            "gotoline" => Menu::GotoLine,
            "execute" => Menu::Execute,
            "writefile" | "writeout" => Menu::WriteFile,
            "insertfile" => Menu::InsertFile,
            "yesno" => Menu::YesNo,
            "linter" => Menu::Linter,
            "all" => Menu::All,
            "whereisfile" => Menu::Whereis,
            "gotodir" => Menu::Browser,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    Help, Cancel, Exit, WriteOut, ReadFile, WhereIs, WhereWas, Replace, Cut, Paste, Execute,
    Justify, CursorPos, GoToLine, Undo, Redo, Mark, Copy, Left, Right, Up, Down, WordLeft,
    WordRight, Home, End, ScrollUp, ScrollDown, PrevBlock, NextBlock, ParaBegin, ParaEnd,
    PageUp, PageDown, FirstLine, LastLine, PrevBuffer, NextBuffer, Enter, Tab, Backspace,
    Delete, ChopWordLeft, ChopWordRight, CutTillEof, FullJustify, WordCount, Verbatim, Indent,
    Unindent, Comment, Complete, RecordMacro, RunMacro, Zap, Anchor, PrevAnchor, NextAnchor,
    Spell, Linter, Formatter, Refresh, Center, SaveFile, FindNext, FindPrev, Suspend,
    DiscardBuffer, ToFiles, FirstFile, LastFile, ToPrevWord, ToNextWord, ToggleZero,
    ToggleNoHelp, ToggleConstShow, ToggleSoftWrap, ToggleLineNumbers, ToggleWhitespace,
    ToggleNoSyntax, ToggleSmartHome, ToggleAutoIndent, ToggleCutFromCursor, ToggleBreakLongLines,
    ToggleTabsToSpaces, ToggleMouse, DosFormat, Append, Prepend, BackupToggle,
    FlipConvert, FlipExecute, NewBuffer, PipeText, FlipPipe, CaseSens, Regexp, Backwards,
    FlipReplace, FlipGoto, Older, Newer, GotoDir, Insert, FindBracket,
    Cycle, ScrollLeft, ScrollRight, TopRow, BottomRow,
    Preview, CycleImageMode, NoOp,
}

impl Action {
    /// Map nano rc-file function names (and common aliases) to actions.
    pub fn from_func_name(name: &str) -> Option<Action> {
        use Action::*;
        Some(match name {
            "cancel" => Cancel,
            "help" => Help,
            "exit" => Exit,
            "discardbuffer" => DiscardBuffer,
            "writeout" => WriteOut,
            "savefile" => SaveFile,
            "insert" | "readfile" => ReadFile,
            "whereis" => WhereIs,
            "wherewas" => WhereWas,
            "findprevious" | "findprev" => FindPrev,
            "findnext" => FindNext,
            "replace" => Replace,
            "cut" => Cut,
            "paste" => Paste,
            "execute" => Execute,
            "cutrestoffile" | "cuttilleof" => CutTillEof,
            "copy" => Copy,
            "zap" => Zap,
            "mark" => Mark,
            "tospell" | "speller" | "spell" => Spell,
            "linter" => Linter,
            "formatter" => Formatter,
            "location" => CursorPos,
            "gotoline" => GoToLine,
            "justify" => Justify,
            "fulljustify" => FullJustify,
            "beginpara" => ParaBegin,
            "endpara" => ParaEnd,
            "comment" => Comment,
            "complete" => Complete,
            "indent" => Indent,
            "unindent" => Unindent,
            "chopwordleft" => ChopWordLeft,
            "chopwordright" => ChopWordRight,
            "findbracket" => FindBracket,
            "wordcount" => WordCount,
            "recordmacro" => RecordMacro,
            "runmacro" => RunMacro,
            "anchor" => Anchor,
            "prevanchor" => PrevAnchor,
            "nextanchor" => NextAnchor,
            "undo" => Undo,
            "redo" => Redo,
            "left" | "back" => Left,
            "right" | "forward" => Right,
            "up" | "prevline" => Up,
            "down" | "nextline" => Down,
            "scrollup" => ScrollUp,
            "scrolldown" => ScrollDown,
            "center" => Center,
            "cycle" => Cycle,
            "scrollleft" => ScrollLeft,
            "scrollright" => ScrollRight,
            "toprow" => TopRow,
            "bottomrow" => BottomRow,
            "prevword" => WordLeft,
            "nextword" => WordRight,
            "home" => Home,
            "end" => End,
            "prevblock" => PrevBlock,
            "nextblock" => NextBlock,
            "pageup" | "prevpage" => PageUp,
            "pagedown" | "nextpage" => PageDown,
            "firstline" => FirstLine,
            "lastline" => LastLine,
            "prevbuf" => PrevBuffer,
            "nextbuf" => NextBuffer,
            "verbatim" => Verbatim,
            "tab" => Tab,
            "enter" => Enter,
            "delete" => Delete,
            "backspace" => Backspace,
            "refresh" => Refresh,
            "suspend" => Suspend,
            "casesens" => CaseSens,
            "regexp" => Regexp,
            "backwards" => Backwards,
            "flipreplace" => FlipReplace,
            "flipgoto" => FlipGoto,
            "older" => Older,
            "newer" => Newer,
            "dosformat" => DosFormat,
            "append" => Append,
            "prepend" => Prepend,
            "backup" => BackupToggle,
            "flipexecute" => FlipExecute,
            "flippipe" => FlipPipe,
            "flipconvert" => FlipConvert,
            "flipnewbuffer" | "newbuffer" => NewBuffer,
            "pipe" | "pipetext" => PipeText,
            "tofiles" | "browse" => ToFiles,
            "firstfile" => FirstFile,
            "lastfile" => LastFile,
            "gotodir" => GotoDir,
            "nohelp" => ToggleNoHelp,
            "zero" => ToggleZero,
            "constantshow" => ToggleConstShow,
            "softwrap" => ToggleSoftWrap,
            "linenumbers" => ToggleLineNumbers,
            "whitespace" => ToggleWhitespace,
            "nosyntax" => ToggleNoSyntax,
            "smarthome" => ToggleSmartHome,
            "autoindent" => ToggleAutoIndent,
            "cutfromcursor" => ToggleCutFromCursor,
            "breaklonglines" => ToggleBreakLongLines,
            "tabstospaces" => ToggleTabsToSpaces,
            "mouse" => ToggleMouse,
            "preview" => Preview,
            "cycleimagemode" | "imagemode" => CycleImageMode,
            "do_nothing" | "nothing" => NoOp,
            _ => return None,
        })
    }
}

/// Convert a crossterm key event into nano's canonical chord notation.
pub fn chord_of(ev: &KeyEvent) -> Option<String> {
    let ctrl = ev.modifiers.contains(KeyModifiers::CONTROL);
    let alt = ev.modifiers.contains(KeyModifiers::ALT);
    let shift = ev.modifiers.contains(KeyModifiers::SHIFT);
    let prefix = |base: &str| -> String {
        if ctrl && alt {
            format!("C-M-{}", base)
        } else if ctrl {
            format!("^{}", base)
        } else if alt {
            format!("M-{}", base)
        } else if shift {
            format!("Sh-{}", base)
        } else {
            base.to_string()
        }
    };
    match ev.code {
        KeyCode::Char(c) => {
            let code = c as u32;
            if code == 0 {
                return Some("^Space".into());
            }
            if (1..=26).contains(&code) && !alt && !ctrl {
                return Some(format!("^{}", ((code as u8 - 1 + b'A') as char)));
            }
            if code == 28 && !ctrl && !alt {
                return Some("^\\".into());
            }
            if code == 29 && !ctrl && !alt {
                return Some("^]".into());
            }
            if code == 30 && !ctrl && !alt {
                return Some("^^".into());
            }
            if code == 31 && !ctrl && !alt {
                return Some("^_".into());
            }
            if ctrl && !alt {
                let up = c.to_ascii_uppercase();
                return Some(match up {
                    ' ' => "^Space".into(),
                    '/' | '_' | '-' | '7' => "^_".into(),
                    '\\' | '4' => "^\\".into(),
                    ']' | '5' => "^]".into(),
                    '^' | '6' => "^^".into(),
                    '@' => "^@".into(),
                    _ => format!("^{}", up),
                });
            }
            if alt && !ctrl {
                return Some(match c {
                    ' ' => "M-Space".into(),
                    _ => format!("M-{}", c.to_ascii_uppercase()),
                });
            }
            if ctrl && alt {
                return Some(format!("C-M-{}", c.to_ascii_uppercase()));
            }
            // Plain and shifted printable characters are handled as text input.
            Some(c.to_string())
        }
        KeyCode::Enter => Some(if alt { "M-Enter".into() } else { "Enter".into() }),
        KeyCode::Tab => Some(if shift { "Sh-Tab".into() } else if alt { "M-Tab".into() } else { "Tab".into() }),
        KeyCode::BackTab => Some("Sh-Tab".into()),
        KeyCode::Backspace => {
            if alt {
                Some("M-Bsp".into())
            } else if ctrl {
                Some("^H".into())
            } else {
                Some("Bsp".into())
            }
        }
        KeyCode::Delete => Some(prefix("Del")),
        KeyCode::Insert => Some(if alt { "M-Ins".into() } else if ctrl { "^Ins".into() } else { "Ins".into() }),
        KeyCode::Home => Some(prefix("Home")),
        KeyCode::End => Some(prefix("End")),
        KeyCode::PageUp => Some(prefix("PgUp")),
        KeyCode::PageDown => Some(prefix("PgDn")),
        KeyCode::Left => Some(prefix("Left")),
        KeyCode::Right => Some(prefix("Right")),
        KeyCode::Up => Some(prefix("Up")),
        KeyCode::Down => Some(prefix("Down")),
        KeyCode::Esc => Some("Esc".into()),
        KeyCode::F(n) => Some(format!("F{}", n)),
        _ => None,
    }
}

/// Parse a nano rc-file key specification into our canonical chord name.
pub fn parse_key_spec(spec: &str) -> Option<String> {
    let s = spec.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(rest) = s.strip_prefix("^") {
        if rest.eq_ignore_ascii_case("Space") {
            return Some("^Space".into());
        }
        let c = rest.chars().next()?;
        return Some(match c.to_ascii_uppercase() {
            '/' | '_' | '-' => "^_".into(),
            ' ' => "^Space".into(),
            x => format!("^{}", x),
        });
    }
    if let Some(rest) = s.strip_prefix("M-") {
        if rest.eq_ignore_ascii_case("Space") {
            return Some("M-Space".into());
        }
        let low = rest.to_ascii_lowercase();
        let named = match low.as_str() {
            "left" => Some("Left"),
            "right" => Some("Right"),
            "up" => Some("Up"),
            "down" => Some("Down"),
            "ins" | "insert" => Some("Ins"),
            "del" | "delete" => Some("Del"),
            "home" => Some("Home"),
            "end" => Some("End"),
            "pgup" | "pageup" => Some("PgUp"),
            "pgdn" | "pagedown" => Some("PgDn"),
            "bsp" | "backspace" => Some("Bsp"),
            "tab" => Some("Tab"),
            "enter" | "return" => Some("Enter"),
            _ => None,
        };
        if let Some(name) = named {
            return Some(format!("M-{}", name));
        }
        let c = rest.chars().next()?;
        return Some(format!("M-{}", c.to_ascii_uppercase()));
    }
    if let Some(rest) = s.strip_prefix("Sh-") {
        return Some(format!("Sh-{}", normalize_named(rest)));
    }
    Some(normalize_named(s))
}

fn normalize_named(s: &str) -> String {
    match s.to_ascii_lowercase().as_str() {
        "tab" => "Tab".into(),
        "btab" | "backtab" => "Sh-Tab".into(),
        "enter" | "return" => "Enter".into(),
        "bsp" | "backspace" => "Bsp".into(),
        "del" | "delete" => "Del".into(),
        "ins" | "insert" => "Ins".into(),
        "home" => "Home".into(),
        "end" => "End".into(),
        "left" => "Left".into(),
        "right" => "Right".into(),
        "up" => "Up".into(),
        "down" => "Down".into(),
        "pgup" | "pageup" => "PgUp".into(),
        "pgdn" | "pagedown" => "PgDn".into(),
        "esc" | "escape" => "Esc".into(),
        other => {
            let upper = other.to_ascii_uppercase();
            if upper.starts_with('F') && upper[1..].chars().all(|c| c.is_ascii_digit()) {
                upper
            } else {
                s.to_string()
            }
        }
    }
}

/// The default nano classic binding for a menu and chord.
pub fn default_action(menu: Menu, chord: &str) -> Option<Action> {
    default_action_ext(menu, chord, false)
}

/// The default binding for a menu and chord; `modern` selects
/// `--modernbindings` / `set modernbindings`.
pub fn default_action_ext(menu: Menu, chord: &str, modern: bool) -> Option<Action> {
    use Action::*;
    if menu != Menu::Main {
        if modern {
            // Modern bindings override a few keys in non-main menus.
            match (menu, chord) {
                (_, "^H") | (_, "^N") if menu != Menu::Help => return Some(Help),
                (Menu::Help, "^H") | (Menu::Help, "^N") => return Some(Exit),
                (_, "^Q") => return Some(Exit),
                (_, "^D") => return Some(FindPrev),
                (_, "^G") => return Some(FindNext),
                (_, "^B") => return Some(WhereWas),
                (_, "^F") => return Some(WhereIs),
                _ => {}
            }
        }
        return match (menu, chord) {
            (_, "^C") | (_, "Esc") | (_, "^G") if !modern => Some(Cancel),
            (_, "^C") | (_, "Esc") if modern => Some(Cancel),
            (Menu::Help, "^X") | (Menu::Help, "F2") | (Menu::Help, "q") | (Menu::Help, "Q") => Some(Exit),
            (Menu::Help, "^Y") | (Menu::Help, "PgUp") | (Menu::Help, "F7") | (Menu::Help, "Bsp") => Some(PageUp),
            (Menu::Help, "^V") | (Menu::Help, "PgDn") | (Menu::Help, "F8") | (Menu::Help, "Space") => Some(PageDown),
            (Menu::Help, "^P") | (Menu::Help, "Up") => Some(Up),
            (Menu::Help, "^N") | (Menu::Help, "Down") => Some(Down),
            (Menu::Help, "^W") | (Menu::Help, "^F") | (Menu::Help, "F6") => Some(WhereIs),
            (Menu::Help, "M-W") | (Menu::Help, "M-F") => Some(FindNext),
            (Menu::Help, "M-Q") | (Menu::Help, "M-B") => Some(FindPrev),
            (Menu::Help, "^L") => Some(Refresh),
            (Menu::Help, "^Q") | (Menu::Help, "^B") => Some(WhereWas),
            (Menu::Help, "M-\\") | (Menu::Help, "^Home") => Some(FirstLine),
            (Menu::Help, "M-/") | (Menu::Help, "^End") => Some(LastLine),
            (Menu::Browser, "^T") => Some(Exit),
            (Menu::Browser, "^Y") | (Menu::Browser, "PgUp") | (Menu::Browser, "F7") | (Menu::Browser, "Bsp") => Some(PageUp),
            (Menu::Browser, "^V") | (Menu::Browser, "PgDn") | (Menu::Browser, "F8") | (Menu::Browser, "Space") => Some(PageDown),
            (Menu::Browser, "^P") | (Menu::Browser, "Up") => Some(Up),
            (Menu::Browser, "^N") | (Menu::Browser, "Down") => Some(Down),
            (Menu::Browser, "Left") => Some(Left),
            (Menu::Browser, "Right") => Some(Right),
            (Menu::Browser, "M-\\") | (Menu::Browser, "Home") => Some(FirstFile),
            (Menu::Browser, "M-/") | (Menu::Browser, "End") => Some(LastFile),
            (Menu::Browser, "/") | (Menu::Browser, "^_") | (Menu::Browser, "M-G") => Some(GotoDir),
            (Menu::Browser, "^L") | (Menu::Browser, "^R") => Some(Refresh),
            (Menu::Browser, "^W") | (Menu::Browser, "^F") | (Menu::Browser, "F6") => Some(WhereIs),
            (Menu::Browser, "^Q") | (Menu::Browser, "^B") => Some(WhereWas),
            (Menu::Browser, "M-W") | (Menu::Browser, "M-F") => Some(FindNext),
            (Menu::Browser, "M-Q") | (Menu::Browser, "M-B") => Some(FindPrev),
            (Menu::Browser, "M-7") | (Menu::Browser, "^Up") => Some(PrevBlock),
            (Menu::Browser, "M-8") | (Menu::Browser, "^Down") => Some(NextBlock),
            (Menu::Whereis | Menu::Replace, "M-C") => Some(CaseSens),
            (Menu::Whereis | Menu::Replace, "M-R") => Some(Regexp),
            (Menu::Whereis | Menu::Replace, "M-B") => Some(Backwards),
            (Menu::Whereis | Menu::Replace | Menu::ReplaceWith, "^R") => Some(FlipReplace),
            (Menu::Whereis | Menu::GotoLine, "^T") | (Menu::Whereis | Menu::GotoLine, "^_") => Some(FlipGoto),
            (Menu::Whereis | Menu::Replace | Menu::ReplaceWith, "^P") | (Menu::Whereis | Menu::Replace | Menu::ReplaceWith, "Up") => Some(Older),
            (Menu::Whereis | Menu::Replace | Menu::ReplaceWith, "^N") | (Menu::Whereis | Menu::Replace | Menu::ReplaceWith, "Down") => Some(Newer),
            (Menu::Whereis | Menu::GotoLine, "^Y") => Some(FirstLine),
            (Menu::Whereis | Menu::GotoLine, "^V") => Some(LastLine),
            (Menu::WriteFile | Menu::InsertFile, "^T") => Some(ToFiles),
            (Menu::WriteFile, "M-D") => Some(DosFormat),
            (Menu::WriteFile, "M-A") => Some(Append),
            (Menu::WriteFile, "M-P") => Some(Prepend),
            (Menu::WriteFile, "M-B") => Some(BackupToggle),
            (Menu::InsertFile, "M-N") => Some(FlipConvert),
            (Menu::InsertFile | Menu::Execute, "M-F") => Some(NewBuffer),
            (Menu::InsertFile | Menu::Execute, "^X") => Some(FlipExecute),
            (Menu::Execute, "M-\\") => Some(FlipPipe),
            (Menu::YesNo, "Y") | (Menu::YesNo, "y") => Some(Enter),
            (Menu::YesNo, "N") | (Menu::YesNo, "n") => Some(Cancel),
            _ => None,
        };
    }
    if modern {
        match chord {
            "^H" | "F1" => return Some(Help),
            "^Q" | "F2" => return Some(Exit),
            "^S" => return Some(SaveFile),
            "^W" => return Some(WriteOut),
            "^O" => return Some(ReadFile),
            "^B" => return Some(WhereWas),
            "^F" => return Some(WhereIs),
            "^D" => return Some(FindPrev),
            "^G" => return Some(FindNext),
            "^R" => return Some(Replace),
            "^T" => return Some(GoToLine),
            "^P" => return Some(CursorPos),
            "^Z" => return Some(Undo),
            "^Y" => return Some(Redo),
            "^A" => return Some(Mark),
            "^E" => return Some(Execute),
            "^X" => return Some(Cut),
            "^C" => return Some(Copy),
            "^V" => return Some(Paste),
            // These classic bindings are intentionally absent in modern mode.
            "^N" => return None,
            _ => {}
        }
    }
    Some(match chord {
        "M-1" => Preview,
        "M-2" => CycleImageMode,
        "^M" | "Enter" => Enter,
        "^H" | "Bsp" | "Sh-Del" => Backspace,
        "^D" | "Del" => Delete,
        "^I" | "Tab" => Tab,
        "^G" | "F1" if !modern => Help,
        "^X" | "F2" if !modern => Exit,
        "^S" if !modern => SaveFile,
        "^O" | "F3" if !modern => WriteOut,
        "^R" | "Ins" | "F5" if !modern => ReadFile,
        "^B" if !modern => WhereWas,
        "^F" if !modern => WhereIs,
        "^Q" if !modern => WhereWas,
        "^W" | "F6" if !modern => WhereIs,
        "^\\" | "M-R" => Replace,
        "^K" | "F9" => Cut,
        "^U" | "F10" => Paste,
        "^T" if !modern => Execute,
        "^J" | "F4" => Justify,
        "^C" | "F11" if !modern => CursorPos,
        "^_" | "M-G" => GoToLine,
        "^Y" | "PgUp" | "F7" if !modern => PageUp,
        "^V" | "PgDn" | "F8" if !modern => PageDown,
        "M-\\" | "^Home" => FirstLine,
        "M-/" | "^End" => LastLine,
        "M-F" | "M-W" => FindNext,
        "M-B" | "M-Q" => FindPrev,
        "M-]" | "M-A" | "^6" | "^^" => Mark,
        "M-6" | "M-^" => Copy,
        "M-}" => Indent,
        "M-{" | "Sh-Tab" => Unindent,
        "M-:" => RecordMacro,
        "M-;" => RunMacro,
        "M-U" => Undo,
        "M-E" => Redo,
        "M-Bsp" | "Sh-^Del" => ChopWordLeft,
        "^Del" => ChopWordRight,
        "M-Del" => Zap,
        "M-Ins" | "M-\"" => Anchor,
        "M-'" => NextAnchor,
        "M-PgUp" => PrevAnchor,
        "M-PgDn" => NextAnchor,
        "^]" => Complete,
        "M-3" => Comment,
        "Left" => Left,
        "Right" => Right,
        "^A" | "Home" if !modern => Home,
        "^E" | "End" if !modern => End,
        "^P" | "Up" if !modern => Up,
        "^N" | "Down" if !modern => Down,
        "Up" => Up,
        "Down" => Down,
        "^Left" | "M-Space" => WordLeft,
        "^Right" | "^Space" => WordRight,
        "^Up" | "M-7" => PrevBlock,
        "^Down" | "M-8" => NextBlock,
        "M-9" | "M-(" => ParaBegin,
        "M-0" | "M-)" => ParaEnd,
        "M-Up" | "M--" | "M-_" => ScrollUp,
        "M-Down" | "M-+" | "M-=" => ScrollDown,
        "M-Home" => TopRow,
        "M-End" => BottomRow,
        "M-%" => Cycle,
        "^L" if !modern => Center,
        "M-<" => ScrollLeft,
        "M->" => ScrollRight,
        "M-," | "M-Left" => PrevBuffer,
        "M-." | "M-Right" => NextBuffer,
        "M-V" => Verbatim,
        "M-T" => CutTillEof,
        "M-D" => WordCount,
        "M-J" => FullJustify,
        "M-Z" => ToggleZero,
        "M-X" => ToggleNoHelp,
        "M-C" => ToggleConstShow,
        "M-S" | "M-$" => ToggleSoftWrap,
        "M-N" | "M-#" => ToggleLineNumbers,
        "M-P" => ToggleWhitespace,
        "M-Y" => ToggleNoSyntax,
        "M-H" => ToggleSmartHome,
        "M-I" => ToggleAutoIndent,
        "M-K" => ToggleCutFromCursor,
        "M-L" => ToggleBreakLongLines,
        "M-O" => ToggleTabsToSpaces,
        "M-M" => ToggleMouse,
        "F12" => Spell,
        _ => return None,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoundBinding {
    Action(Action),
    Text(String),
}

/// Key map with rc-file overrides (`bind`/`unbind`).
#[derive(Debug, Clone, Default)]
pub struct KeyMaps {
    overrides: HashMap<(Menu, String), Option<Action>>,
    strings: HashMap<(Menu, String), String>,
    modern: bool,
}

impl KeyMaps {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_modern(&mut self, modern: bool) {
        self.modern = modern;
    }

    pub fn is_modern(&self) -> bool {
        self.modern
    }

    pub fn apply_bindings(&mut self, bindings: &[BindingDef]) -> Vec<String> {
        let mut warnings = Vec::new();
        for b in bindings {
            let Some(menu) = Menu::from_name(&b.menu) else {
                warnings.push(format!("Unknown menu: {}", b.menu));
                continue;
            };
            let Some(key) = parse_key_spec(&b.key) else {
                warnings.push(format!("Unknown key: {}", b.key));
                continue;
            };
            if b.unbind {
                self.overrides.insert((menu, key.clone()), None);
                self.strings.remove(&(menu, key));
            } else if b.quoted || b.func.contains('{') || b.func.contains('}') {
                let mut bad = None;
                let raw = b.func.as_str();
                let mut chars = raw.char_indices().peekable();
                while let Some((i, c)) = chars.next() {
                    if c == '{' {
                        if matches!(raw[i..].chars().nth(1), Some('{')) { chars.next(); continue; }
                        if let Some(end) = raw[i + 1..].find('}') {
                            let name = &raw[i + 1..i + 1 + end];
                            if Action::from_func_name(name.trim()).is_none() {
                                bad = Some(name.to_string());
                                break;
                            }
                            for _ in 0..end + 1 { chars.next(); }
                        }
                    }
                }
                if let Some(name) = bad {
                    warnings.push(format!("Unknown function: {}", name));
                } else {
                    self.overrides.remove(&(menu, key.clone()));
                    self.strings.insert((menu, key), b.func.clone());
                }
            } else {
                let func = b.func.trim();
                match Action::from_func_name(func) {
                    Some(act) => {
                        self.strings.remove(&(menu, key.clone()));
                        self.overrides.insert((menu, key), Some(act));
                    }
                    None => warnings.push(format!("Unknown function: {}", b.func)),
                }
            }
        }
        warnings
    }

    /// Resolve a chord in a menu: specific override, `all` override, default.
    pub fn action_for_chord(&self, menu: Menu, chord: &str) -> Option<Action> {
        if let Some(ov) = self.overrides.get(&(menu, chord.to_string())) {
            return *ov;
        }
        if menu != Menu::All {
            if let Some(ov) = self.overrides.get(&(Menu::All, chord.to_string())) {
                return *ov;
            }
        }
        default_action_ext(menu, chord, self.modern)
    }

    pub fn action(&self, menu: Menu, ev: &KeyEvent) -> Option<Action> {
        let chord = chord_of(ev)?;
        self.action_for_chord(menu, &chord)
    }

    pub fn resolve(&self, menu: Menu, ev: &KeyEvent) -> Option<BoundBinding> {
        let chord = chord_of(ev)?;
        if let Some(ov) = self.overrides.get(&(menu, chord.clone())) {
            return ov.map(BoundBinding::Action);
        }
        if let Some(text) = self.strings.get(&(menu, chord.clone())) {
            return Some(BoundBinding::Text(text.clone()));
        }
        if menu != Menu::All {
            if let Some(ov) = self.overrides.get(&(Menu::All, chord.clone())) {
                return ov.map(BoundBinding::Action);
            }
            if let Some(text) = self.strings.get(&(Menu::All, chord.clone())) {
                return Some(BoundBinding::Text(text.clone()));
            }
        }
        default_action_ext(menu, &chord, self.modern).map(BoundBinding::Action)
    }

    pub fn has_override(&self, menu: Menu, ev: &KeyEvent) -> bool {
        let Some(chord) = chord_of(ev) else { return false };
        self.overrides.contains_key(&(menu, chord.clone())) || self.overrides.contains_key(&(Menu::All, chord))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, mods)
    }

    fn chord(code: KeyCode, mods: KeyModifiers) -> String {
        chord_of(&ev(code, mods)).unwrap()
    }

    #[test]
    fn canonical_chords() {
        assert_eq!(chord(KeyCode::Char('g'), KeyModifiers::CONTROL), "^G");
        assert_eq!(chord(KeyCode::Char('G'), KeyModifiers::CONTROL | KeyModifiers::SHIFT), "^G");
        assert_eq!(chord(KeyCode::Char('x'), KeyModifiers::ALT), "M-X");
        assert_eq!(chord(KeyCode::Left, KeyModifiers::CONTROL), "^Left");
        assert_eq!(chord(KeyCode::Left, KeyModifiers::ALT), "M-Left");
        assert_eq!(chord(KeyCode::Char(' '), KeyModifiers::CONTROL), "^Space");
        assert_eq!(chord(KeyCode::Char('/'), KeyModifiers::CONTROL), "^_");
        // Legacy terminal encoding for Ctrl-\\ and Ctrl-] arrives as Ctrl-4/Ctrl-5.
        assert_eq!(chord(KeyCode::Char('4'), KeyModifiers::CONTROL), "^\\");
        assert_eq!(chord(KeyCode::Char('5'), KeyModifiers::CONTROL), "^]");
        assert_eq!(chord(KeyCode::Char('_'), KeyModifiers::CONTROL), "^_");
        assert_eq!(chord(KeyCode::BackTab, KeyModifiers::SHIFT), "Sh-Tab");
        assert_eq!(chord(KeyCode::Delete, KeyModifiers::CONTROL), "^Del");
        assert_eq!(chord(KeyCode::F(1), KeyModifiers::NONE), "F1");
        assert_eq!(chord(KeyCode::Backspace, KeyModifiers::ALT), "M-Bsp");
    }

    #[test]
    fn parse_specs_normalise() {
        assert_eq!(parse_key_spec("^G").unwrap(), "^G");
        assert_eq!(parse_key_spec("^/").unwrap(), "^_");
        assert_eq!(parse_key_spec("M-x").unwrap(), "M-X");
        assert_eq!(parse_key_spec("Sh-Tab").unwrap(), "Sh-Tab");
        assert_eq!(parse_key_spec("F3").unwrap(), "F3");
        assert_eq!(parse_key_spec("^Space").unwrap(), "^Space");
        assert_eq!(parse_key_spec("M-Space").unwrap(), "M-Space");
    }

    #[test]
    fn all_core_default_shortcuts() {
        let m = Menu::Main;
        for (spec, action) in [
            ("^G", Action::Help), ("^X", Action::Exit), ("^O", Action::WriteOut),
            ("^R", Action::ReadFile), ("^S", Action::SaveFile), ("^W", Action::WhereIs),
            ("^Q", Action::WhereWas), ("^\\", Action::Replace), ("^K", Action::Cut),
            ("^U", Action::Paste), ("^T", Action::Execute), ("^J", Action::Justify),
            ("^C", Action::CursorPos), ("^_", Action::GoToLine), ("^B", Action::WhereWas),
            ("^F", Action::WhereIs), ("^A", Action::Home), ("^E", Action::End),
            ("^P", Action::Up), ("^N", Action::Down), ("^Y", Action::PageUp),
            ("^V", Action::PageDown), ("^L", Action::Center),
        ] {
            assert_eq!(default_action(m, spec), Some(action), "{}", spec);
        }
        assert_eq!(default_action(m, "^Z"), None);
    }

    #[test]
    fn meta_shortcuts() {
        let m = Menu::Main;
        for (spec, action) in [
            ("M-U", Action::Undo), ("M-E", Action::Redo), ("M-A", Action::Mark),
            ("M-6", Action::Copy), ("M-}", Action::Indent),
            ("M-{", Action::Unindent), ("M-:", Action::RecordMacro), ("M-;", Action::RunMacro),
            ("M-3", Action::Comment), ("M-]", Action::Mark), ("M-T", Action::CutTillEof),
            ("M-J", Action::FullJustify), ("M-D", Action::WordCount), ("M-V", Action::Verbatim),
            ("M-\\", Action::FirstLine), ("M-/", Action::LastLine), ("M-W", Action::FindNext),
            ("M-F", Action::FindNext), ("M-Q", Action::FindPrev), ("M-B", Action::FindPrev),
            ("M-<", Action::ScrollLeft), ("M->", Action::ScrollRight), ("M-%", Action::Cycle),
            ("M-\"", Action::Anchor), ("M-'", Action::NextAnchor),
            ("M-S", Action::ToggleSoftWrap), ("M-N", Action::ToggleLineNumbers),
            ("M-P", Action::ToggleWhitespace), ("M-Y", Action::ToggleNoSyntax), ("M-C", Action::ToggleConstShow),
            ("M-X", Action::ToggleNoHelp), ("M-Z", Action::ToggleZero), ("M-I", Action::ToggleAutoIndent),
            ("M-K", Action::ToggleCutFromCursor), ("M-L", Action::ToggleBreakLongLines),
            ("M-O", Action::ToggleTabsToSpaces), ("M-M", Action::ToggleMouse), ("M-H", Action::ToggleSmartHome),
            ("M-1", Action::Preview), ("M-2", Action::CycleImageMode),
        ] {
            assert_eq!(default_action(m, spec), Some(action), "{}", spec);
        }
    }

    #[test]
    fn function_keys() {
        let m = Menu::Main;
        let pairs = [("F1", Action::Help), ("F2", Action::Exit), ("F3", Action::WriteOut), ("F4", Action::Justify), ("F5", Action::ReadFile), ("F6", Action::WhereIs), ("F7", Action::PageUp), ("F8", Action::PageDown), ("F9", Action::Cut), ("F10", Action::Paste), ("F11", Action::CursorPos), ("F12", Action::Spell)];
        for (k, a) in pairs {
            assert_eq!(default_action(m, k), Some(a));
        }
    }

    #[test]
    fn bind_unbind_overrides() {
        let mut km = KeyMaps::new();
        let binds = vec![
            BindingDef { key: "^L".into(), func: "refresh".into(), menu: "main".into(), unbind: false, quoted: false },
            BindingDef { key: "M-J".into(), func: String::new(), menu: "main".into(), unbind: true, quoted: false },
            BindingDef { key: "^V".into(), func: "paste".into(), menu: "all".into(), unbind: false, quoted: false },
        ];
        assert!(km.apply_bindings(&binds).is_empty());
        assert_eq!(km.action_for_chord(Menu::Main, "^L"), Some(Action::Refresh));
        assert_eq!(km.action_for_chord(Menu::Main, "M-J"), None);
        assert_eq!(km.action_for_chord(Menu::Main, "^V"), Some(Action::Paste));
        assert_eq!(km.action_for_chord(Menu::WriteFile, "^V"), Some(Action::Paste));
    }

    #[test]
    fn unknown_bindings_warn() {
        let mut km = KeyMaps::new();
        let w = km.apply_bindings(&[BindingDef { key: "^L".into(), func: "wat".into(), menu: "main".into(), unbind: false, quoted: false }]);
        assert_eq!(w.len(), 1);
    }

    #[test]
    fn action_lookup_from_funcs() {
        assert_eq!(Action::from_func_name("cutrestoffile"), Some(Action::CutTillEof));
        assert_eq!(Action::from_func_name("prevword"), Some(Action::WordLeft));
        assert_eq!(Action::from_func_name("notafunction"), None);
    }

    #[test]
    fn modern_bindings() {
        let m = Menu::Main;
        for (spec, action) in [
            ("^Q", Action::Exit), ("^X", Action::Cut), ("^C", Action::Copy),
            ("^V", Action::Paste), ("^Z", Action::Undo), ("^Y", Action::Redo),
            ("^O", Action::ReadFile), ("^W", Action::WriteOut), ("^R", Action::Replace),
            ("^G", Action::FindNext), ("^D", Action::FindPrev), ("^A", Action::Mark),
            ("^T", Action::GoToLine), ("^P", Action::CursorPos), ("^E", Action::Execute),
            ("^F", Action::WhereIs), ("^B", Action::WhereWas), ("^S", Action::SaveFile),
            ("^H", Action::Help),
        ] {
            assert_eq!(default_action_ext(m, spec, true), Some(action), "{}", spec);
        }
        assert_eq!(default_action_ext(m, "^N", true), None);
        assert_eq!(default_action_ext(m, "M-F", true), Some(Action::FindNext));
    }
}
