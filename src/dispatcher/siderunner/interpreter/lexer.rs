use super::parser::ParseError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    Text(String),
    Var(String),
}

/// One piece of an f-string literal: literal text or raw expression source
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FPart {
    Text(String),
    Expr(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    pub parts: Vec<Part>,
    pub quoted: bool,
    pub line: usize,
}

impl Word {
    /// Text of a single unquoted literal word (not a variable or quoted string)
    pub fn plain(&self) -> Option<&str> {
        if self.quoted || self.parts.len() != 1 {
            return None;
        }
        match &self.parts[0] {
            Part::Text(text) => Some(text),
            Part::Var(_) => None,
        }
    }

    /// Name when the word is exactly `$name`
    pub fn var_name(&self) -> Option<&str> {
        if self.quoted || self.parts.len() != 1 {
            return None;
        }
        match &self.parts[0] {
            Part::Var(name) => Some(name),
            Part::Text(_) => None,
        }
    }

    pub fn raw_text(&self) -> String {
        self.parts
            .iter()
            .map(|part| match part {
                Part::Text(text) => text.clone(),
                Part::Var(name) => format!("${name}"),
            })
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    Word(Word),
    FString(Vec<FPart>),
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Semi,
    CmdSub,
    Newline,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub line: usize,
}

pub fn lex(source: &str) -> Result<Vec<Token>, ParseError> {
    let mut tokens = Vec::new();
    let mut chars = source.chars().peekable();
    let mut line = 1usize;

    while let Some(&c) = chars.peek() {
        let kind = match c {
            ' ' | '\t' | '\r' => {
                chars.next();
                continue;
            }
            '\n' => {
                chars.next();
                let token = Token {
                    kind: TokenKind::Newline,
                    line,
                };
                line += 1;
                tokens.push(token);
                continue;
            }
            '#' => {
                while let Some(&ch) = chars.peek() {
                    if ch == '\n' {
                        break;
                    }
                    chars.next();
                }
                continue;
            }
            '/' if chars.clone().nth(1) == Some('/') => {
                while let Some(&ch) = chars.peek() {
                    if ch == '\n' {
                        break;
                    }
                    chars.next();
                }
                continue;
            }
            '/' if chars.clone().nth(1) == Some('*') => {
                let start_line = line;
                chars.next();
                chars.next();
                let mut closed = false;
                while let Some(ch) = chars.next() {
                    if ch == '\n' {
                        line += 1;
                    } else if ch == '*' && chars.peek() == Some(&'/') {
                        chars.next();
                        closed = true;
                        break;
                    }
                }
                if !closed {
                    return Err(ParseError {
                        line: start_line,
                        message: "unclosed block comment".into(),
                    });
                }
                continue;
            }
            '(' => {
                chars.next();
                TokenKind::LParen
            }
            ')' => {
                chars.next();
                TokenKind::RParen
            }
            '{' => {
                chars.next();
                TokenKind::LBrace
            }
            '}' => {
                chars.next();
                TokenKind::RBrace
            }
            '[' => {
                chars.next();
                TokenKind::LBracket
            }
            ']' => {
                chars.next();
                TokenKind::RBracket
            }
            ',' => {
                chars.next();
                TokenKind::Comma
            }
            ';' => {
                chars.next();
                TokenKind::Semi
            }
            '$' if chars.clone().nth(1) == Some('(') => {
                chars.next();
                chars.next();
                TokenKind::CmdSub
            }
            'f' | 'F' if matches!(chars.clone().nth(1), Some('"' | '\'')) => {
                TokenKind::FString(lex_fstring(&mut chars, line)?)
            }
            _ => TokenKind::Word(lex_word(&mut chars, line)?),
        };
        tokens.push(Token { kind, line });
    }

    Ok(tokens)
}

fn lex_word(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    line: usize,
) -> Result<Word, ParseError> {
    let mut parts: Vec<Part> = Vec::new();
    let mut text = String::new();
    let mut quoted = false;

    fn flush(parts: &mut Vec<Part>, text: &mut String) {
        if !text.is_empty() {
            parts.push(Part::Text(std::mem::take(text)));
        }
    }

    fn unclosed(line: usize) -> ParseError {
        ParseError {
            line,
            message: "unclosed quote".into(),
        }
    }

    while let Some(&c) = chars.peek() {
        match c {
            ' ' | '\t' | '\r' | '\n' | '(' | ')' | '{' | '}' | '[' | ']' | ',' | ';' => {
                break;
            }
            '\'' => {
                chars.next();
                quoted = true;
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(ch) => text.push(ch),
                        None => return Err(unclosed(line)),
                    }
                }
                // a colon right after the closing quote starts a separate token,
                // so dict literals like ("key": value) work without spaces;
                // a dot starts a method call on the literal: "a,b".split(",")
                if matches!(chars.peek(), Some(':') | Some('.')) {
                    break;
                }
            }
            '"' => {
                chars.next();
                quoted = true;
                loop {
                    match chars.peek().copied() {
                        Some('"') => {
                            chars.next();
                            break;
                        }
                        Some('\\') => {
                            chars.next();
                            match chars.next() {
                                Some('$') => text.push('$'),
                                Some('n') => text.push('\n'),
                                Some('r') => text.push('\r'),
                                Some('t') => text.push('\t'),
                                Some('0') => text.push('\0'),
                                Some(esc) => text.push(esc),
                                None => return Err(unclosed(line)),
                            }
                        }
                        Some('$') => {
                            if let Some(name) = read_var(chars) {
                                flush(&mut parts, &mut text);
                                parts.push(Part::Var(name));
                            } else {
                                chars.next();
                                text.push('$');
                            }
                        }
                        Some(ch) => {
                            chars.next();
                            text.push(ch);
                        }
                        None => return Err(unclosed(line)),
                    }
                }
                if matches!(chars.peek(), Some(':') | Some('.')) {
                    break;
                }
            }
            '$' => {
                if chars.clone().nth(1) == Some('(') {
                    break;
                }
                if let Some(name) = read_var(chars) {
                    flush(&mut parts, &mut text);
                    parts.push(Part::Var(name));
                } else {
                    chars.next();
                    text.push('$');
                }
            }
            _ => {
                chars.next();
                text.push(c);
            }
        }
    }

    if text.is_empty() && parts.is_empty() {
        parts.push(Part::Text(String::new()));
    } else {
        flush(&mut parts, &mut text);
    }

    Ok(Word {
        parts,
        quoted,
        line,
    })
}

/// Lexes an f-string literal `f"…"` / `f'…'`: `{expr}` parts hold raw expression
/// source parsed later, `{{` / `}}` produce literal braces
fn lex_fstring(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    line: usize,
) -> Result<Vec<FPart>, ParseError> {
    fn unclosed(line: usize) -> ParseError {
        ParseError {
            line,
            message: "unclosed quote".into(),
        }
    }

    chars.next(); // `f`
    let quote = chars.next().expect("f-string starts with a quote");
    let mut parts: Vec<FPart> = Vec::new();
    let mut text = String::new();

    loop {
        match chars.next() {
            None => return Err(unclosed(line)),
            Some(ch) if ch == quote => break,
            Some('\\') => match chars.next() {
                Some('n') => text.push('\n'),
                Some('r') => text.push('\r'),
                Some('t') => text.push('\t'),
                Some('0') => text.push('\0'),
                Some('$') => text.push('$'),
                Some('{') => text.push('{'),
                Some('}') => text.push('}'),
                Some(esc) => text.push(esc),
                None => return Err(unclosed(line)),
            },
            Some('{') => {
                if chars.peek() == Some(&'{') {
                    chars.next();
                    text.push('{');
                    continue;
                }
                if !text.is_empty() {
                    parts.push(FPart::Text(std::mem::take(&mut text)));
                }
                let mut code = String::new();
                let mut depth = 1usize;
                loop {
                    match chars.next() {
                        None => {
                            return Err(ParseError {
                                line,
                                message: "unclosed `{` in f-string".into(),
                            });
                        }
                        Some('{') => {
                            depth += 1;
                            code.push('{');
                        }
                        Some('}') => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                            code.push('}');
                        }
                        Some(inner_quote @ ('"' | '\'')) => {
                            code.push(inner_quote);
                            loop {
                                match chars.next() {
                                    None => return Err(unclosed(line)),
                                    Some('\\') => {
                                        code.push('\\');
                                        match chars.next() {
                                            Some(esc) => code.push(esc),
                                            None => return Err(unclosed(line)),
                                        }
                                    }
                                    Some(ch) => {
                                        code.push(ch);
                                        if ch == inner_quote {
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                        Some(ch) => code.push(ch),
                    }
                }
                let code = code.trim().to_string();
                if code.is_empty() {
                    return Err(ParseError {
                        line,
                        message: "empty `{}` in f-string".into(),
                    });
                }
                parts.push(FPart::Expr(code));
            }
            Some('}') => {
                if chars.peek() == Some(&'}') {
                    chars.next();
                    text.push('}');
                    continue;
                }
                return Err(ParseError {
                    line,
                    message: "single `}` in f-string; use `}}` for a literal brace".into(),
                });
            }
            Some(ch) => text.push(ch),
        }
    }

    if !text.is_empty() || parts.is_empty() {
        parts.push(FPart::Text(text));
    }
    Ok(parts)
}

/// Reads `$name` or `${name}` if the next characters form one, without consuming on failure
fn read_var(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Option<String> {
    let mut probe = chars.clone();
    probe.next()?; // '$'
    let mut name = String::new();

    match probe.peek().copied() {
        Some('{') => {
            probe.next();
            loop {
                match probe.next() {
                    Some('}') => break,
                    Some(ch) if ch.is_alphanumeric() || ch == '_' => name.push(ch),
                    _ => return None,
                }
            }
            if name.is_empty() {
                return None;
            }
        }
        Some(ch) if ch.is_alphabetic() || ch == '_' => {
            while let Some(&ch) = probe.peek() {
                if ch.is_alphanumeric() || ch == '_' {
                    name.push(ch);
                    probe.next();
                } else {
                    break;
                }
            }
        }
        _ => return None,
    }

    *chars = probe;
    Some(name)
}
