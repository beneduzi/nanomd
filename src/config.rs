//! GNU nano compatible `.nanorc` parser and loader.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::options::Cli;
use crate::settings::{self, Settings};
use crate::style::Style;

#[derive(Debug, Clone)]
pub struct ColorRule {
    pub style: Style,
    pub regex: String,
    pub start: Option<String>,
    pub end: Option<String>,
    pub icolor: bool,
}

impl ColorRule {
    pub fn is_multiline(&self) -> bool {
        self.start.is_some()
    }
}

#[derive(Debug, Clone, Default)]
pub struct SyntaxDef {
    pub name: String,
    pub files: Vec<String>,
    pub headers: Vec<String>,
    pub magic: Vec<String>,
    pub comment: Option<String>,
    pub color_rules: Vec<ColorRule>,
    pub tabgives: Option<String>,
    pub linter: Option<String>,
    pub formatter: Option<String>,
}

#[derive(Debug, Clone)]
pub struct BindingDef {
    pub key: String,
    pub func: String,
    pub menu: String,
    pub unbind: bool,
    pub quoted: bool,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub settings: Settings,
    pub syntaxes: Vec<SyntaxDef>,
    pub bindings: Vec<BindingDef>,
    pub warnings: Vec<String>,
    pub loaded_files: Vec<PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            settings: Settings::default(),
            syntaxes: Vec::new(),
            bindings: Vec::new(),
            warnings: Vec::new(),
            loaded_files: Vec::new(),
        }
    }
}

/// Read the next word from `s` starting at `*pos`, nano style.
///
/// Words may be quoted with `"`. A quote closes a word only when followed by
/// end-of-line or whitespace (this is how nano allows quotes inside regexes).
fn next_word(s: &str, pos: &mut usize) -> Option<String> {
    let b = s.as_bytes();
    while *pos < b.len() && (b[*pos] as char).is_ascii_whitespace() {
        *pos += 1;
    }
    if *pos >= b.len() {
        return None;
    }
    let mut out = String::new();
    let mut in_quotes = false;
    while *pos < b.len() {
        let ch = s[*pos..].chars().next().unwrap();
        let clen = ch.len_utf8();
        if ch == '"' {
            let next = s[*pos + clen..].chars().next();
            let closes = next.is_none() || next.map(|n| n.is_whitespace()).unwrap_or(true);
            if in_quotes {
                if closes {
                    in_quotes = false;
                    *pos += clen;
                    break;
                } else {
                    out.push('"');
                    *pos += clen;
                    continue;
                }
            } else {
                in_quotes = true;
                *pos += clen;
                continue;
            }
        }
        if !in_quotes && ch.is_whitespace() {
            break;
        }
        out.push(ch);
        *pos += clen;
    }
    if in_quotes {
        // Unterminated quote: nano treats the last quote on the line as closing.
        return Some(out);
    }
    Some(out)
}

fn rest_words(s: &str, pos: &mut usize) -> Vec<String> {
    let mut words = Vec::new();
    while let Some(w) = next_word(s, pos) {
        words.push(w);
    }
    words
}

fn expand_tilde(path: &str) -> PathBuf {
    if path == "~" || path.starts_with("~/") {
        if let Ok(home) = std::env::var("HOME") {
            if path == "~" {
                return PathBuf::from(home);
            }
            return PathBuf::from(home).join(&path[2..]);
        }
    }
    PathBuf::from(path)
}

fn warning(origin: &str, line_no: usize, msg: impl AsRef<str>, warnings: &mut Vec<String>) {
    warnings.push(format!("{}:{}: {}", origin, line_no, msg.as_ref()));
}

fn ensure_default_syntax(syntaxes: &mut Vec<SyntaxDef>) -> usize {
    if let Some(i) = syntaxes.iter().position(|s| s.name == "default") {
        return i;
    }
    syntaxes.push(SyntaxDef { name: "default".into(), ..Default::default() });
    syntaxes.len() - 1
}

fn parse_color(text: &str, pos: &mut usize, icolor: bool, target: &mut SyntaxDef, origin: &str, line_no: usize, warnings: &mut Vec<String>) {
    let Some(spec) = next_word(text, pos) else {
        warning(origin, line_no, "Missing color specification", warnings);
        return;
    };
    let style = match settings::parse_syntax_style(&spec) {
        Ok(s) => s,
        Err(e) => {
            warning(origin, line_no, e, warnings);
            return;
        }
    };
    let mut any = false;
    while let Some(tok) = next_word(text, pos) {
        if tok.is_empty() {
            continue;
        }
        if let Some(start) = tok.strip_prefix("start=") {
            let Some(end_tok) = next_word(text, pos) else {
                warning(origin, line_no, "\"start=\" requires a corresponding \"end=\"", warnings);
                return;
            };
            let Some(end) = end_tok.strip_prefix("end=") else {
                warning(origin, line_no, "\"start=\" requires a corresponding \"end=\"", warnings);
                return;
            };
            target.color_rules.push(ColorRule {
                style,
                regex: start.to_string(),
                start: Some(start.to_string()),
                end: Some(end.to_string()),
                icolor,
            });
            any = true;
        } else {
            target.color_rules.push(ColorRule {
                style,
                regex: tok,
                start: None,
                end: None,
                icolor,
            });
            any = true;
        }
    }
    if !any {
        warning(origin, line_no, "Missing regex string after 'color' command", warnings);
    }
}

fn parse_syntax_subcommand(
    keyword: &str,
    s: &str,
    pos: &mut usize,
    syntaxes: &mut Vec<SyntaxDef>,
    target: Option<usize>,
    origin: &str,
    line_no: usize,
    warnings: &mut Vec<String>,
) -> bool {
    let idx = match target {
        Some(i) => i,
        None => match keyword {
            "color" | "icolor" | "comment" | "tabgives" | "linter" | "formatter" | "header" | "magic" => {
                ensure_default_syntax(syntaxes)
            }
            _ => return false,
        },
    };
    match keyword {
        "color" => parse_color(s, pos, false, &mut syntaxes[idx], origin, line_no, warnings),
        "icolor" => parse_color(s, pos, true, &mut syntaxes[idx], origin, line_no, warnings),
        "comment" => {
            if let Some(v) = next_word(s, pos) {
                syntaxes[idx].comment = Some(v);
            }
        }
        "tabgives" => {
            if let Some(v) = next_word(s, pos) {
                syntaxes[idx].tabgives = Some(v);
            }
        }
        "linter" => {
            if let Some(v) = next_word(s, pos) {
                syntaxes[idx].linter = Some(v);
            }
        }
        "formatter" => {
            if let Some(v) = next_word(s, pos) {
                syntaxes[idx].formatter = Some(v);
            }
        }
        "header" => {
            if let Some(v) = next_word(s, pos) {
                syntaxes[idx].headers.push(v);
            }
        }
        "magic" => {
            let v = rest_words(s, pos).join(" ");
            if !v.is_empty() {
                syntaxes[idx].magic.push(v);
            }
        }
        _ => return false,
    }
    true
}

fn parse_rc_text(
    text: &str,
    settings: &mut Settings,
    syntaxes: &mut Vec<SyntaxDef>,
    bindings: &mut Vec<BindingDef>,
    warnings: &mut Vec<String>,
    loaded_files: &mut Vec<PathBuf>,
    origin: &str,
    visited: &mut HashSet<PathBuf>,
    seen_bind: &mut bool,
) {
    let mut active: Option<usize> = None;
    for (line_idx, raw) in text.lines().enumerate() {
        let line_no = line_idx + 1;
        let line = raw.trim_start();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut pos = 0usize;
        let Some(keyword) = next_word(line, &mut pos) else {
            continue;
        };
        match keyword.as_str() {
            "set" | "unset" => {
                let Some(option) = next_word(line, &mut pos) else {
                    warning(origin, line_no, "Missing option name", warnings);
                    continue;
                };
                if option == "modernbindings" && *seen_bind {
                    warning(origin, line_no, format!("Put '{} {}' before first 'bind' command", keyword, option), warnings);
                    continue;
                }
                if keyword == "set" {
                    let arg = next_word(line, &mut pos);
                    if let Err(e) = settings::apply_set(settings, &option, arg.as_deref()) {
                        warning(origin, line_no, e, warnings);
                    }
                } else if let Err(e) = settings::apply_unset(settings, &option) {
                    warning(origin, line_no, e, warnings);
                }
            }
            "include" => {
                let Some(pattern) = next_word(line, &mut pos) else {
                    warning(origin, line_no, "Missing include pattern", warnings);
                    continue;
                };
                let pat = expand_tilde(&pattern);
                let pat_str = pat.to_string_lossy().to_string();
                match glob::glob(&pat_str) {
                    Ok(paths) => {
                        let mut found: Vec<PathBuf> = paths.filter_map(Result::ok).collect();
                        found.sort_by(|a, b| {
                            use std::ffi::CString;
                            use std::os::unix::ffi::OsStrExt;
                            let ca = CString::new(a.as_os_str().as_bytes()).unwrap_or_default();
                            let cb = CString::new(b.as_os_str().as_bytes()).unwrap_or_default();
                            let ord = unsafe { libc::strcoll(ca.as_ptr(), cb.as_ptr()) };
                            ord.cmp(&0).then_with(|| a.cmp(b))
                        });
                        for path in found {
                            if path.is_file() {
                                load_file(&path, settings, syntaxes, bindings, warnings, loaded_files, visited, seen_bind);
                            }
                        }
                    }
                    Err(e) => warning(origin, line_no, format!("Bad include pattern '{}': {}", pattern, e), warnings),
                }
            }
            "syntax" => {
                let Some(name) = next_word(line, &mut pos) else {
                    warning(origin, line_no, "Missing syntax name", warnings);
                    continue;
                };
                let files = rest_words(line, &mut pos);
                let idx = match syntaxes.iter().position(|s| s.name == name) {
                    Some(i) => i,
                    None => {
                        syntaxes.push(SyntaxDef { name: name.clone(), ..Default::default() });
                        syntaxes.len() - 1
                    }
                };
                syntaxes[idx].files.extend(files);
                active = Some(idx);
            }
            "color" | "icolor" | "comment" | "tabgives" | "linter" | "formatter" | "header" | "magic" => {
                parse_syntax_subcommand(&keyword, line, &mut pos, syntaxes, active, origin, line_no, warnings);
            }
            "extendsyntax" => {
                let Some(name) = next_word(line, &mut pos) else {
                    warning(origin, line_no, "Missing syntax name", warnings);
                    continue;
                };
                let Some(sub) = next_word(line, &mut pos) else {
                    warning(origin, line_no, "Missing extendsyntax command", warnings);
                    continue;
                };
                let Some(idx) = syntaxes.iter().position(|s| s.name == name) else {
                    warning(origin, line_no, format!("Unknown syntax '{}'", name), warnings);
                    continue;
                };
                if !parse_syntax_subcommand(&sub, line, &mut pos, syntaxes, Some(idx), origin, line_no, warnings) {
                    warning(origin, line_no, format!("Unknown extendsyntax command '{}'", sub), warnings);
                }
            }
            "bind" | "unbind" => {
                *seen_bind = true;
                let Some(key) = next_word(line, &mut pos) else {
                    warning(origin, line_no, "Missing key", warnings);
                    continue;
                };
                if keyword == "bind" {
                    let rest = &line[pos.min(line.len())..];
                    let quoted = rest.trim_start().starts_with('"');
                    let Some(func) = next_word(line, &mut pos) else {
                        warning(origin, line_no, "Must specify a function to bind the key to", warnings);
                        continue;
                    };
                    let Some(menu) = next_word(line, &mut pos) else {
                        warning(origin, line_no, "Must specify a menu", warnings);
                        continue;
                    };
                    bindings.push(BindingDef { key, func, menu, unbind: false, quoted });
                } else {
                    let Some(menu) = next_word(line, &mut pos) else {
                        warning(origin, line_no, "Must specify a menu", warnings);
                        continue;
                    };
                    bindings.push(BindingDef { key, func: String::new(), menu, unbind: true, quoted: false });
                }
            }
            _ => warning(origin, line_no, format!("Unknown directive '{}'", keyword), warnings),
        }
    }
}

fn load_file(
    path: &Path,
    settings: &mut Settings,
    syntaxes: &mut Vec<SyntaxDef>,
    bindings: &mut Vec<BindingDef>,
    warnings: &mut Vec<String>,
    loaded_files: &mut Vec<PathBuf>,
    visited: &mut HashSet<PathBuf>,
    seen_bind: &mut bool,
) {
    let key = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if !visited.insert(key) {
        return;
    }
    match std::fs::read_to_string(path) {
        Ok(text) => {
            loaded_files.push(path.to_path_buf());
            parse_rc_text(
                &text,
                settings,
                syntaxes,
                bindings,
                warnings,
                loaded_files,
                &path.to_string_lossy(),
                visited,
                seen_bind,
            );
        }
        Err(e) => warnings.push(format!("{}: {}", path.display(), e)),
    }
}

fn user_nanorc() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if let Some(h) = &home {
        let p = h.join(".nanorc");
        if p.is_file() {
            return Some(p);
        }
    }
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        let p = PathBuf::from(xdg).join("nano").join("nanorc");
        if p.is_file() {
            return Some(p);
        }
    }
    if let Some(h) = &home {
        let p = h.join(".config/nano/nanorc");
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

impl Config {
    /// Load configuration with nano's precedence and apply CLI overrides.
    pub fn load(cli: &Cli) -> Config {
        let mut cfg = Config::default();
        let mut visited = HashSet::new();
        let mut seen_bind = false;
        if !cli.ignorercfiles {
            if let Some(rc) = &cli.rcfile {
                if rc.is_file() {
                    load_file(rc, &mut cfg.settings, &mut cfg.syntaxes, &mut cfg.bindings, &mut cfg.warnings, &mut cfg.loaded_files, &mut visited, &mut seen_bind);
                } else {
                    cfg.warnings.push(format!("{}: No such file or directory", rc.display()));
                }
            } else {
                let sys = PathBuf::from("/etc/nanorc");
                if sys.is_file() {
                    load_file(&sys, &mut cfg.settings, &mut cfg.syntaxes, &mut cfg.bindings, &mut cfg.warnings, &mut cfg.loaded_files, &mut visited, &mut seen_bind);
                }
                if let Some(user) = user_nanorc() {
                    load_file(&user, &mut cfg.settings, &mut cfg.syntaxes, &mut cfg.bindings, &mut cfg.warnings, &mut cfg.loaded_files, &mut visited, &mut seen_bind);
                }
            }
        }
        for ov in &cli.overrides {
            let res = if ov.set {
                settings::apply_set(&mut cfg.settings, &ov.name, ov.value.as_deref())
            } else {
                settings::apply_unset(&mut cfg.settings, &ov.name)
            };
            if let Err(e) = res {
                cfg.warnings.push(format!("command line: {}", e));
            }
        }
        cfg.settings.syntax_override = cli.syntax_override.clone();
        settings::finalize(&mut cfg.settings);
        cfg
    }

    /// Parse rc text directly into this config (used by tests and tools).
    pub fn parse_text(&mut self, text: &str, origin: &str) {
        let mut visited = HashSet::new();
        let mut seen_bind = false;
        parse_rc_text(
            text,
            &mut self.settings,
            &mut self.syntaxes,
            &mut self.bindings,
            &mut self.warnings,
            &mut self.loaded_files,
            origin,
            &mut visited,
            &mut seen_bind,
        );
    }

    pub fn syntax_named(&self, name: &str) -> Option<&SyntaxDef> {
        self.syntaxes.iter().find(|s| s.name == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options::{parse_cli, FileArg};

    #[test]
    fn words_and_quotes() {
        let mut p = 0;
        let w = next_word("set brackets \"\"')>]}\"", &mut p).unwrap();
        assert_eq!(w, "set");
        let w = next_word("set brackets \"\"')>]}\"", &mut p).unwrap();
        assert_eq!(w, "brackets");
        let w = next_word("set brackets \"\"')>]}\"", &mut p).unwrap();
        assert_eq!(w, "\"')>]}");
        let mut p = 0;
        let line = "color brightgreen \"'([^'\\]|\\\\.)*'|\\\"([^\\\"\\]|\\\\.)*\\\"|'''|\\\"\\\"\\\"\"";
        let _ = next_word(line, &mut p);
        let _ = next_word(line, &mut p);
        let regex = next_word(line, &mut p).unwrap();
        assert!(regex.starts_with("'([^'"));
    }

    #[test]
    fn parses_options_and_syntax() {
        let mut c = Config::default();
        c.parse_text(
            r#"
set linenumbers
set tabsize 4
set tabstospaces
unset linenumbers
set titlecolor bold,white,blue
syntax rust "\.rs$"
header "^#!.*rust"
comment "//"
color brightcyan "\b(fn|let)\b"
color red start="<!--" end="-->"
linter cargo
tabgives "    "
bind ^L refresh main
unbind M-J main
"#,
            "test",
        );
        assert!(c.warnings.is_empty(), "{:?}", c.warnings);
        assert!(!c.settings.linenumbers);
        assert_eq!(c.settings.tabsize, 4);
        assert!(c.settings.tabstospaces);
        assert_eq!(c.settings.colors.title.bold, true);
        let s = c.syntax_named("rust").unwrap();
        assert_eq!(s.files, vec!["\\.rs$"]);
        assert_eq!(s.headers, vec!["^#!.*rust"]);
        assert_eq!(s.comment.as_deref(), Some("//"));
        assert_eq!(s.color_rules.len(), 2);
        assert!(s.color_rules[1].is_multiline());
        assert_eq!(s.linter.as_deref(), Some("cargo"));
        assert_eq!(s.tabgives.as_deref(), Some("    "));
        assert_eq!(c.bindings.len(), 2);
        assert!(!c.bindings[0].unbind);
        assert!(c.bindings[0].func == "refresh");
        assert!(c.bindings[1].unbind);
        assert_eq!(c.bindings[1].menu, "main");
    }

    #[test]
    fn extendsyntax_and_default() {
        let mut c = Config::default();
        c.parse_text(
            "syntax foo \"\\.foo$\"\ncomment \"#\"\nextendsyntax foo color brightred \"TODO\"\nextendsyntax bar color red x\n",
            "t",
        );
        assert_eq!(c.syntax_named("foo").unwrap().color_rules.len(), 1);
        assert!(c.warnings.iter().any(|w| w.contains("Unknown syntax 'bar'")));
    }

    #[test]
    fn includes_glob_and_cycle_safe() {
        let dir = std::env::temp_dir().join(format!("nanomd_cfg_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        std::fs::write(dir.join("a.nanorc"), "set autoindent\ninclude \"REPLACE\"\n").unwrap();
        let a = dir.join("a.nanorc");
        std::fs::write(&a, format!("set autoindent\ninclude \"{}\"\n", a.display())).unwrap();
        let b = dir.join("b.nanorc");
        std::fs::write(&b, "set linenumbers\n").unwrap();
        let main = dir.join("main.nanorc");
        std::fs::write(&main, format!("include \"{}/*.nanorc\"\nset tabsize 2\n", dir.display())).unwrap();
        let cli = parse_cli(&["-f".into(), main.to_string_lossy().to_string()]).unwrap();
        let cfg = Config::load(&cli);
        assert!(cfg.settings.autoindent);
        assert!(cfg.settings.linenumbers);
        assert_eq!(cfg.settings.tabsize, 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cli_overrides_rcfile_and_ignores() {
        let dir = std::env::temp_dir().join(format!("nanomd_cfg2_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let rc = dir.join("rc");
        std::fs::write(&rc, "set tabsize 2\nset linenumbers\n").unwrap();
        let cli = parse_cli(&["-f".into(), rc.to_string_lossy().to_string(), "-T".into(), "6".into(), "f".into()]).unwrap();
        let cfg = Config::load(&cli);
        assert_eq!(cfg.settings.tabsize, 6);
        assert!(cfg.settings.linenumbers);
        let cli = parse_cli(&["-I".into()]).unwrap();
        let cfg = Config::load(&cli);
        assert!(!cfg.settings.linenumbers);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn syntax_color_regex_with_inner_quotes() {
        let mut c = Config::default();
        c.parse_text(
            "syntax python \"\\.py$\"\ncolor brightgreen \"'([^'\\]|\\\\.)*'|\\\"([^\\\"\\]|\\\\.)*\\\"|'''|\\\"\\\"\\\"\"\ncolor brightgreen start=\"\\\"\\\"\\\"([^\\\"),]|$)\" end=\"(^|[^(\\])\\\"\\\"\\\"\" \"nothing\"\n",
            "t",
        );
        let s = c.syntax_named("python").unwrap();
        assert!(!s.color_rules.is_empty());
        assert!(s.color_rules[0].regex.contains("'''"));
        assert!(s.color_rules[1].start.is_some());
        assert!(s.color_rules[1].start.as_deref().unwrap().contains("([^"));
        assert!(s.color_rules[1].end.is_some());
    }

    #[test]
    fn files_without_plus() {
        let c = parse_cli(&[FileArg { path: "x".into(), line: None, column: None, search: None }.path]).unwrap();
        assert_eq!(c.files[0].path, "x");
    }
}

