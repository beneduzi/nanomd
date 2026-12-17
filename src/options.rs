//! Command-line parsing compatible with GNU nano 7.2.

use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliAction {
    Run,
    Help,
    Version,
    ListSyntaxes,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchStart {
    pub pattern: String,
    pub forward: bool,
    pub case_sensitive: Option<bool>,
    pub regex: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileArg {
    pub path: String,
    pub line: Option<isize>,
    pub column: Option<isize>,
    pub search: Option<SearchStart>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionOverride {
    pub name: String,
    pub value: Option<String>,
    pub set: bool,
}

#[derive(Debug, Clone)]
pub struct Cli {
    pub action: CliAction,
    pub overrides: Vec<OptionOverride>,
    pub files: Vec<FileArg>,
    pub rcfile: Option<PathBuf>,
    pub ignorercfiles: bool,
    pub syntax_override: Option<String>,
    pub show_help: bool,
}

impl Default for Cli {
    fn default() -> Self {
        Self {
            action: CliAction::Run,
            overrides: Vec::new(),
            files: Vec::new(),
            rcfile: None,
            ignorercfiles: false,
            syntax_override: None,
            show_help: false,
        }
    }
}

pub fn help_text() -> String {
    include_str!("../assets/nano_help.txt").to_string()
}

pub fn version_text() -> String {
    include_str!("../assets/nano_version.txt").to_string()
}

fn long_opt(name: &str) -> Option<(&'static str, bool)> {
    Some(match name {
        "smarthome" => ("smarthome", false),
        "backup" => ("backup", false),
        "backupdir" => ("backupdir", true),
        "boldtext" => ("boldtext", false),
        "tabstospaces" => ("tabstospaces", false),
        "multibuffer" => ("multibuffer", false),
        "newbuffer" => ("multibuffer", false),
        "locking" => ("locking", false),
        "historylog" => ("historylog", false),
        "ignorercfiles" => ("ignorercfiles", false),
        "guidestripe" => ("guidestripe", true),
        "rawsequences" => ("rawsequences", false),
        "nonewlines" => ("nonewlines", false),
        "trimblanks" => ("trimblanks", false),
        "noconvert" => ("noconvert", false),
        "bookstyle" => ("bookstyle", false),
        "positionlog" => ("positionlog", false),
        "quotestr" => ("quotestr", true),
        "restricted" => ("restricted", false),
        "softwrap" => ("softwrap", false),
        "tabsize" => ("tabsize", true),
        "quickblank" => ("quickblank", false),
        "version" => ("version", false),
        "wordbounds" => ("wordbounds", false),
        "wordchars" => ("wordchars", true),
        "syntax" => ("syntax", true),
        "zap" => ("zap", false),
        "atblanks" => ("atblanks", false),
        "breaklonglines" => ("breaklonglines", false),
        "constantshow" => ("constantshow", false),
        "rebinddelete" => ("rebinddelete", false),
        "emptyline" => ("emptyline", false),
        "rcfile" => ("rcfile", true),
        "showcursor" => ("showcursor", false),
        "help" => ("help", false),
        "autoindent" => ("autoindent", false),
        "jumpyscrolling" => ("jumpyscrolling", false),
        "cutfromcursor" => ("cutfromcursor", false),
        "linenumbers" => ("linenumbers", false),
        "mouse" => ("mouse", false),
        "noread" => ("noread", false),
        "operatingdir" => ("operatingdir", true),
        "preserve" => ("preserve", false),
        "indicator" => ("indicator", false),
        "fill" => ("fill", true),
        "speller" => ("speller", true),
        "saveonexit" => ("saveonexit", false),
        "unix" => ("unix", false),
        "view" => ("view", false),
        "nowrap" => ("nowrap", false),
        "nohelp" => ("nohelp", false),
        "afterends" => ("afterends", false),
        "stateflags" => ("stateflags", false),
        "minibar" => ("minibar", false),
        "zero" => ("zero", false),
        "listsyntaxes" => ("listsyntaxes", false),
        "colonparsing" => ("colonparsing", false),
        "solosidescroll" => ("solosidescroll", false),
        "modernbindings" => ("modernbindings", false),
        "whitespacedisplay" | "whitespace" => ("whitespacedisplay", false),
        _ => return None,
    })
}

fn short_opt(c: char) -> Option<(&'static str, bool)> {
    Some(match c {
        'A' => ("smarthome", false),
        'B' => ("backup", false),
        'C' => ("backupdir", true),
        'D' => ("boldtext", false),
        'E' => ("tabstospaces", false),
        'F' => ("multibuffer", false),
        'G' => ("locking", false),
        'H' => ("historylog", false),
        'I' => ("ignorercfiles", false),
        'J' => ("guidestripe", true),
        'K' => ("rawsequences", false),
        'L' => ("nonewlines", false),
        'M' => ("trimblanks", false),
        'N' => ("noconvert", false),
        'O' => ("bookstyle", false),
        'P' => ("positionlog", false),
        'Q' => ("quotestr", true),
        'R' => ("restricted", false),
        'S' => ("softwrap", false),
        'T' => ("tabsize", true),
        'U' => ("quickblank", false),
        'V' => ("version", false),
        'W' => ("wordbounds", false),
        'X' => ("wordchars", true),
        'Y' => ("syntax", true),
        'Z' => ("zap", false),
        'a' => ("atblanks", false),
        'b' => ("breaklonglines", false),
        'c' => ("constantshow", false),
        'd' => ("rebinddelete", false),
        'e' => ("emptyline", false),
        'f' => ("rcfile", true),
        'g' => ("showcursor", false),
        'h' => ("help", false),
        'i' => ("autoindent", false),
        'j' => ("jumpyscrolling", false),
        'k' => ("cutfromcursor", false),
        'l' => ("linenumbers", false),
        'm' => ("mouse", false),
        'n' => ("noread", false),
        'o' => ("operatingdir", true),
        'p' => ("preserve", false),
        'q' => ("indicator", false),
        'r' => ("fill", true),
        's' => ("speller", true),
        't' => ("saveonexit", false),
        'u' => ("unix", false),
        'v' => ("view", false),
        'w' => ("nowrap", false),
        'x' => ("nohelp", false),
        'y' => ("afterends", false),
        '%' => ("stateflags", false),
        '_' => ("minibar", false),
        '0' => ("zero", false),
        'z' => ("listsyntaxes", false),
        '@' => ("colonparsing", false),
        '1' => ("solosidescroll", false),
        '/' => ("modernbindings", false),
        _ => return None,
    })
}

fn parse_plus(spec: &str) -> Result<(Option<isize>, Option<isize>, Option<SearchStart>), String> {
    if spec.is_empty() {
        return Err("Invalid '+' argument".into());
    }
    let bytes = spec.as_bytes();
    if bytes[0] == b'/' || bytes[0] == b'?' {
        return Ok((
            None,
            None,
            Some(SearchStart {
                pattern: spec[1..].to_string(),
                forward: bytes[0] == b'/',
                case_sensitive: None,
                regex: None,
            }),
        ));
    }
    // Optional c/C/r/R flags followed by / or ? for a search start.
    let mut i = 0;
    let mut cs = None;
    let mut re = None;
    let mut saw_flag = false;
    while i < spec.len() {
        let c = spec[i..].chars().next().unwrap();
        match c {
            'c' => { cs = Some(true); saw_flag = true; i += 1; }
            'C' => { cs = Some(false); saw_flag = true; i += 1; }
            'r' => { re = Some(true); saw_flag = true; i += 1; }
            'R' => { re = Some(false); saw_flag = true; i += 1; }
            _ => break,
        }
    }
    if i < spec.len() && (spec.as_bytes()[i] == b'/' || spec.as_bytes()[i] == b'?') {
        return Ok((
            None,
            None,
            Some(SearchStart {
                pattern: spec[i + 1..].to_string(),
                forward: spec.as_bytes()[i] == b'/',
                case_sensitive: cs,
                regex: re,
            }),
        ));
    }
    if saw_flag {
        // No delimiter: fall through and let the numeric parser reject it.
    }
    let (l, c) = match spec.split_once(',') {
        Some((a, b)) => (
            a.parse::<isize>().map_err(|_| format!("Invalid line number '{}'", a))?,
            Some(b.parse::<isize>().map_err(|_| format!("Invalid column number '{}'", b))?),
        ),
        None => (
            spec.parse::<isize>().map_err(|_| format!("Invalid line number '{}'", spec))?,
            None,
        ),
    };
    Ok((Some(l), c, None))
}

fn make_file(path: String, plus: &mut Option<String>) -> Result<FileArg, String> {
    let (line, column, search) = match plus.take() {
        Some(spec) => parse_plus(&spec)?,
        None => (None, None, None),
    };
    Ok(FileArg { path, line, column, search })
}

/// Parse nano-compatible arguments (without argv[0]).
pub fn parse_cli(args: &[String]) -> Result<Cli, String> {
    let mut cli = Cli::default();
    let mut pending_plus: Option<String> = None;
    let mut i = 0usize;
    let mut end_opts = false;

    let add_override = |cli: &mut Cli, name: &str, value: Option<String>| -> Result<(), String> {
        match name {
            "help" => {
                cli.action = CliAction::Help;
                cli.show_help = true;
            }
            "version" => cli.action = CliAction::Version,
            "listsyntaxes" => cli.action = CliAction::ListSyntaxes,
            "ignorercfiles" => cli.ignorercfiles = true,
            "rcfile" => cli.rcfile = Some(PathBuf::from(value.clone().unwrap_or_default())),
            "syntax" => cli.syntax_override = value.clone(),
            "fill" => {
                if value.as_deref().unwrap_or("").parse::<i32>().is_err() {
                    return Err(format!("Invalid fill width '{}'", value.unwrap_or_default()));
                }
                cli.overrides.push(OptionOverride { name: "fill".into(), value, set: true });
            }
            "tabsize" | "guidestripe" => {
                let v = value.as_deref().unwrap_or("");
                if v.parse::<usize>().is_err() {
                    return Err(format!("Invalid number '{}'", v));
                }
                cli.overrides.push(OptionOverride { name: name.into(), value, set: true });
            }
            _ => cli.overrides.push(OptionOverride { name: name.into(), value, set: true }),
        }
        Ok(())
    };

    while i < args.len() {
        let arg = &args[i];
        if !end_opts && arg == "--" {
            end_opts = true;
            i += 1;
            continue;
        }
        if !end_opts && arg == "-" {
            cli.files.push(make_file("-".into(), &mut pending_plus)?);
            i += 1;
            continue;
        }
        if !end_opts && arg.len() > 1 && arg.starts_with('+') {
            pending_plus = Some(arg[1..].to_string());
            i += 1;
            // A +spec can be followed by options, so resolve the file lazily.
            continue;
        }
        if !end_opts && arg.starts_with("--") && arg.len() > 2 {
            let body = &arg[2..];
            let (name, eq_val) = match body.split_once('=') {
                Some((n, v)) => (n, Some(v.to_string())),
                None => (body, None),
            };
            let Some((canon, takes_arg)) = long_opt(name) else {
                return Err(format!("unrecognized option '--{}'", name));
            };
            let value = if takes_arg {
                if let Some(v) = eq_val {
                    Some(v)
                } else {
                    i += 1;
                    if i >= args.len() {
                        return Err(format!("option '--{}' requires an argument", name));
                    }
                    Some(args[i].clone())
                }
            } else {
                if eq_val.is_some() {
                    return Err(format!("option '--{}' doesn't allow an argument", name));
                }
                None
            };
            add_override(&mut cli, canon, value)?;
            i += 1;
            continue;
        }
        if !end_opts && arg.starts_with('-') && arg.len() > 1 {
            let chars: Vec<char> = arg[1..].chars().collect();
            let mut k = 0usize;
            while k < chars.len() {
                let c = chars[k];
                let Some((canon, takes_arg)) = short_opt(c) else {
                    return Err(format!("invalid option -- '{}'", c));
                };
                let value = if takes_arg {
                    let rest: String = chars[k + 1..].iter().collect();
                    k = chars.len();
                    if !rest.is_empty() {
                        Some(rest)
                    } else {
                        i += 1;
                        if i >= args.len() {
                            return Err(format!("option requires an argument -- '{}'", c));
                        }
                        Some(args[i].clone())
                    }
                } else {
                    k += 1;
                    None
                };
                add_override(&mut cli, canon, value)?;
            }
            i += 1;
            continue;
        }
        cli.files.push(make_file(arg.clone(), &mut pending_plus)?);
        i += 1;
    }
    if pending_plus.is_some() {
        return Err("A '+' argument must be followed by a filename".into());
    }
    Ok(cli)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(args: &[&str]) -> Result<Cli, String> {
        parse_cli(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn combined_short_flags() {
        let c = p(&["-lS", "-T4", "file.txt"]).unwrap();
        assert_eq!(c.files[0].path, "file.txt");
        let names: Vec<_> = c.overrides.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(names, vec!["linenumbers", "softwrap", "tabsize"]);
        assert_eq!(c.overrides[2].value.as_deref(), Some("4"));
    }

    #[test]
    fn long_with_equals_and_space() {
        let c = p(&["--tabsize=2", "--fill", "60", "--backup", "a"]).unwrap();
        assert_eq!(c.overrides[0].value.as_deref(), Some("2"));
        assert_eq!(c.overrides[1].value.as_deref(), Some("60"));
        assert_eq!(c.overrides[2].name, "backup");
    }

    #[test]
    fn plus_line_col() {
        let c = p(&["+12,4", "f", "+-2", "g"]).unwrap();
        assert_eq!(c.files[0].line, Some(12));
        assert_eq!(c.files[0].column, Some(4));
        assert_eq!(c.files[1].line, Some(-2));
        assert_eq!(c.files[1].column, None);
    }

    #[test]
    fn plus_search() {
        let c = p(&["+cr/Foo Bar", "f"]).unwrap();
        let s = c.files[0].search.clone().unwrap();
        assert_eq!(s.pattern, "Foo Bar");
        assert!(s.forward);
        assert_eq!(s.case_sensitive, Some(true));
        assert_eq!(s.regex, Some(true));
        let c = p(&["+?tail", "f"]).unwrap();
        assert!(!c.files[0].search.as_ref().unwrap().forward);
        let c = p(&["+C/bar", "f"]).unwrap();
        assert_eq!(c.files[0].search.as_ref().unwrap().case_sensitive, Some(false));
    }

    #[test]
    fn special_files_and_end_of_options() {
        let c = p(&["-", "--", "-l"]).unwrap();
        assert_eq!(c.files[0].path, "-");
        assert_eq!(c.files[1].path, "-l");
    }

    #[test]
    fn help_version_and_errors() {
        assert_eq!(p(&["-h"]).unwrap().action, CliAction::Help);
        assert_eq!(p(&["--version"]).unwrap().action, CliAction::Version);
        assert!(p(&["--bogus"]).is_err());
        assert!(p(&["-T"]).is_err());
        assert!(p(&["+3"]).is_err());
        assert!(p(&["-r", "abc"]).is_err());
        assert!(p(&["+x", "f"]).is_err());
    }

    #[test]
    fn text_matches_nano() {
        assert!(help_text().contains("--smarthome"));
        assert!(version_text().contains("GNU nano, version 9.4"));
    }
}
