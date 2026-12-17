//! Runtime settings shared by the editor, the rc parser and the UI.

use crate::style::{Color, InterfaceColors, Style};

#[derive(Debug, Clone)]
pub struct Settings {
    pub afterends: bool,
    pub allow_insecure_backup: bool,
    pub atblanks: bool,
    pub autoindent: bool,
    pub backup: bool,
    pub backupdir: Option<String>,
    pub boldtext: bool,
    pub bookstyle: bool,
    pub brackets: String,
    pub breaklonglines: bool,
    pub casesensitive: bool,
    pub colonparsing: bool,
    pub constantshow: bool,
    pub cutfromcursor: bool,
    pub emptyline: bool,
    pub fill: i32,
    pub guidestripe: usize,
    pub historylog: bool,
    pub indicator: bool,
    pub jumpyscrolling: bool,
    pub linenumbers: bool,
    pub locking: bool,
    pub magic: bool,
    pub matchbrackets: String,
    pub minibar: bool,
    pub mouse: bool,
    pub multibuffer: bool,
    pub modernbindings: bool,
    pub noconvert: bool,
    pub nohelp: bool,
    pub nonewlines: bool,
    pub operatingdir: Option<String>,
    pub positionlog: bool,
    pub preserve: bool,
    pub quickblank: bool,
    pub quotestr: String,
    pub rawsequences: bool,
    pub rebinddelete: bool,
    pub regexp: bool,
    pub saveonexit: bool,
    pub showcursor: bool,
    pub smarthome: bool,
    pub softwrap: bool,
    pub solosidescroll: bool,
    pub speller: String,
    pub stateflags: bool,
    pub tabsize: usize,
    pub tabstospaces: bool,
    pub trimblanks: bool,
    pub unix: bool,
    pub view: bool,
    pub whitespace: String,
    pub whitespacedisplay: bool,
    pub wordbounds: bool,
    pub wordchars: String,
    pub zap: bool,
    pub zero: bool,
    pub restricted: bool,
    pub no_syntax: bool,
    pub colors: InterfaceColors,
    // Internal flags for command-line-only options.
    pub noread: bool,
    pub syntax_override: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        let speller = std::env::var("SPELL").unwrap_or_else(|_| "spell".to_string());
        Self {
            afterends: false,
            allow_insecure_backup: false,
            atblanks: false,
            autoindent: false,
            backup: false,
            backupdir: None,
            boldtext: false,
            bookstyle: false,
            brackets: "\"')>]}".to_string(),
            breaklonglines: false,
            casesensitive: false,
            colonparsing: false,
            constantshow: false,
            cutfromcursor: false,
            emptyline: false,
            fill: -8,
            guidestripe: 0,
            historylog: false,
            indicator: false,
            jumpyscrolling: false,
            linenumbers: false,
            locking: false,
            magic: false,
            matchbrackets: "(<[{)>]}".to_string(),
            minibar: false,
            mouse: false,
            multibuffer: false,
            modernbindings: false,
            noconvert: false,
            nohelp: false,
            nonewlines: false,
            operatingdir: None,
            positionlog: false,
            preserve: false,
            quickblank: false,
            quotestr: "^([ \t]*([!#%:;>|}]|//))+".to_string(),
            rawsequences: false,
            rebinddelete: false,
            regexp: false,
            saveonexit: false,
            showcursor: false,
            smarthome: false,
            softwrap: false,
            solosidescroll: false,
            speller,
            stateflags: false,
            tabsize: 8,
            tabstospaces: false,
            trimblanks: false,
            unix: false,
            view: false,
            whitespace: "»·".to_string(),
            whitespacedisplay: false,
            wordbounds: false,
            wordchars: String::new(),
            zap: false,
            zero: false,
            restricted: false,
            no_syntax: false,
            colors: InterfaceColors::default(),
            noread: false,
            syntax_override: None,
        }
    }
}

/// Apply a `set <name> [arg]` directive.
pub fn apply_set(s: &mut Settings, name: &str, arg: Option<&str>) -> Result<(), String> {
    let req = |arg: Option<&str>| -> Result<String, String> {
        arg.map(|a| a.to_string())
            .filter(|a| !a.is_empty() || matches!(name, "backupdir" | "operatingdir" | "brackets" | "wordchars"))
            .ok_or_else(|| format!("Option '{}' requires an argument", name))
    };
    let int = |arg: Option<&str>| -> Result<i64, String> {
        req(arg)?.parse::<i64>().map_err(|_| format!("Invalid number for option '{}'", name))
    };
    match name {
        "afterends" => s.afterends = true,
        "allow_insecure_backup" => s.allow_insecure_backup = true,
        "atblanks" => s.atblanks = true,
        "autoindent" => s.autoindent = true,
        "backup" => s.backup = true,
        "backupdir" => s.backupdir = Some(req(arg)?),
        "boldtext" => s.boldtext = true,
        "bookstyle" => s.bookstyle = true,
        "brackets" => s.brackets = req(arg)?,
        "breaklonglines" => s.breaklonglines = true,
        "casesensitive" => s.casesensitive = true,
        "colonparsing" => s.colonparsing = true,
        "constantshow" => s.constantshow = true,
        "cutfromcursor" => s.cutfromcursor = true,
        "emptyline" => s.emptyline = true,
        "fill" => {
            let v = int(arg)?;
            s.fill = v.clamp(i32::MIN as i64, i32::MAX as i64) as i32;
        }
        "guidestripe" => s.guidestripe = int(arg)?.max(0) as usize,
        "historylog" => s.historylog = true,
        "indicator" => s.indicator = true,
        "jumpyscrolling" => s.jumpyscrolling = true,
        "linenumbers" => s.linenumbers = true,
        "locking" => s.locking = true,
        "magic" => s.magic = true,
        "matchbrackets" => s.matchbrackets = req(arg)?,
        "minibar" => s.minibar = true,
        "mouse" => s.mouse = true,
        "multibuffer" | "newbuffer" => s.multibuffer = true,
        "modernbindings" => s.modernbindings = true,
        "noconvert" => s.noconvert = true,
        "nohelp" => s.nohelp = true,
        "nonewlines" => s.nonewlines = true,
        "nowrap" => {
            // Deprecated nano option: hard wrapping is off by default.
            s.breaklonglines = false;
        }
        "operatingdir" => s.operatingdir = Some(req(arg)?),
        "positionlog" => s.positionlog = true,
        "preserve" => s.preserve = true,
        "quickblank" => s.quickblank = true,
        "quotestr" => s.quotestr = req(arg)?,
        "rawsequences" => s.rawsequences = true,
        "rebinddelete" => s.rebinddelete = true,
        "regexp" => s.regexp = true,
        "saveonexit" => s.saveonexit = true,
        "showcursor" => s.showcursor = true,
        "smarthome" => s.smarthome = true,
        "softwrap" => s.softwrap = true,
        "solosidescroll" => s.solosidescroll = true,
        "speller" => s.speller = req(arg)?,
        "stateflags" => s.stateflags = true,
        "tabsize" => s.tabsize = int(arg)?.clamp(1, 1000) as usize,
        "tabstospaces" => s.tabstospaces = true,
        "trimblanks" => s.trimblanks = true,
        "unix" => s.unix = true,
        "view" => s.view = true,
        "whitespace" => s.whitespace = req(arg)?,
        "whitespacedisplay" => s.whitespacedisplay = true,
        "wordbounds" => s.wordbounds = true,
        "wordchars" => s.wordchars = req(arg)?,
        "zap" => s.zap = true,
        "zero" => s.zero = true,
        "restricted" => s.restricted = true,
        "punct" => {}
        "titlecolor" => s.colors.title = parse_interface_style(&req(arg)?)?,
        "numbercolor" => s.colors.number = parse_interface_style(&req(arg)?)?,
        "stripecolor" => s.colors.stripe = parse_interface_style(&req(arg)?)?,
        "scrollercolor" => s.colors.scroller = parse_interface_style(&req(arg)?)?,
        "selectedcolor" => s.colors.selected = parse_interface_style(&req(arg)?)?,
        "spotlightcolor" => s.colors.spotlight = parse_interface_style(&req(arg)?)?,
        "minicolor" => s.colors.mini = Some(parse_interface_style(&req(arg)?)?),
        "promptcolor" => s.colors.prompt = Some(parse_interface_style(&req(arg)?)?),
        "statuscolor" => s.colors.status = parse_interface_style(&req(arg)?)?,
        "errorcolor" => s.colors.error = parse_interface_style(&req(arg)?)?,
        "arrowcolor" => s.colors.arrow = parse_interface_style(&req(arg)?)?,
        "keycolor" => s.colors.key = parse_interface_style(&req(arg)?)?,
        "functioncolor" => s.colors.function = parse_interface_style(&req(arg)?)?,
        // Command-line-only switches accepted for completeness.
        "noread" => s.noread = true,
        _ => return Err(format!("Unknown option '{}'", name)),
    }
    Ok(())
}

/// Apply an `unset <name>` directive.
pub fn apply_unset(s: &mut Settings, name: &str) -> Result<(), String> {
    match name {
        "afterends" => s.afterends = false,
        "allow_insecure_backup" => s.allow_insecure_backup = false,
        "atblanks" => s.atblanks = false,
        "autoindent" => s.autoindent = false,
        "backup" => s.backup = false,
        "boldtext" => s.boldtext = false,
        "bookstyle" => s.bookstyle = false,
        "breaklonglines" => s.breaklonglines = false,
        "casesensitive" => s.casesensitive = false,
        "colonparsing" => s.colonparsing = false,
        "constantshow" => s.constantshow = false,
        "cutfromcursor" => s.cutfromcursor = false,
        "emptyline" => s.emptyline = false,
        "historylog" => s.historylog = false,
        "indicator" => s.indicator = false,
        "jumpyscrolling" => s.jumpyscrolling = false,
        "linenumbers" => s.linenumbers = false,
        "locking" => s.locking = false,
        "magic" => s.magic = false,
        "minibar" => s.minibar = false,
        "mouse" => s.mouse = false,
        "multibuffer" | "newbuffer" => s.multibuffer = false,
        "modernbindings" => s.modernbindings = false,
        "noconvert" => s.noconvert = false,
        "nohelp" => s.nohelp = false,
        "nonewlines" => s.nonewlines = false,
        "nowrap" => s.breaklonglines = false,
        "positionlog" => s.positionlog = false,
        "preserve" => s.preserve = false,
        "quickblank" => s.quickblank = false,
        "rawsequences" => s.rawsequences = false,
        "rebinddelete" => s.rebinddelete = false,
        "regexp" => s.regexp = false,
        "saveonexit" => s.saveonexit = false,
        "showcursor" => s.showcursor = false,
        "smarthome" => s.smarthome = false,
        "softwrap" => s.softwrap = false,
        "solosidescroll" => s.solosidescroll = false,
        "stateflags" => s.stateflags = false,
        "tabstospaces" => s.tabstospaces = false,
        "trimblanks" => s.trimblanks = false,
        "unix" => s.unix = false,
        "view" => s.view = false,
        "whitespacedisplay" => s.whitespacedisplay = false,
        "wordbounds" => s.wordbounds = false,
        "zap" => s.zap = false,
        "zero" => s.zero = false,
        "restricted" => s.restricted = false,
        "noread" => s.noread = false,
        _ => return Err(format!("Cannot unset option '{}'", name)),
    }
    Ok(())
}

pub(crate) const HUES: [&str; 34] = [
    "red", "green", "blue", "yellow", "cyan", "magenta", "white", "black", "normal", "pink",
    "purple", "mauve", "lagoon", "mint", "lime", "peach", "orange", "latte", "rosy", "beet",
    "plum", "sea", "sky", "slate", "teal", "sage", "brown", "ocher", "sand", "tawny", "brick",
    "crimson", "grey", "gray",
];
pub(crate) const INDICES: [u8; 34] = [
    1, 2, 4, 3, 6, 5, 7, 0, 0, 204, 163, 134, 38, 48, 148, 215, 208, 137, 175, 127, 98, 32, 111,
    66, 35, 107, 100, 142, 186, 136, 166, 161, 8, 8,
];

fn color_index(name: &str) -> Result<(u8, bool, bool), String> {
    let (vivid, thick, base) = if let Some(rest) = name.strip_prefix("bright") {
        if rest.is_empty() {
            return Err(format!("Color \"{}\" not understood", name));
        }
        (true, true, rest)
    } else if let Some(rest) = name.strip_prefix("light") {
        if rest.is_empty() {
            return Err(format!("Color \"{}\" not understood", name));
        }
        (true, false, rest)
    } else {
        (false, false, name)
    };
    if let Some(hex) = base.strip_prefix('#') {
        if hex.len() == 3 && hex.chars().all(|c| c.is_ascii_hexdigit()) && !vivid {
            let level: [u8; 16] = [0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5];
            let gray: [u8; 14] = [1, 2, 3, 4, 5, 6, 7, 9, 11, 13, 15, 18, 21, 23];
            let r = u8::from_str_radix(&hex[0..1], 16).unwrap_or(0) as usize;
            let g = u8::from_str_radix(&hex[1..2], 16).unwrap_or(0) as usize;
            let b = u8::from_str_radix(&hex[2..3], 16).unwrap_or(0) as usize;
            if r == g && g == b && r > 0 && r < 15 {
                return Ok((232 + gray[r - 1], false, false));
            }
            return Ok((16 + 36 * level[r] + 6 * level[g] + level[b], false, false));
        }
        return Err(format!("Color \"{}\" not understood", name));
    }
    let Some(pos) = HUES.iter().position(|h| *h == base) else {
        return Err(format!("Color \"{}\" not understood", name));
    };
    if pos > 8 && vivid {
        return Err(format!("Color '{}' takes no prefix", name));
    }
    let idx = INDICES[pos];
    Ok((idx, vivid, thick))
}

/// Parse a syntax colour spec: `fg[,bg]` with `bright*`/`light*` prefixes.
pub fn parse_syntax_style(spec: &str) -> Result<Style, String> {
    let mut style = Style::new();
    let mut parts: Vec<&str> = spec.split(',').collect();
    // Nano allows leading attribute names ("bold", "italic") before the colours.
    loop {
        match parts.first().copied() {
            Some("bold") => { style.bold = true; parts.remove(0); }
            Some("italic") => { style.italic = true; parts.remove(0); }
            _ => break,
        }
    }
    let fg_name = parts.first().copied().unwrap_or("");
    let bg_name = parts.get(1).copied().unwrap_or("");
    for (idx, name) in [fg_name, bg_name].into_iter().enumerate() {
        if name.is_empty() || name == "normal" {
            continue;
        }
        let (base, vivid, thick) = color_index(name)?;
        let col = if vivid {
            if idx == 0 {
                if thick {
                    style.bold = true;
                    base
                } else if base < 8 {
                    base + 8
                } else {
                    base
                }
            } else if base < 8 {
                base + 8
            } else {
                base
            }
        } else {
            base
        };
        if idx == 0 {
            style.fg = Some(Color::Ansi(col));
        } else {
            style.bg = Some(Color::Ansi(col));
        }
    }
    Ok(style)
}

/// Parse an interface colour spec: `[bold,][italic,]fg[,bg]`.
pub fn parse_interface_style(spec: &str) -> Result<Style, String> {
    let mut style = Style::new();
    let mut parts: Vec<&str> = spec.split(',').collect();
    if parts.first() == Some(&"bold") {
        style.bold = true;
        parts.remove(0);
    }
    if parts.first() == Some(&"italic") {
        style.italic = true;
        parts.remove(0);
    }
    let fg_name = parts.first().copied().unwrap_or("");
    let bg_name = parts.get(1).copied().unwrap_or("");
    if !fg_name.is_empty() && fg_name != "normal" {
        let (base, vivid, thick) = color_index(fg_name)?;
        if vivid && thick {
            style.bold = true;
            style.fg = Some(Color::Ansi(base));
        } else if vivid && base < 8 {
            style.fg = Some(Color::Ansi(base + 8));
        } else {
            style.fg = Some(Color::Ansi(base));
        }
    }
    if !bg_name.is_empty() && bg_name != "normal" {
        let (base, vivid, _thick) = color_index(bg_name)?;
        let col = if vivid && base < 8 { base + 8 } else { base };
        style.bg = Some(Color::Ansi(col));
    }
    Ok(style)
}

/// Convert default reverse-video chrome to bold when `set boldtext` is active,
/// leaving any explicitly configured colours alone.
pub fn finalize(s: &mut Settings) {
    if s.modernbindings {
        s.preserve = false;
    }
    if s.zero {
        s.nohelp = true;
    }
    if s.boldtext {
        let reverse = Style::new().reverse();
        let bold = Style::new().bold();
        for st in [
            &mut s.colors.title,
            &mut s.colors.number,
            &mut s.colors.arrow,
            &mut s.colors.scroller,
            &mut s.colors.selected,
            &mut s.colors.status,
            &mut s.colors.key,
            &mut s.colors.function,
        ] {
            if *st == reverse {
                *st = bold;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_nano() {
        let s = Settings::default();
        assert_eq!(s.fill, -8);
        assert_eq!(s.tabsize, 8);
        assert_eq!(s.brackets, "\"')>]}");
        assert_eq!(s.matchbrackets, "(<[{)>]}");
        assert_eq!(s.whitespace, "»·");
        assert!(!s.softwrap);
    }

    #[test]
    fn set_and_unset() {
        let mut s = Settings::default();
        apply_set(&mut s, "linenumbers", None).unwrap();
        apply_set(&mut s, "tabsize", Some("4")).unwrap();
        apply_set(&mut s, "guidestripe", Some("80")).unwrap();
        apply_set(&mut s, "tabstospaces", None).unwrap();
        assert!(s.linenumbers && s.tabstospaces);
        assert_eq!(s.tabsize, 4);
        assert_eq!(s.guidestripe, 80);
        apply_unset(&mut s, "linenumbers").unwrap();
        assert!(!s.linenumbers);
        assert!(apply_set(&mut s, "nope", None).is_err());
        assert!(apply_unset(&mut s, "tabsize").is_err());
    }

    #[test]
    fn syntax_colors() {
        let st = parse_syntax_style("brightblue").unwrap();
        assert_eq!(st.fg, Some(Color::Ansi(4)));
        assert!(st.bold);
        let st = parse_syntax_style("lightblue").unwrap();
        assert_eq!(st.fg, Some(Color::Ansi(12)));
        assert!(!st.bold);
        let st = parse_syntax_style(",green").unwrap();
        assert_eq!(st.fg, None);
        assert_eq!(st.bg, Some(Color::Ansi(2)));
        let st = parse_syntax_style("brightwhite,yellow").unwrap();
        assert_eq!(st.fg, Some(Color::Ansi(7)));
        assert_eq!(st.bg, Some(Color::Ansi(3)));
        assert!(st.bold);
        assert!(parse_syntax_style("nosuchcolor").is_err());
        let st = parse_syntax_style("italic,lime").unwrap();
        assert!(st.italic);
        assert_eq!(st.fg, Some(Color::Ansi(148)));
        let st = parse_syntax_style("bold,white,blue").unwrap();
        assert!(st.bold);
        assert_eq!((st.fg, st.bg), (Some(Color::Ansi(7)), Some(Color::Ansi(4))));
    }

    #[test]
    fn interface_colors() {
        let st = parse_interface_style("bold,white,blue").unwrap();
        assert!(st.bold);
        assert_eq!(st.fg, Some(Color::Ansi(7)));
        assert_eq!(st.bg, Some(Color::Ansi(4)));
        let st = parse_interface_style("lightwhite,grey").unwrap();
        assert!(!st.bold);
        assert_eq!(st.fg, Some(Color::Ansi(15)));
        assert_eq!(st.bg, Some(Color::Ansi(8)));
        let st = parse_interface_style("normal").unwrap();
        assert_eq!(st, Style::new());
        assert!(parse_interface_style("wat").is_err());
    }

    #[test]
    fn numeric_color_palette() {
        assert_eq!(parse_syntax_style("orange").unwrap().fg, Some(Color::Ansi(208)));
        assert_eq!(parse_syntax_style("lightorange").is_err(), true);
        assert_eq!(parse_syntax_style("#f00").unwrap().fg.is_some(), true);
    }

    #[test]
    fn boldtext_finalization() {
        let mut s = Settings::default();
        s.boldtext = true;
        s.colors.status = parse_interface_style("bold,white,green").unwrap();
        finalize(&mut s);
        assert!(s.colors.title.bold && !s.colors.title.reverse);
        assert_eq!(s.colors.status.bg, Some(Color::Ansi(2)));
    }
}
