//! Syntax matching and highlighting driven by `SyntaxDef` rules.

use regex::Regex;

use crate::config::{ColorRule, SyntaxDef};
use crate::style::Style;

fn posix_to_rust(pattern: &str) -> String {
    // Translate POSIX ERE quirks to Rust regex:
    //  * \< and \> are word boundaries;
    //  * inside a bracket expression POSIX treats backslash literally, while
    //    Rust regex uses it as an escape (so a trailing "\]" would otherwise
    //    swallow the closing bracket).
    let mut out = String::new();
    let chars: Vec<char> = pattern.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && i + 1 < chars.len() && (chars[i + 1] == '<' || chars[i + 1] == '>') {
            out.push_str("\\b");
            i += 2;
            continue;
        }
        if c == '[' {
            out.push('[');
            i += 1;
            if i < chars.len() && chars[i] == '^' {
                out.push('^');
                i += 1;
            }
            if i < chars.len() && chars[i] == ']' {
                out.push_str("\\]");
                i += 1;
            }
            while i < chars.len() && chars[i] != ']' {
                if chars[i] == '[' && i + 1 < chars.len() && chars[i + 1] == ':' {
                    // Copy a POSIX class such as [:alpha:] verbatim.
                    out.push('[');
                    i += 1;
                    while i < chars.len() {
                        out.push(chars[i]);
                        if chars[i] == ':' && i + 1 < chars.len() && chars[i + 1] == ']' {
                            out.push(']');
                            i += 2;
                            break;
                        }
                        i += 1;
                    }
                    continue;
                }
                if chars[i] == '\\' {
                    out.push_str("\\\\");
                } else {
                    out.push(chars[i]);
                }
                i += 1;
            }
            if i < chars.len() && chars[i] == ']' {
                out.push(']');
                i += 1;
            }
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

fn compile_rule(pattern: &str, insensitive: bool) -> Option<Regex> {
    let p = posix_to_rust(pattern);
    let p = if insensitive { format!("(?i){}", p) } else { p };
    Regex::new(&p).ok()
}

/// Choose the syntax for a file: forced name (`-Y`/`--syntax`, or "none"),
/// filename patterns, header patterns, then the `default` syntax.
pub fn match_syntax<'a>(
    syntaxes: &'a [SyntaxDef],
    filename: &str,
    first_line: &str,
    forced: Option<&str>,
) -> Option<&'a SyntaxDef> {
    if let Some(name) = forced {
        if name.eq_ignore_ascii_case("none") {
            return None;
        }
        if let Some(s) = syntaxes.iter().find(|s| s.name == name) {
            return Some(s);
        }
    }
    let base = filename.rsplit('/').next().unwrap_or(filename);
    for s in syntaxes {
        if s.name == "default" {
            continue;
        }
        for f in &s.files {
            if let Ok(re) = Regex::new(f) {
                if re.is_match(filename) || re.is_match(base) {
                    return Some(s);
                }
            }
        }
    }
    for s in syntaxes {
        if s.name == "default" {
            continue;
        }
        for h in &s.headers {
            if let Ok(re) = Regex::new(&posix_to_rust(h)) {
                if re.is_match(first_line) {
                    return Some(s);
                }
            }
        }
    }
    syntaxes.iter().find(|s| s.name == "default")
}

fn char_index_at(s: &str, byte: usize) -> usize {
    s[..byte.min(s.len())].chars().count()
}

/// Highlight a whole document. Returns, for every line, one style per char
/// (default style means "no syntax colour").
pub fn highlight(syntax: Option<&SyntaxDef>, lines: &[String]) -> Vec<Vec<Style>> {
    let Some(syntax) = syntax else {
        return lines.iter().map(|l| vec![Style::new(); l.chars().count()]).collect();
    };
    struct Prepared<'a> {
        rule: &'a ColorRule,
        single: Option<Regex>,
        start: Option<Regex>,
        end: Option<Regex>,
    }
    let mut rules = Vec::new();
    for rule in &syntax.color_rules {
        if rule.is_multiline() {
            let start = compile_rule(rule.start.as_deref().unwrap_or(""), rule.icolor);
            let end = compile_rule(rule.end.as_deref().unwrap_or(""), rule.icolor);
            if start.is_some() {
                rules.push(Prepared { rule, single: None, start, end });
            }
        } else if let Some(re) = compile_rule(&rule.regex, rule.icolor) {
            rules.push(Prepared { rule, single: Some(re), start: None, end: None });
        }
    }
    // Multiline state: for each rule, whether we are inside a start..end span.
    let mut inside = vec![false; rules.len()];
    let mut out = Vec::with_capacity(lines.len());
    for line in lines {
        let nchars = line.chars().count();
        let mut styles = vec![Style::new(); nchars];
        for (ri, prep) in rules.iter().enumerate() {
            if let Some(re) = &prep.single {
                for m in re.find_iter(line) {
                    if m.start() == m.end() {
                        continue;
                    }
                    let a = char_index_at(line, m.start());
                    let b = char_index_at(line, m.end());
                    for st in styles.iter_mut().take(b).skip(a) {
                        *st = st.overlay(prep.rule.style);
                    }
                }
            } else if let Some(start_re) = &prep.start {
                let mut cursor = 0usize;
                loop {
                    let painted: Option<(usize, usize, bool)> = if inside[ri] {
                        if let Some(end_re) = &prep.end {
                            if let Some(m) = end_re.find(&line[cursor..]) {
                                let end_byte = cursor + m.end();
                                inside[ri] = false;
                                Some((cursor, end_byte, false))
                            } else {
                                Some((cursor, line.len(), true))
                            }
                        } else {
                            Some((cursor, line.len(), true))
                        }
                    } else if let Some(m) = start_re.find(&line[cursor..]) {
                        let s_byte = cursor + m.start();
                        let after = cursor + m.end().max(m.start() + 1).min(line.len() - cursor);
                        if let Some(end_re) = &prep.end {
                            if let Some(em) = end_re.find(&line[after..]) {
                                let e_byte = after + em.end();
                                Some((s_byte, e_byte, false))
                            } else {
                                inside[ri] = true;
                                Some((s_byte, line.len(), false))
                            }
                        } else {
                            Some((s_byte, line.len(), false))
                        }
                    } else {
                        None
                    };
                    let Some((a_byte, b_byte, still_open)) = painted else { break };
                    let a = char_index_at(line, a_byte);
                    let b = char_index_at(line, b_byte);
                    for st in styles.iter_mut().take(b).skip(a) {
                        *st = st.overlay(prep.rule.style);
                    }
                    if still_open {
                        break;
                    }
                    cursor = b_byte.max(a_byte + 1);
                    if cursor >= line.len() {
                        break;
                    }
                }
            }
        }
        out.push(styles);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::SyntaxDef;
    use crate::style::Color;
    use crate::settings::parse_syntax_style;

    fn syntax() -> SyntaxDef {
        SyntaxDef {
            name: "t".into(),
            files: vec!["\\.rs$".into()],
            headers: vec!["^#!.*rust".into()],
            comment: Some("//".into()),
            color_rules: vec![
                ColorRule { style: parse_syntax_style("brightcyan").unwrap(), regex: "\\b(fn|let)\\b".into(), start: None, end: None, icolor: false },
                ColorRule { style: parse_syntax_style("brightgreen").unwrap(), regex: "start=\"<!--\"".into(), start: Some("<!--".into()), end: Some("-->".into()), icolor: false },
                ColorRule { style: parse_syntax_style(",green").unwrap(), regex: "[[:space:]]+$".into(), start: None, end: None, icolor: false },
            ],
            ..Default::default()
        }
    }

    #[test]
    fn matches_by_name_header_default() {
        let mut s = syntax();
        s.name = "rust".into();
        let def = SyntaxDef { name: "default".into(), color_rules: vec![], ..Default::default() };
        let list = vec![s, def];
        assert_eq!(match_syntax(&list, "main.rs", "", None).unwrap().name, "rust");
        assert_eq!(match_syntax(&list, "script", "#!/usr/bin/env rust", None).unwrap().name, "rust");
        assert_eq!(match_syntax(&list, "script", "", None).unwrap().name, "default");
        assert!(match_syntax(&list, "main.rs", "", Some("none")).is_none());
    }

    #[test]
    fn single_line_and_trailing_space() {
        let s = syntax();
        let lines = vec!["fn x()   ".to_string()];
        let hl = highlight(Some(&s), &lines);
        assert_eq!(hl[0][0].fg, Some(Color::Ansi(6)));
        assert!(hl[0][0].bold);
        assert_eq!(hl[0][7].bg, Some(Color::Ansi(2)));
        assert_eq!(hl[0][2].bg, None);
    }

    #[test]
    fn multiline_spans_across_lines() {
        let s = syntax();
        let lines = vec!["a <!-- hi".into(), "middle".into(), "end --> b".into(), "plain".into()];
        let hl = highlight(Some(&s), &lines);
        assert_eq!(hl[0][2].fg, Some(Color::Ansi(2)));
        assert_eq!(hl[1][0].fg, Some(Color::Ansi(2)));
        assert_eq!(hl[2][4].fg, Some(Color::Ansi(2)));
        assert_eq!(hl[2][7].fg, None);
        assert_eq!(hl[3][0].fg, None);
    }

    #[test]
    fn posix_bracket_backslash_translation() {
        let p = "'([^'\\]|\\\\.)*'|\"([^\"\\]|\\\\.)*\"";
        let r = posix_to_rust(p);
        let re = Regex::new(&r).unwrap();
        assert!(re.is_match("x = \"hello\""));
        let posix = Regex::new(&posix_to_rust("\\<def\\>")).unwrap();
        assert!(posix.is_match("def x"));
        assert!(!posix.is_match("define"));
    }

    #[test]
    fn invalid_regex_is_ignored() {
        let s = SyntaxDef {
            name: "bad".into(),
            color_rules: vec![ColorRule { style: parse_syntax_style("red").unwrap(), regex: "(".into(), start: None, end: None, icolor: false }],
            ..Default::default()
        };
        let hl = highlight(Some(&s), &["abc".into()]);
        assert_eq!(hl[0][0].fg, None);
    }
}
