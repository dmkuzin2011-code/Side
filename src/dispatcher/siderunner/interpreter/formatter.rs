//! Source formatter for `.side` files (`side fmt`).
//!
//! The formatter works on tokens rather than the AST so comments and string
//! literals survive untouched. It normalizes indentation (blocks expand to
//! separate lines), spacing around operators, brackets and commas, blank lines
//! and the `$` variable sigil according to [`FormatOptions`].

use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormatOptions {
    /// Write variables with a `$` sigil in expressions (`true`) or as plain identifiers (`false`).
    pub dollar: bool,
    /// Spaces per indentation level.
    pub indent: usize,
}

impl Default for FormatOptions {
    fn default() -> Self {
        Self {
            dollar: true,
            indent: 4,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Tok {
    Word(String),
    Str(String),
    CmdSub(String),
    Comment(String),
    Punct(char),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Line {
    Blank,
    Directive(String),
    Tokens(Vec<Tok>),
    Raw(String),
}

fn is_ident(text: &str) -> bool {
    let mut chars = text.chars();
    match chars.next() {
        Some(c) if c.is_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_alphanumeric() || c == '_')
}

fn is_keyword(word: &str) -> bool {
    matches!(
        word,
        "set"
            | "fn"
            | "struct"
            | "go"
            | "if"
            | "elif"
            | "else"
            | "while"
            | "for"
            | "switch"
            | "case"
            | "match"
            | "extern"
            | "try"
            | "catch"
            | "return"
            | "break"
            | "continue"
            | "exit"
            | "in"
    )
}

fn is_cond_keyword(word: &str) -> bool {
    matches!(word, "if" | "elif" | "while" | "for" | "match" | "switch")
}

fn is_op(word: &str) -> bool {
    matches!(
        word,
        "=" | "=="
            | "!="
            | "<"
            | "<="
            | ">"
            | ">="
            | "+"
            | "-"
            | "*"
            | "/"
            | "%"
            | "&&"
            | "||"
            | "!"
            | "->"
            | ".."
    )
}

fn is_reserved_name(word: &str) -> bool {
    is_keyword(word)
        || is_op(word)
        || matches!(
            word,
            "print"
                | "input"
                | "len"
                | "str"
                | "chr"
                | "ord"
                | "int"
                | "try_int"
                | "float"
                | "try_float"
                | "bool"
                | "typeof"
                | "File"
                | "Buffer"
                | "exists"
                | "env"
                | "env_or"
                | "spawn"
                | "Vec"
                | "Ok"
                | "Err"
                | "Some"
                | "None"
                | "true"
                | "false"
                | "regex_match"
                | "regex_find"
                | "regex_find_all"
                | "regex_replace"
        )
}

fn is_include_line(trimmed: &str) -> bool {
    match trimmed.strip_prefix("#include") {
        Some(rest) => rest.is_empty() || rest.starts_with(char::is_whitespace),
        None => false,
    }
}

fn tokenize_line(line: &str) -> (Vec<Tok>, bool) {
    let chars: Vec<char> = line.chars().collect();
    let mut toks = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == ' ' || c == '\t' || c == '\r' {
            i += 1;
            continue;
        }
        if c == '#' {
            toks.push(Tok::Comment(chars[i..].iter().collect()));
            break;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            toks.push(Tok::Comment(chars[i..].iter().collect()));
            break;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            let close = (i + 2..chars.len()).find(|&p| chars[p] == '*' && chars.get(p + 1) == Some(&'/'));
            match close {
                Some(close) => {
                    toks.push(Tok::Comment(chars[i..close + 2].iter().collect()));
                    i = close + 2;
                    continue;
                }
                None => {
                    toks.push(Tok::Comment(chars[i..].iter().collect()));
                    return (toks, true);
                }
            }
        }
        if matches!(c, '(' | ')' | '[' | ']' | '{' | '}' | ',' | ';') {
            toks.push(Tok::Punct(c));
            i += 1;
            continue;
        }
        if matches!(c, 'f' | 'F') && matches!(chars.get(i + 1), Some('"') | Some('\'')) {
            let start = i;
            i = skip_fstring(&chars, i);
            toks.push(Tok::Str(chars[start..i].iter().collect()));
            continue;
        }
        if c == '"' || c == '\'' {
            let start = i;
            i = skip_quoted(&chars, i);
            toks.push(Tok::Str(chars[start..i].iter().collect()));
            continue;
        }
        if c == '$' && i + 1 < chars.len() && chars[i + 1] == '(' {
            let start = i;
            i = skip_cmd_sub(&chars, i);
            toks.push(Tok::CmdSub(chars[start..i].iter().collect()));
            continue;
        }
        let start = i;
        while i < chars.len() {
            let ch = chars[i];
            if ch == ' ' || ch == '\t' || ch == '\r' {
                break;
            }
            if matches!(ch, '(' | ')' | '[' | ']' | '{' | '}' | ',' | ';') {
                break;
            }
            if ch == '"' || ch == '\'' {
                i = skip_quoted(&chars, i);
                continue;
            }
            if matches!(ch, 'f' | 'F') && matches!(chars.get(i + 1), Some('"') | Some('\'')) {
                i = skip_fstring(&chars, i);
                continue;
            }
            if ch == '$' && i + 1 < chars.len() && chars[i + 1] == '(' {
                i = skip_cmd_sub(&chars, i);
                continue;
            }
            i += 1;
        }
        toks.push(Tok::Word(chars[start..i].iter().collect()));
    }
    (toks, false)
}

fn skip_quoted(chars: &[char], start: usize) -> usize {
    let quote = chars[start];
    let mut i = start + 1;
    while i < chars.len() {
        if quote == '"' && chars[i] == '\\' {
            i += 2;
            continue;
        }
        if chars[i] == quote {
            return i + 1;
        }
        i += 1;
    }
    chars.len()
}

fn skip_fstring(chars: &[char], start: usize) -> usize {
    let quote = chars[start + 1];
    let mut i = start + 2;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '\\' {
            i += 2;
            continue;
        }
        if ch == quote {
            return i + 1;
        }
        if ch == '{' {
            if chars.get(i + 1) == Some(&'{') {
                i += 2;
                continue;
            }
            let mut depth = 1usize;
            i += 1;
            while i < chars.len() && depth > 0 {
                match chars[i] {
                    '{' => {
                        depth += 1;
                        i += 1;
                    }
                    '}' => {
                        depth -= 1;
                        i += 1;
                    }
                    '"' | '\'' => i = skip_quoted(chars, i),
                    _ => i += 1,
                }
            }
            continue;
        }
        if ch == '}' && chars.get(i + 1) == Some(&'}') {
            i += 2;
            continue;
        }
        i += 1;
    }
    chars.len()
}

fn skip_cmd_sub(chars: &[char], start: usize) -> usize {
    let mut i = start + 2;
    let mut depth = 1usize;
    while i < chars.len() && depth > 0 {
        match chars[i] {
            '(' => {
                depth += 1;
                i += 1;
            }
            ')' => {
                depth -= 1;
                i += 1;
            }
            '"' | '\'' => {
                i = skip_quoted(chars, i);
            }
            _ => i += 1,
        }
    }
    i
}

/// Splits a word into literal text and `$name` / `${name}` variable parts.
fn split_word_parts(word: &str) -> Vec<(bool, String)> {
    let chars: Vec<char> = word.chars().collect();
    let mut parts = Vec::new();
    let mut text = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '$' {
            let mut end = i + 1;
            let name = if end < chars.len() && chars[end] == '{' {
                let close = chars[end + 1..].iter().position(|&c| c == '}');
                match close {
                    Some(offset) => {
                        let name: String = chars[end + 1..end + 1 + offset].iter().collect();
                        end = end + 1 + offset + 1;
                        Some(name)
                    }
                    None => None,
                }
            } else {
                while end < chars.len() && (chars[end].is_alphanumeric() || chars[end] == '_') {
                    end += 1;
                }
                if end > i + 1 {
                    Some(chars[i + 1..end].iter().collect())
                } else {
                    None
                }
            };
            if let Some(name) = name {
                if !text.is_empty() {
                    parts.push((false, std::mem::take(&mut text)));
                }
                parts.push((true, name));
                i = end;
                continue;
            }
        }
        text.push(chars[i]);
        i += 1;
    }
    if !text.is_empty() {
        parts.push((false, text));
    }
    parts
}

fn word_vars(word: &str) -> Vec<String> {
    split_word_parts(word)
        .into_iter()
        .filter(|(is_var, _)| *is_var)
        .map(|(_, name)| name)
        .collect()
}

fn collect_known(lines: &[Line]) -> HashSet<String> {
    let mut known: HashSet<String> = ["args", "status"]
        .iter()
        .map(|name| name.to_string())
        .collect();
    for line in lines {
        let Line::Tokens(toks) = line else { continue };
        for i in 0..toks.len() {
            let Tok::Word(word) = &toks[i] else { continue };
            for name in word_vars(word) {
                known.insert(name);
            }
            if word == "set"
                && let Some(Tok::Word(next)) = toks.get(i + 1)
            {
                let base = next.split(':').next().unwrap_or(next);
                if is_ident(base) {
                    known.insert(base.to_string());
                }
            }
            if word == "fn" {
                let mut j = i + 2;
                if let Some(Tok::Punct('[')) = toks.get(j) {
                    j += 1;
                    while j < toks.len() {
                        match &toks[j] {
                            Tok::Punct(']') => break,
                            Tok::Word(param) => {
                                let base = param.split(':').next().unwrap_or(param);
                                if is_ident(base) {
                                    known.insert(base.to_string());
                                }
                            }
                            _ => {}
                        }
                        j += 1;
                    }
                }
            }
            if word == "case"
                && let Some(Tok::Word(ctor)) = toks.get(i + 1)
                && matches!(ctor.as_str(), "Ok" | "Err" | "Some")
                && matches!(toks.get(i + 2), Some(Tok::Punct('(')))
                && let Some(Tok::Word(name)) = toks.get(i + 3)
            {
                let base = name.strip_prefix('$').unwrap_or(name);
                if is_ident(base) {
                    known.insert(base.to_string());
                }
            }
        }
    }
    known
}

fn parse_lines(source: &str) -> Vec<Line> {
    let mut in_block_comment = false;
    source
        .split('\n')
        .map(|raw| {
            let line = raw.strip_suffix('\r').unwrap_or(raw);
            if in_block_comment {
                if line.contains("*/") {
                    in_block_comment = false;
                }
                return Line::Raw(line.trim_end().to_string());
            }
            let trimmed = line.trim();
            if trimmed.is_empty() {
                return Line::Blank;
            }
            if is_include_line(trimmed) {
                return Line::Directive(trimmed.to_string());
            }
            let (toks, open) = tokenize_line(line);
            if open {
                in_block_comment = true;
                return Line::Raw(line.trim_end().to_string());
            }
            Line::Tokens(toks)
        })
        .collect()
}

fn split_segments(tokens: Vec<Tok>) -> Vec<Vec<Tok>> {
    let mut segments: Vec<Vec<Tok>> = Vec::new();
    let mut current: Vec<Tok> = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        match &tokens[i] {
            Tok::Punct('{') => {
                current.push(tokens[i].clone());
                let rest = &tokens[i + 1..];
                if rest.is_empty() || rest.iter().all(|tok| matches!(tok, Tok::Comment(_))) {
                    current.extend(rest.iter().cloned());
                    segments.push(std::mem::take(&mut current));
                    break;
                }
                segments.push(std::mem::take(&mut current));
                i += 1;
            }
            Tok::Punct('}') => {
                if !current.is_empty() {
                    segments.push(std::mem::take(&mut current));
                }
                current.push(tokens[i].clone());
                i += 1;
                let continues = matches!(
                    tokens.get(i),
                    Some(Tok::Word(word)) if word == "else" || word == "elif" || word == "catch"
                );
                if !continues {
                    segments.push(std::mem::take(&mut current));
                }
            }
            _ => {
                current.push(tokens[i].clone());
                i += 1;
            }
        }
    }
    if !current.is_empty() {
        segments.push(current);
    }
    segments
}

fn is_command_segment(segment: &[Tok]) -> bool {
    match segment.first() {
        Some(Tok::Word(word)) => {
            if is_keyword(word) {
                return false;
            }
            if word.starts_with('$') {
                return !matches!(
                    segment.get(1),
                    Some(Tok::Punct('(')) | Some(Tok::Punct('['))
                );
            }
            !matches!(
                segment.get(1),
                Some(Tok::Punct('(')) | Some(Tok::Punct('['))
            )
        }
        _ => false,
    }
}

fn render_command(tokens: &[Tok]) -> String {
    let mut out = String::new();
    let mut prev_was_semi = false;
    for tok in tokens {
        match tok {
            Tok::Punct(';') => {
                out.push(';');
                prev_was_semi = true;
            }
            Tok::Punct(',') => {
                out.push(',');
                prev_was_semi = false;
            }
            Tok::Punct(c @ ('(' | ')' | '[' | ']')) => {
                out.push(*c);
                prev_was_semi = false;
            }
            Tok::Punct(c) => {
                if !out.is_empty() && !prev_was_semi {
                    out.push(' ');
                }
                out.push(*c);
                prev_was_semi = false;
            }
            Tok::Comment(text) => {
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push_str(text.trim_end());
                prev_was_semi = false;
            }
            Tok::Word(word) => {
                if !out.is_empty() && !out.ends_with(['[', '(', '.']) {
                    out.push(' ');
                }
                out.push_str(word);
                prev_was_semi = false;
            }
            Tok::Str(text) | Tok::CmdSub(text) => {
                if !out.is_empty() && !out.ends_with(['[', '(', '.']) {
                    out.push(' ');
                }
                out.push_str(text);
                prev_was_semi = false;
            }
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Prev {
    Start,
    LParen,
    LBracketCompact,
    LBracketSpaced,
    LBraceInline,
    RParen,
    RBracket,
    RBrace,
    Comma,
    Semi,
    Op,
    Word,
    Keyword,
    Str,
    CmdSub,
    Colon,
    Comment,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BracketKind {
    Paren,
    Compact,
    Spaced,
    FnParams,
}

fn default_space(prev: Prev) -> bool {
    !matches!(
        prev,
        Prev::Start | Prev::LParen | Prev::LBracketCompact | Prev::Comment
    )
}

fn normalize_word(
    word: &str,
    dollar: bool,
    known: &HashSet<String>,
    next_is_lparen: bool,
) -> String {
    if word.starts_with('.') || word.contains("::") {
        return word.to_string();
    }
    if !word.contains('$') {
        if !dollar {
            return word.to_string();
        }
        let base = word.split('.').next().unwrap_or(word);
        if is_ident(base)
            && known.contains(base)
            && !is_reserved_name(base)
            && !(next_is_lparen && base == word)
        {
            return format!("${word}");
        }
        return word.to_string();
    }
    let parts = split_word_parts(word);
    if !dollar {
        let plain = match parts.as_slice() {
            [(true, name)] => Some(name.clone()),
            [(true, name), (false, tail)] if tail.starts_with('.') => Some(format!("{name}{tail}")),
            _ => None,
        };
        return match plain {
            Some(text) => text,
            None => word.to_string(),
        };
    }
    let mut out = String::new();
    for (idx, (is_var, text)) in parts.iter().enumerate() {
        if !*is_var {
            out.push_str(text);
            continue;
        }
        let next_text = parts
            .get(idx + 1)
            .filter(|(is_var, _)| !*is_var)
            .map(|(_, text)| text.as_str())
            .unwrap_or("");
        let next_starts_ident = next_text
            .chars()
            .next()
            .is_some_and(|c| c.is_alphanumeric() || c == '_');
        if next_starts_ident {
            out.push_str(&format!("${{{text}}}"));
        } else {
            out.push('$');
            out.push_str(text);
        }
    }
    out
}

fn render_expression(tokens: &[Tok], dollar: bool, known: &HashSet<String>) -> String {
    let mut out = String::new();
    let mut prev = Prev::Start;
    let mut prev_word: Option<String> = None;
    let mut brackets: Vec<BracketKind> = Vec::new();
    let mut braces: Vec<bool> = Vec::new();
    let mut fn_name_pending = false;
    let mut fn_params_next = false;
    let mut stmt_is_case = false;

    let push_space = |out: &mut String, space: bool| {
        if space && !out.is_empty() && !out.ends_with(' ') {
            out.push(' ');
        }
    };

    for (i, tok) in tokens.iter().enumerate() {
        let next = tokens.get(i + 1);
        match tok {
            Tok::Comment(text) => {
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push_str(text.trim_end());
                prev = Prev::Comment;
            }
            Tok::Punct(',') => {
                out.push(',');
                prev = Prev::Comma;
            }
            Tok::Punct(';') => {
                out.push(';');
                prev = Prev::Semi;
            }
            Tok::Punct('(') => {
                let space = match prev {
                    Prev::Word | Prev::RParen | Prev::RBracket => false,
                    Prev::Keyword => true,
                    other => default_space(other),
                };
                push_space(&mut out, space);
                out.push('(');
                brackets.push(BracketKind::Paren);
                prev = Prev::LParen;
            }
            Tok::Punct(')') => {
                out.push(')');
                brackets.pop();
                prev = Prev::RParen;
            }
            Tok::Punct('[') => {
                let cond = matches!(prev_word.as_deref(), Some(word) if is_cond_keyword(word));
                let kind = if fn_params_next {
                    BracketKind::FnParams
                } else if cond {
                    BracketKind::Spaced
                } else {
                    BracketKind::Compact
                };
                fn_params_next = false;
                let space = match kind {
                    BracketKind::FnParams | BracketKind::Spaced => true,
                    BracketKind::Compact => !matches!(
                        prev,
                        Prev::Word | Prev::RParen | Prev::RBracket | Prev::LParen | Prev::Start
                    ),
                    BracketKind::Paren => false,
                };
                push_space(&mut out, space);
                out.push('[');
                brackets.push(kind);
                prev = match kind {
                    BracketKind::Spaced => Prev::LBracketSpaced,
                    _ => Prev::LBracketCompact,
                };
            }
            Tok::Punct(']') => {
                let kind = brackets.pop().unwrap_or(BracketKind::Compact);
                if matches!(kind, BracketKind::Spaced) && !out.is_empty() {
                    out.push(' ');
                }
                out.push(']');
                prev = Prev::RBracket;
            }
            Tok::Punct('{') => {
                let inline = tokens[i + 1..]
                    .iter()
                    .any(|tok| !matches!(tok, Tok::Comment(_)));
                let space = !matches!(prev, Prev::Start | Prev::LParen | Prev::LBracketCompact);
                push_space(&mut out, space);
                out.push('{');
                braces.push(inline);
                prev = Prev::LBraceInline;
            }
            Tok::Punct('}') => {
                let inline = braces.pop().unwrap_or(false);
                if inline && !out.is_empty() {
                    out.push(' ');
                }
                out.push('}');
                prev = Prev::RBrace;
            }
            Tok::Punct(_) => {}
            Tok::Str(text) | Tok::CmdSub(text) => {
                push_space(&mut out, default_space(prev));
                out.push_str(text);
                prev = if matches!(tok, Tok::Str(_)) {
                    Prev::Str
                } else {
                    Prev::CmdSub
                };
                fn_params_next = false;
            }
            Tok::Word(word) => {
                if let Some(rest) = word.strip_prefix("->").filter(|rest| !rest.is_empty()) {
                    let space = !matches!(
                        prev,
                        Prev::Start | Prev::LParen | Prev::LBracketCompact
                    );
                    push_space(&mut out, space);
                    out.push_str("-> ");
                    out.push_str(rest);
                    prev = Prev::Word;
                    prev_word = Some(word.clone());
                    fn_params_next = false;
                    continue;
                }
                if is_op(word) {
                    let space = !matches!(
                        prev,
                        Prev::Start | Prev::LParen | Prev::LBracketCompact
                    );
                    push_space(&mut out, space);
                    out.push_str(word);
                    prev = Prev::Op;
                    prev_word = Some(word.clone());
                    fn_params_next = false;
                    continue;
                }
                if word == ":" {
                    out.push(':');
                    prev = Prev::Colon;
                    prev_word = Some(word.clone());
                    continue;
                }
                let in_fn_params = brackets.last() == Some(&BracketKind::FnParams);
                let after_set = prev_word.as_deref() == Some("set") && prev == Prev::Keyword;
                let after_fn = prev_word.as_deref() == Some("fn") && prev == Prev::Keyword;
                let case_pattern = stmt_is_case
                    && prev == Prev::LParen
                    && matches!(prev_word.as_deref(), Some("Ok" | "Err" | "Some"));
                let decl = in_fn_params || after_set || after_fn || case_pattern;

                let next_is_lparen = matches!(next, Some(Tok::Punct('(')));
                let text = if decl {
                    word.clone()
                } else {
                    normalize_word(word, dollar, known, next_is_lparen)
                };

                let space = if word.starts_with('.') {
                    false
                } else {
                    default_space(prev)
                };
                push_space(&mut out, space);
                out.push_str(&text);

                let keyword = is_keyword(word);
                prev = if keyword { Prev::Keyword } else { Prev::Word };
                prev_word = Some(word.clone());
                if word == "fn" {
                    fn_name_pending = true;
                    fn_params_next = false;
                } else if fn_name_pending {
                    fn_name_pending = false;
                    fn_params_next = true;
                } else if word == "catch" {
                    fn_params_next = true;
                } else {
                    fn_params_next = false;
                }
                if word == "case" {
                    stmt_is_case = true;
                }
            }
        }
    }
    out
}

fn count_tokens(tokens: &[Tok], pred: impl Fn(&Tok) -> bool) -> i32 {
    tokens.iter().filter(|tok| pred(tok)).count() as i32
}

fn leading_count(tokens: &[Tok], pred: impl Fn(&Tok) -> bool) -> usize {
    tokens.iter().take_while(|tok| pred(tok)).count()
}

pub fn format_source(source: &str, options: &FormatOptions) -> String {
    let newline = if source.contains("\r\n") { "\r\n" } else { "\n" };
    let lines = parse_lines(source);
    let known = collect_known(&lines);

    let indent_width = options.indent.max(1);
    let mut out: Vec<String> = Vec::new();
    let mut depth: usize = 0;
    let mut paren_depth: i32 = 0;
    let mut last_blank = false;

    for line in &lines {
        match line {
            Line::Blank => {
                if !out.is_empty() && !last_blank {
                    out.push(String::new());
                    last_blank = true;
                }
            }
            Line::Directive(text) => {
                let prefix = " ".repeat(depth * indent_width);
                let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
                out.push(format!("{prefix}{normalized}"));
                last_blank = false;
            }
            Line::Raw(text) => {
                out.push(text.clone());
                last_blank = false;
            }
            Line::Tokens(tokens) => {
                if tokens.is_empty() {
                    if !out.is_empty() && !last_blank {
                        out.push(String::new());
                        last_blank = true;
                    }
                    continue;
                }
                if matches!(tokens.first(), Some(Tok::Comment(_))) {
                    let text = match &tokens[0] {
                        Tok::Comment(text) => text.trim_end().to_string(),
                        _ => unreachable!(),
                    };
                    let prefix = " ".repeat(depth * indent_width);
                    out.push(format!("{prefix}{text}"));
                    last_blank = false;
                    continue;
                }
                for segment in split_segments(tokens.clone()) {
                    let leading_braces = leading_count(&segment, |tok| {
                        matches!(tok, Tok::Punct('}'))
                    });
                    let leading_parens = leading_count(&segment, |tok| {
                        matches!(tok, Tok::Punct(')') | Tok::Punct(']'))
                    });
                    let extra = (paren_depth - leading_parens as i32).max(0) as usize;
                    let level = depth.saturating_sub(leading_braces) + extra;
                    let rendered = if paren_depth == 0 && is_command_segment(&segment) {
                        render_command(&segment)
                    } else {
                        render_expression(&segment, options.dollar, &known)
                    };
                    let prefix = " ".repeat(level * indent_width);
                    out.push(format!("{prefix}{}", rendered.trim_end()));

                    let opens = count_tokens(&segment, |tok| matches!(tok, Tok::Punct('{')));
                    let closes = count_tokens(&segment, |tok| matches!(tok, Tok::Punct('}')));
                    depth = (depth as i32 + opens - closes).max(0) as usize;
                    paren_depth += count_tokens(&segment, |tok| {
                        matches!(tok, Tok::Punct('(') | Tok::Punct('['))
                    }) - count_tokens(&segment, |tok| {
                        matches!(tok, Tok::Punct(')') | Tok::Punct(']'))
                    });
                    last_blank = false;
                }
            }
        }
    }

    while out.last().is_some_and(|line| line.is_empty()) {
        out.pop();
    }
    if out.is_empty() {
        return String::new();
    }
    let mut result = out.join(newline);
    result.push_str(newline);
    result
}
