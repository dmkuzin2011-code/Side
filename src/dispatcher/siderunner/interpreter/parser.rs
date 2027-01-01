use std::fmt;

use super::ast::{
    BinaryOp, Expr, ExternFn, ExternType, FStringPart, FieldDef, Interner, LValue, Param, Pattern,
    Program, Stmt, Symbol, UnaryOp,
};
use super::lexer::{FPart, Part, Token, TokenKind, Word, lex};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Line [{}]: {}", self.line, self.message)
    }
}

impl std::error::Error for ParseError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Assign,
    Eq,
    NotEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    And,
    Or,
    Not,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
}

fn word_op(word: &Word) -> Option<Op> {
    match word.plain()? {
        "=" => Some(Op::Assign),
        "==" => Some(Op::Eq),
        "!=" => Some(Op::NotEq),
        "<" => Some(Op::Lt),
        "<=" => Some(Op::LtEq),
        ">" => Some(Op::Gt),
        ">=" => Some(Op::GtEq),
        "&&" => Some(Op::And),
        "||" => Some(Op::Or),
        "!" => Some(Op::Not),
        "+" => Some(Op::Plus),
        "-" => Some(Op::Minus),
        "*" => Some(Op::Star),
        "/" => Some(Op::Slash),
        "%" => Some(Op::Percent),
        _ => None,
    }
}

fn is_ident(text: &str) -> bool {
    let mut chars = text.chars();
    match chars.next() {
        Some(c) if c.is_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_alphanumeric() || c == '_')
}

/// `async::fetch`-style names: identifiers separated by `::`
fn is_namespaced(text: &str) -> bool {
    text.contains("::") && text.split("::").all(is_ident)
}

fn has_radix_prefix(text: &str) -> bool {
    text.starts_with("0x")
        || text.starts_with("0X")
        || text.starts_with("0b")
        || text.starts_with("0B")
        || text.starts_with("0o")
        || text.starts_with("0O")
}

/// Integer literal: decimal, `0x` hex, `0b` binary or `0o` octal, with optional
/// `_` separators. Prefixed literals wrap to 64-bit two's complement so that
/// `0xFFFFFFFFFFFFFFFF` is `-1`, matching C `uint64_t` constants.
fn parse_int_literal(text: &str) -> Option<i64> {
    let (radix, digits) = if let Some(rest) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        (16, rest)
    } else if let Some(rest) = text.strip_prefix("0b").or_else(|| text.strip_prefix("0B")) {
        (2, rest)
    } else if let Some(rest) = text.strip_prefix("0o").or_else(|| text.strip_prefix("0O")) {
        (8, rest)
    } else {
        (10, text)
    };
    if digits.is_empty() || digits.starts_with('_') {
        return None;
    }
    let cleaned: String = digits.chars().filter(|c| *c != '_').collect();
    if radix == 10 {
        cleaned.parse::<i64>().ok()
    } else {
        u64::from_str_radix(&cleaned, radix)
            .ok()
            .map(|value| value as i64)
    }
}

fn binary(op: BinaryOp, left: Expr, right: Expr) -> Expr {
    Expr::Binary {
        op,
        left: Box::new(left),
        right: Box::new(right),
    }
}

fn parse_expr_snippet(
    text: &str,
    line: usize,
    interner: &mut Interner,
    context: &str,
) -> Result<Expr, ParseError> {
    let tokens = lex(text).map_err(|mut error| {
        error.line = line;
        error
    })?;
    let mut parser = Parser {
        tokens,
        pos: 0,
        last_line: line,
        interner,
    };
    let expr = parser.parse_expr()?;
    parser.skip_separators();
    if parser.peek().is_some() {
        return Err(ParseError {
            line,
            message: format!("unexpected token in {context}"),
        });
    }
    Ok(expr)
}

pub fn parse(source: &str) -> Result<Program, ParseError> {
    let tokens = lex(source)?;
    let mut interner = Interner::default();
    let stmts = {
        let mut parser = Parser {
            tokens,
            pos: 0,
            last_line: 1,
            interner: &mut interner,
        };
        let program = parser.parse_block()?;
        if let Some(token) = parser.peek() {
            let line = token.line;
            let found = describe_token(&token.kind);
            return Err(ParseError {
                line,
                message: format!("unexpected {found}"),
            });
        }
        program
    };
    Ok(Program { stmts, interner })
}

fn describe_token(kind: &TokenKind) -> String {
    match kind {
        TokenKind::Word(word) => format!("`{}`", word.raw_text()),
        TokenKind::FString(_) => "f-string".into(),
        TokenKind::LParen => "`(`".into(),
        TokenKind::RParen => "`)`".into(),
        TokenKind::LBrace => "`{`".into(),
        TokenKind::RBrace => "`}`".into(),
        TokenKind::LBracket => "`[`".into(),
        TokenKind::RBracket => "`]`".into(),
        TokenKind::Comma => "`,`".into(),
        TokenKind::Semi => "`;`".into(),
        TokenKind::CmdSub => "`$(`".into(),
        TokenKind::Newline => "newline".into(),
    }
}

struct Parser<'a> {
    tokens: Vec<Token>,
    pos: usize,
    last_line: usize,
    interner: &'a mut Interner,
}

enum BracketItems {
    List(Vec<Expr>),
    Repeat(Expr, Expr),
}

impl Parser<'_> {
fn word_to_arg(&mut self, word: &Word) -> Expr {
    match word.parts.as_slice() {
        [Part::Text(text)] => Expr::Str(self.interner.intern(text)),
        [Part::Var(name)] => Expr::Var(self.interner.intern(name)),
        parts => Expr::Template(parts.to_vec()),
    }
}

fn word_to_expr(&mut self, word: &Word) -> Result<Expr, ParseError> {
    if !word.quoted {
        // `!x` / `!$x` and `-x` / `-$x` written without a space before the operand
        let prefix = match word.parts.first() {
            Some(Part::Text(text)) => match text.chars().next() {
                Some('!') => Some((UnaryOp::Not, text[1..].to_string())),
                Some('-') => Some((UnaryOp::Negate, text[1..].to_string())),
                _ => None,
            },
            _ => None,
        };
        if let Some((op, rest)) = prefix {
            let parts: Vec<Part> = if rest.is_empty() {
                word.parts[1..].to_vec()
            } else {
                let mut parts = word.parts.clone();
                parts[0] = Part::Text(rest);
                parts
            };
            if !parts.is_empty() {
                let inner = self.word_to_expr(&Word {
                    parts,
                    quoted: false,
                    line: word.line,
                })?;
                return Ok(Expr::Unary {
                    op,
                    expr: Box::new(inner),
                });
            }
        }
    }
    if let Some(name) = word.var_name() {
        return Ok(Expr::Var(self.interner.intern(name)));
    }
    if !word.quoted
        && let [Part::Var(variable), Part::Text(tail)] = word.parts.as_slice()
        && let Some(tail) = tail.strip_prefix('.')
        && !tail.is_empty()
        && tail.split('.').all(is_ident)
    {
        let base = Expr::Var(self.interner.intern(variable));
        return Ok(self.field_chain(base, tail, word.line));
    }
    if let Some(text) = word.plain() {
        if text == "true" {
            return Ok(Expr::Bool(true));
        }
        if text == "false" {
            return Ok(Expr::Bool(false));
        }
        if let Some(number) = parse_int_literal(text) {
            return Ok(Expr::Int(number));
        }
        if has_radix_prefix(text) {
            return Err(ParseError {
                line: word.line,
                message: format!("invalid integer literal `{text}`"),
            });
        }
        if text.contains('.') {
            if let Some(expr) = self.dotted_ident_expr(text, word.line) {
                return Ok(expr);
            }
            let cleaned = text.replace('_', "");
            if let Ok(number) = cleaned.parse::<f64>() {
                return Ok(Expr::Float(number));
            }
        }
        if is_ident(text) {
            return Ok(Expr::Var(self.interner.intern(text)));
        }
        return Err(ParseError {
            line: word.line,
            message: format!("unexpected `{text}` in expression"),
        });
    }
    match word.parts.as_slice() {
        [Part::Text(text)] => Ok(Expr::Str(self.interner.intern(text))),
        parts => Ok(Expr::Template(parts.to_vec())),
    }
}


    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn peek_at(&self, offset: usize) -> Option<&Token> {
        self.tokens.get(self.pos + offset)
    }

    fn advance(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.pos).cloned();
        if let Some(token) = &token {
            self.last_line = token.line;
            self.pos += 1;
        }
        token
    }

    fn here(&self) -> usize {
        self.peek().map(|t| t.line).unwrap_or(self.last_line)
    }

    fn skip_newlines(&mut self) {
        while matches!(self.peek().map(|t| &t.kind), Some(TokenKind::Newline)) {
            self.advance();
        }
    }

    fn skip_separators(&mut self) {
        while matches!(
            self.peek().map(|t| &t.kind),
            Some(TokenKind::Newline | TokenKind::Semi)
        ) {
            self.advance();
        }
    }

    fn at_statement_boundary(&self) -> bool {
        match self.peek() {
            None => true,
            Some(token) => matches!(
                token.kind,
                TokenKind::Newline | TokenKind::Semi | TokenKind::RBrace
            ),
        }
    }

    fn expect_statement_boundary(&mut self) -> Result<(), ParseError> {
        if self.at_statement_boundary() {
            Ok(())
        } else {
            Err(ParseError {
                line: self.here(),
                message: "expected `;` or end of line".into(),
            })
        }
    }

    fn expect(&mut self, what: &str, matches: fn(&TokenKind) -> bool) -> Result<(), ParseError> {
        match self.peek() {
            Some(token) if matches(&token.kind) => {
                self.advance();
                Ok(())
            }
            _ => Err(ParseError {
                line: self.here(),
                message: format!("expected {what}"),
            }),
        }
    }

    fn peek_plain(&self) -> Option<&Word> {
        match self.peek() {
            Some(Token {
                kind: TokenKind::Word(word),
                ..
            }) => Some(word),
            _ => None,
        }
    }

    fn peek_keyword(&self) -> Option<&str> {
        self.peek_plain().and_then(|w| w.plain())
    }

    fn peek_op(&self) -> Option<Op> {
        word_op(self.peek_plain()?)
    }

    fn expect_ident_word(&mut self, what: &str) -> Result<String, ParseError> {
        let line = self.here();
        if let Some(text) = self.peek_plain().and_then(|w| w.plain()) {
            if is_ident(text) {
                let name = text.to_string();
                self.advance();
                return Ok(name);
            }
        }
        Err(ParseError {
            line,
            message: format!("expected {what}"),
        })
    }

    fn expect_symbol(&mut self, what: &str) -> Result<Symbol, ParseError> {
        let name = self.expect_ident_word(what)?;
        Ok(self.interner.intern(&name))
    }

    /// Parses statements until EOF or a closing `}` (left unconsumed)
    fn parse_block(&mut self) -> Result<Vec<Stmt>, ParseError> {
        let mut stmts = Vec::new();
        loop {
            self.skip_separators();
            let Some(token) = self.peek() else { break };
            match &token.kind {
                TokenKind::Word(_) | TokenKind::FString(_) => {}
                TokenKind::RBrace => break,
                _ => {
                    return Err(ParseError {
                        line: token.line,
                        message: "unexpected token".into(),
                    });
                }
            }
            stmts.push(self.parse_stmt()?);
        }
        Ok(stmts)
    }

    fn parse_stmt(&mut self) -> Result<Stmt, ParseError> {
        let line = self.here();
        let keyword = match self.peek_keyword() {
            Some("if") => Some("if"),
            Some("while") => Some("while"),
            Some("for") => Some("for"),
            Some("switch") => Some("switch"),
            Some("match") => Some("match"),
            Some("set") => Some("set"),
            Some("fn") => Some("fn"),
            Some("struct") => Some("struct"),
            Some("go") if self.looks_like_go_call() => Some("go"),
            Some("extern") => Some("extern"),
            Some("try") => Some("try"),
            Some("return") => Some("return"),
            Some("break") => Some("break"),
            Some("continue") => Some("continue"),
            Some("exit") => Some("exit"),
            Some("else") => Some("else"),
            Some("elif") => Some("elif"),
            _ => None,
        };

        match keyword {
            Some("if") => {
                self.advance();
                self.parse_if(line)
            }
            Some("while") => {
                self.advance();
                self.parse_while(line)
            }
            Some("for") => {
                self.advance();
                self.parse_for(line)
            }
            Some("switch") => {
                self.advance();
                self.parse_switch(line)
            }
            Some("match") => {
                self.advance();
                self.parse_match(line)
            }
            Some("set") => {
                self.advance();
                self.parse_set(line)
            }
            Some("fn") => {
                self.advance();
                self.parse_fn(line)
            }
            Some("struct") => {
                self.advance();
                self.parse_struct(line)
            }
            Some("go") => {
                self.advance();
                self.parse_go(line)
            }
            Some("extern") => {
                self.advance();
                self.parse_extern(line)
            }
            Some("try") => {
                self.advance();
                self.parse_try(line)
            }
            Some("return") => {
                self.advance();
                let value = if self.at_statement_boundary() {
                    None
                } else {
                    Some(self.parse_expr()?)
                };
                self.expect_statement_boundary()?;
                Ok(Stmt::Return { line, value })
            }
            Some("break") => {
                self.advance();
                self.expect_statement_boundary()?;
                Ok(Stmt::Break { line })
            }
            Some("continue") => {
                self.advance();
                self.expect_statement_boundary()?;
                Ok(Stmt::Continue { line })
            }
            Some("exit") => {
                self.advance();
                self.expect_statement_boundary()?;
                Ok(Stmt::Exit { line })
            }
            Some(_) => Err(ParseError {
                line,
                message: format!("unexpected `{}`", self.peek_keyword().unwrap_or("")),
            }),
            None if self.looks_like_expression_stmt()
                || matches!(self.peek().map(|t| &t.kind), Some(TokenKind::FString(_))) =>
            {
                let expr = self.parse_expr()?;
                Ok(Stmt::ExprStmt { line, expr })
            }
            None => self.parse_command(line),
        }
    }

    fn looks_like_expression_stmt(&self) -> bool {
        let Some(word) = self.peek_plain() else {
            return false;
        };
        match self.peek_at(1).map(|t| &t.kind) {
            Some(TokenKind::LParen) => {
                if let Some(text) = word.plain() {
                    if is_ident(text) || is_namespaced(text) {
                        return true;
                    }
                    if text.contains('.') && text.split('.').all(is_ident) {
                        return true;
                    }
                }
                if let Some(name) = word.var_name() {
                    return is_ident(name);
                }
                if let [Part::Var(_), Part::Text(tail)] = word.parts.as_slice() {
                    return tail
                        .strip_prefix('.')
                        .is_some_and(|tail| tail.split('.').all(is_ident));
                }
                false
            }
            Some(TokenKind::LBracket) => {
                word.plain().is_some_and(is_ident) || word.var_name().is_some()
            }
            _ => false,
        }
    }

    fn parse_command(&mut self, line: usize) -> Result<Stmt, ParseError> {
        let mut words: Vec<Expr> = Vec::new();
        while let Some(token) = self.peek() {
            match &token.kind {
                TokenKind::Word(word) => {
                    let word = word.clone();
                    self.advance();
                    words.push(self.word_to_arg(&word));
                }
                TokenKind::FString(parts) => {
                    let parts = parts.clone();
                    let token_line = token.line;
                    self.advance();
                    words.push(self.parse_fstring_parts(&parts, token_line)?);
                }
                TokenKind::Newline | TokenKind::Semi | TokenKind::RBrace => break,
                _ => {
                    return Err(ParseError {
                        line: token.line,
                        message: format!(
                            "unexpected {} in command arguments",
                            describe_token(&token.kind)
                        ),
                    });
                }
            }
        }
        let mut words = words.into_iter();
        let name = words.next().expect("command has at least one word");
        let args: Vec<Expr> = words.collect();
        Ok(Stmt::Command { line, name, args })
    }

    fn parse_fstring_parts(
        &mut self,
        parts: &[FPart],
        line: usize,
    ) -> Result<Expr, ParseError> {
        let mut out = Vec::with_capacity(parts.len());
        for part in parts {
            match part {
                FPart::Text(text) => out.push(FStringPart::Text(text.clone())),
                FPart::Expr(code) => {
                    let expr = parse_expr_snippet(code, line, self.interner, "f-string expression")?;
                    out.push(FStringPart::Expr(expr));
                }
            }
        }
        Ok(Expr::FString(out))
    }

    fn parse_set(&mut self, line: usize) -> Result<Stmt, ParseError> {
        let target_line = self.here();
        let target_expr = self.parse_expr()?;
        let target = match target_expr {
            Expr::Var(name) => LValue::Var(name),
            Expr::Index { object, index, .. } => LValue::Index { object, index },
            Expr::Field { object, name, .. } => LValue::Field { object, name },
            _ => {
                return Err(ParseError {
                    line: target_line,
                    message: "invalid assignment target after `set`".into(),
                });
            }
        };

        if self.peek_op() != Some(Op::Assign) {
            return Err(ParseError {
                line: self.here(),
                message: "expected `=` after assignment target".into(),
            });
        }
        self.advance();

        let value = self.parse_expr()?;
        Ok(Stmt::Set {
            line,
            target,
            value,
        })
    }

    fn looks_like_go_call(&self) -> bool {
        if self.peek_keyword() != Some("go") {
            return false;
        }
        let Some(next) = self.peek_at(1) else {
            return false;
        };
        let TokenKind::Word(word) = &next.kind else {
            return false;
        };
        let valid = word
            .plain()
            .is_some_and(|text| is_ident(text) || is_namespaced(text))
            || word.var_name().is_some_and(is_ident);
        valid && matches!(self.peek_at(2).map(|t| &t.kind), Some(TokenKind::LParen))
    }

    fn parse_go(&mut self, line: usize) -> Result<Stmt, ParseError> {
        let call_line = self.here();
        let expr = self.parse_expr()?;
        match expr {
            Expr::Call { name, args, .. } => Ok(Stmt::Go { line, name, args }),
            _ => Err(ParseError {
                line: call_line,
                message: "expected a function call after `go`".into(),
            }),
        }
    }

    fn parse_struct(&mut self, line: usize) -> Result<Stmt, ParseError> {
        let name_text = self.expect_ident_word("struct name")?;
        let name = self.interner.intern(&name_text);
        self.expect("`{` to open the struct", |kind| {
            matches!(kind, TokenKind::LBrace)
        })?;
        let mut fields = Vec::new();
        loop {
            self.skip_separators();
            let Some(token) = self.peek() else {
                return Err(ParseError {
                    line: self.here(),
                    message: "expected `}` to close the struct".into(),
                });
            };
            if matches!(token.kind, TokenKind::RBrace) {
                self.advance();
                break;
            }
            if self.peek_keyword() != Some("set") {
                return Err(ParseError {
                    line: token.line,
                    message: "expected `set <field>` inside struct".into(),
                });
            }
            self.advance();
            let field_line = self.here();
            let field_name = self.expect_ident_word("field name")?;
            let default = if self.peek_op() == Some(Op::Assign) {
                self.advance();
                Some(self.parse_expr()?)
            } else {
                None
            };
            if !self.at_statement_boundary() {
                return Err(ParseError {
                    line: field_line,
                    message: "expected `;` or end of line after struct field".into(),
                });
            }
            fields.push(FieldDef {
                name: field_name,
                default,
            });
        }
        Ok(Stmt::Struct { line, name, fields })
    }

    /// Parses `[ <condition> ] {` followed by the block body
    fn parse_try(&mut self, line: usize) -> Result<Stmt, ParseError> {
        self.expect("`{` to open the try block", |kind| {
            matches!(kind, TokenKind::LBrace)
        })?;
        let body = self.parse_block()?;
        self.expect_close_brace("try", line)?;
        self.skip_separators();
        if self.peek_keyword() != Some("catch") {
            return Err(ParseError {
                line: self.here(),
                message: "expected `catch` after the `try` block".into(),
            });
        }
        self.advance();
        self.expect("`[`", |kind| matches!(kind, TokenKind::LBracket))?;
        let catch_var = self.expect_symbol("catch variable name")?;
        self.expect("`]` to close the catch header", |kind| {
            matches!(kind, TokenKind::RBracket)
        })?;
        self.expect("`{` to open the catch block", |kind| {
            matches!(kind, TokenKind::LBrace)
        })?;
        let catch_body = self.parse_block()?;
        self.expect_close_brace("catch", line)?;
        Ok(Stmt::Try {
            line,
            body,
            catch_var,
            catch_body,
        })
    }

    fn parse_condition_block(&mut self) -> Result<(Expr, Vec<Stmt>), ParseError> {
        self.expect("`[`", |kind| matches!(kind, TokenKind::LBracket))?;
        let condition = self.parse_expr()?;
        self.expect("`]` to close the condition", |kind| {
            matches!(kind, TokenKind::RBracket)
        })?;
        self.expect("`{` to open the block", |kind| {
            matches!(kind, TokenKind::LBrace)
        })?;
        let body = self.parse_block()?;
        Ok((condition, body))
    }

    fn expect_close_brace(&mut self, opener: &str, line: usize) -> Result<(), ParseError> {
        match self.peek() {
            Some(Token {
                kind: TokenKind::RBrace,
                ..
            }) => {
                self.advance();
                Ok(())
            }
            _ => Err(ParseError {
                line: self.here(),
                message: format!("expected `}}` to close `{opener}` from line {line}"),
            }),
        }
    }

    fn parse_if(&mut self, line: usize) -> Result<Stmt, ParseError> {
        let (condition, body) = self.parse_condition_block()?;
        let mut branches = vec![(condition, body)];
        let mut else_body = None;

        loop {
            self.expect_close_brace("if", line)?;
            self.skip_separators();

            let keyword = self.peek_keyword().map(str::to_string);
            match keyword.as_deref() {
                Some("elif") => {
                    self.advance();
                    let (condition, body) = self.parse_condition_block()?;
                    branches.push((condition, body));
                }
                Some("else") => {
                    self.advance();
                    if self.peek_keyword() == Some("if") {
                        self.advance();
                        let (condition, body) = self.parse_condition_block()?;
                        branches.push((condition, body));
                        continue;
                    }
                    self.expect("`{`", |kind| matches!(kind, TokenKind::LBrace))?;
                    else_body = Some(self.parse_block()?);
                    self.expect_close_brace("else", line)?;
                    break;
                }
                _ => break,
            }
        }

        Ok(Stmt::If {
            line,
            branches,
            else_body,
        })
    }

    fn parse_while(&mut self, line: usize) -> Result<Stmt, ParseError> {
        let (condition, body) = self.parse_condition_block()?;
        self.expect_close_brace("while", line)?;
        Ok(Stmt::While {
            line,
            condition,
            body,
        })
    }

    fn parse_for(&mut self, line: usize) -> Result<Stmt, ParseError> {
        self.expect("`[`", |kind| matches!(kind, TokenKind::LBracket))?;
        if self.peek_keyword() != Some("set") {
            return Err(ParseError {
                line: self.here(),
                message: "expected `set` after `for [`".into(),
            });
        }
        self.advance();
        let var = self.expect_symbol("loop variable name")?;
        if self.peek_keyword() != Some("in") {
            return Err(ParseError {
                line: self.here(),
                message: "expected `in` in the loop header".into(),
            });
        }
        self.advance();
        let iterable = self.parse_expr()?;
        self.expect("`]` to close the loop header", |kind| {
            matches!(kind, TokenKind::RBracket)
        })?;
        self.expect("`{` to open the block", |kind| {
            matches!(kind, TokenKind::LBrace)
        })?;
        let body = self.parse_block()?;
        self.expect_close_brace("for", line)?;
        Ok(Stmt::For {
            line,
            var,
            iterable,
            body,
        })
    }

    fn parse_switch(&mut self, line: usize) -> Result<Stmt, ParseError> {
        self.expect("`[`", |kind| matches!(kind, TokenKind::LBracket))?;
        let subject = self.parse_expr()?;
        self.expect("`]` to close the switch value", |kind| {
            matches!(kind, TokenKind::RBracket)
        })?;
        self.expect("`{` to open the block", |kind| {
            matches!(kind, TokenKind::LBrace)
        })?;

        let mut cases = Vec::new();
        let mut else_body = None;

        loop {
            self.skip_separators();
            match self.peek_keyword() {
                Some("case") => {
                    let case_line = self.here();
                    self.advance();
                    let mut values = vec![self.parse_expr()?];
                    while matches!(self.peek().map(|t| &t.kind), Some(TokenKind::Comma)) {
                        self.advance();
                        values.push(self.parse_expr()?);
                    }
                    self.expect("`{`", |kind| matches!(kind, TokenKind::LBrace))?;
                    let body = self.parse_block()?;
                    self.expect_close_brace("case", case_line)?;
                    cases.push((case_line, values, body));
                }
                Some("else") => {
                    let else_line = self.here();
                    self.advance();
                    self.expect("`{`", |kind| matches!(kind, TokenKind::LBrace))?;
                    else_body = Some(self.parse_block()?);
                    self.expect_close_brace("else", else_line)?;
                }
                _ => {
                    self.expect_close_brace("switch", line)?;
                    break;
                }
            }
        }

        Ok(Stmt::Switch {
            line,
            subject,
            cases,
            else_body,
        })
    }

    fn parse_match(&mut self, line: usize) -> Result<Stmt, ParseError> {
        self.expect("`[`", |kind| matches!(kind, TokenKind::LBracket))?;
        let subject = self.parse_expr()?;
        self.expect("`]` to close the match value", |kind| {
            matches!(kind, TokenKind::RBracket)
        })?;
        self.expect("`{` to open the block", |kind| {
            matches!(kind, TokenKind::LBrace)
        })?;

        let mut arms = Vec::new();
        let mut else_body = None;

        loop {
            self.skip_separators();
            match self.peek_keyword() {
                Some("case") => {
                    let case_line = self.here();
                    self.advance();
                    let pattern = self.parse_pattern()?;
                    self.expect("`{`", |kind| matches!(kind, TokenKind::LBrace))?;
                    let body = self.parse_block()?;
                    self.expect_close_brace("case", case_line)?;
                    arms.push((case_line, pattern, body));
                }
                Some("else") => {
                    let else_line = self.here();
                    self.advance();
                    self.expect("`{`", |kind| matches!(kind, TokenKind::LBrace))?;
                    else_body = Some(self.parse_block()?);
                    self.expect_close_brace("else", else_line)?;
                }
                _ => {
                    self.expect_close_brace("match", line)?;
                    break;
                }
            }
        }

        Ok(Stmt::Match {
            line,
            subject,
            arms,
            else_body,
        })
    }

    fn parse_pattern(&mut self) -> Result<Pattern, ParseError> {
        if let Some(keyword) = self.peek_keyword().map(str::to_string) {
            if keyword == "None" {
                self.advance();
                return Ok(Pattern::None);
            }
            if matches!(keyword.as_str(), "Ok" | "Err" | "Some")
                && matches!(self.peek_at(1).map(|t| &t.kind), Some(TokenKind::LParen))
            {
                self.advance();
                self.advance();
                let name = self.expect_symbol("binding name in the pattern")?;
                self.expect("`)`", |kind| matches!(kind, TokenKind::RParen))?;
                return Ok(match keyword.as_str() {
                    "Ok" => Pattern::Ok(name),
                    "Err" => Pattern::Err(name),
                    _ => Pattern::Some(name),
                });
            }
        }
        let expr = self.parse_expr()?;
        Ok(Pattern::Literal(expr))
    }

    fn parse_fn(&mut self, line: usize) -> Result<Stmt, ParseError> {
        let name_line = self.here();
        let Some(word) = self.peek_plain().cloned() else {
            return Err(ParseError {
                line: name_line,
                message: "expected function name".into(),
            });
        };
        let Some(text) = word.plain().map(str::to_string) else {
            return Err(ParseError {
                line: name_line,
                message: "expected function name".into(),
            });
        };
        if !(is_ident(&text) || is_namespaced(&text)) {
            return Err(ParseError {
                line: name_line,
                message: format!("invalid function name `{text}`"),
            });
        }
        self.advance();
        let name = self.interner.intern(&text);
        let params = self.parse_params()?;

        // Optional return type annotation: `-> Result<>`
        if self.peek_keyword() == Some("->") {
            self.advance();
            while let Some(token) = self.peek() {
                match &token.kind {
                    TokenKind::LBrace => break,
                    TokenKind::Word(_) => {
                        self.advance();
                    }
                    _ => break,
                }
            }
        }

        self.expect("`{`", |kind| matches!(kind, TokenKind::LBrace))?;
        let body = self.parse_block()?;
        let name_text = self.interner.name(name).to_string();
        self.expect_close_brace(&format!("fn {name_text}"), line)?;
        Ok(Stmt::Function {
            line,
            name,
            params,
            body,
        })
    }

    /// Parses `extern "mathlib" { fn add(a: int64, b: int64) -> int64; … }`
    fn parse_extern(&mut self, line: usize) -> Result<Stmt, ParseError> {
        let Some(word) = self.peek_plain().cloned() else {
            return Err(ParseError {
                line: self.here(),
                message: "expected a library name after `extern`".into(),
            });
        };
        let library = word.raw_text();
        self.advance();
        if library.is_empty() {
            return Err(ParseError {
                line,
                message: "expected a library name after `extern`".into(),
            });
        }

        let mut namespace = None;
        if self.peek_keyword() == Some("as") {
            self.advance();
            namespace = Some(self.expect_ident_word("library alias after `as`")?);
        }

        self.expect("`{`", |kind| matches!(kind, TokenKind::LBrace))?;
        let mut functions = Vec::new();
        loop {
            self.skip_separators();
            match self.peek().map(|token| &token.kind) {
                None => {
                    return Err(ParseError {
                        line,
                        message: "expected `}` to close `extern`".into(),
                    });
                }
                Some(TokenKind::RBrace) => {
                    self.advance();
                    break;
                }
                _ => {}
            }
            let fn_line = self.here();
            if self.peek_keyword() != Some("fn") {
                return Err(ParseError {
                    line: fn_line,
                    message: "expected `fn` inside `extern`".into(),
                });
            }
            self.advance();
            let name = self.expect_symbol("extern function name")?;
            self.expect("`(`", |kind| matches!(kind, TokenKind::LParen))?;

            let mut params_text = String::new();
            loop {
                let Some(token) = self.peek().cloned() else {
                    return Err(ParseError {
                        line: fn_line,
                        message: "expected `)` to close extern parameters".into(),
                    });
                };
                match token.kind {
                    TokenKind::RParen => {
                        self.advance();
                        break;
                    }
                    TokenKind::Comma => {
                        self.advance();
                        params_text.push(',');
                    }
                    TokenKind::Newline => {
                        self.advance();
                    }
                    TokenKind::Word(word) => {
                        self.advance();
                        if !params_text.is_empty() && !params_text.ends_with(',') {
                            params_text.push(' ');
                        }
                        params_text.push_str(&word.raw_text());
                    }
                    other => {
                        return Err(ParseError {
                            line: token.line,
                            message: format!(
                                "unexpected {} in extern parameters",
                                describe_token(&other)
                            ),
                        });
                    }
                }
            }

            let mut params = Vec::new();
            for part in params_text.split(',') {
                let part = part.trim();
                if part.is_empty() {
                    continue;
                }
                let Some((param_name, param_type)) = part.split_once(':') else {
                    return Err(ParseError {
                        line: fn_line,
                        message: format!("expected `name: type` in parameter `{part}`"),
                    });
                };
                let param_name = param_name.trim();
                let param_type = param_type.trim();
                if !is_ident(param_name) {
                    return Err(ParseError {
                        line: fn_line,
                        message: format!("invalid parameter name `{param_name}`"),
                    });
                }
                let ty = self.parse_extern_type(param_type, fn_line)?;
                if ty == ExternType::Void {
                    return Err(ParseError {
                        line: fn_line,
                        message: "`void` is not a valid parameter type".into(),
                    });
                }
                params.push((self.interner.intern(param_name), ty));
            }

            let mut ret = ExternType::Void;
            if let Some(word) = self.peek_keyword().map(str::to_string) {
                if word == "->" {
                    self.advance();
                    let Some(type_word) = self.peek_plain().and_then(|w| w.plain()).map(str::to_string)
                    else {
                        return Err(ParseError {
                            line: fn_line,
                            message: "expected a return type after `->`".into(),
                        });
                    };
                    self.advance();
                    ret = self.parse_extern_type(&type_word, fn_line)?;
                } else if let Some(rest) = word.strip_prefix("->") {
                    self.advance();
                    ret = self.parse_extern_type(rest, fn_line)?;
                }
            }
            if ret == ExternType::Buffer {
                return Err(ParseError {
                    line: fn_line,
                    message: "`Buffer` cannot be returned by an extern function; use `ptr`".into(),
                });
            }
            if !self.at_statement_boundary() {
                return Err(ParseError {
                    line: self.here(),
                    message: "expected `;` or end of line after extern declaration".into(),
                });
            }
            functions.push(ExternFn { name, params, ret });
        }

        Ok(Stmt::Extern {
            line,
            library,
            namespace,
            functions,
        })
    }

    fn parse_extern_type(&self, text: &str, line: usize) -> Result<ExternType, ParseError> {
        ExternType::parse(text).ok_or_else(|| ParseError {
            line,
            message: format!(
                "unknown extern type `{text}` (expected int8…int64, uint8…uint64, float32, float64, bool, string, ptr, Buffer or void)"
            ),
        })
    }

    fn parse_params(&mut self) -> Result<Vec<Param>, ParseError> {
        self.expect("`[`", |kind| matches!(kind, TokenKind::LBracket))?;
        let mut params = Vec::new();
        loop {
            while matches!(
                self.peek().map(|t| &t.kind),
                Some(TokenKind::Semi | TokenKind::Comma | TokenKind::Newline)
            ) {
                self.advance();
            }
            let token = self.peek().cloned();
            match token {
                None => {
                    return Err(ParseError {
                        line: self.last_line,
                        message: "expected `]` to close the parameters".into(),
                    });
                }
                Some(Token {
                    kind: TokenKind::RBracket,
                    ..
                }) => {
                    self.advance();
                    break;
                }
                Some(Token {
                    kind: TokenKind::Word(word),
                    line,
                }) => {
                    let Some(text) = word.plain().map(str::to_string) else {
                        return Err(ParseError {
                            line,
                            message: "expected parameter name".into(),
                        });
                    };
                    self.advance();
                    let (name, default) = match text.split_once(':') {
                        Some((name, rest)) if rest.trim().is_empty() => {
                            let default = self.parse_expr()?;
                            (name.to_string(), Some(default))
                        }
                        Some((name, rest)) => (
                            name.to_string(),
                            Some(parse_expr_snippet(
                                rest.trim(),
                                line,
                                self.interner,
                                "default value",
                            )?),
                        ),
                        None => (text, None),
                    };
                    if !is_ident(&name) {
                        return Err(ParseError {
                            line,
                            message: format!("invalid parameter name `{name}`"),
                        });
                    }
                    let symbol = self.interner.intern(&name);
                    params.push(Param { name: symbol, default });
                }
                Some(token) => {
                    return Err(ParseError {
                        line: token.line,
                        message: "expected parameter name or `]`".into(),
                    });
                }
            }
        }
        Ok(params)
    }

    fn parse_expr(&mut self) -> Result<Expr, ParseError> {
        let start = self.parse_or()?;
        if self.peek_keyword() == Some("..") {
            let line = self.here();
            self.advance();
            let end = self.parse_or()?;
            return Ok(Expr::Range {
                line,
                start: Box::new(start),
                end: Box::new(end),
            });
        }
        Ok(start)
    }

    fn parse_or(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_and()?;
        while self.peek_op() == Some(Op::Or) {
            self.advance();
            let right = self.parse_and()?;
            left = binary(BinaryOp::Or, left, right);
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_not()?;
        while self.peek_op() == Some(Op::And) {
            self.advance();
            let right = self.parse_not()?;
            left = binary(BinaryOp::And, left, right);
        }
        Ok(left)
    }

    fn parse_not(&mut self) -> Result<Expr, ParseError> {
        if self.peek_op() == Some(Op::Not) {
            self.advance();
            let expr = self.parse_not()?;
            return Ok(Expr::Unary {
                op: UnaryOp::Not,
                expr: Box::new(expr),
            });
        }
        self.parse_comparison()
    }

    fn parse_comparison(&mut self) -> Result<Expr, ParseError> {
        let left = self.parse_additive()?;
        let op = match self.peek_op() {
            Some(Op::Eq) => BinaryOp::Eq,
            Some(Op::NotEq) => BinaryOp::NotEq,
            Some(Op::Lt) => BinaryOp::Lt,
            Some(Op::LtEq) => BinaryOp::LtEq,
            Some(Op::Gt) => BinaryOp::Gt,
            Some(Op::GtEq) => BinaryOp::GtEq,
            _ => return Ok(left),
        };
        self.advance();
        let right = self.parse_additive()?;
        if matches!(
            self.peek_op(),
            Some(Op::Eq | Op::NotEq | Op::Lt | Op::LtEq | Op::Gt | Op::GtEq)
        ) {
            return Err(ParseError {
                line: self.here(),
                message: "comparison operators cannot be chained; combine them with `&&` or `||`"
                    .into(),
            });
        }
        Ok(binary(op, left, right))
    }

    fn parse_additive(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_multiplicative()?;
        loop {
            let op = match self.peek_op() {
                Some(Op::Plus) => BinaryOp::Add,
                Some(Op::Minus) => BinaryOp::Subtract,
                _ => break,
            };
            self.advance();
            let right = self.parse_multiplicative()?;
            left = binary(op, left, right);
        }
        Ok(left)
    }

    fn parse_multiplicative(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_unary()?;
        loop {
            let op = match self.peek_op() {
                Some(Op::Star) => BinaryOp::Multiply,
                Some(Op::Slash) => BinaryOp::Divide,
                Some(Op::Percent) => BinaryOp::Modulo,
                _ => break,
            };
            self.advance();
            let right = self.parse_unary()?;
            left = binary(op, left, right);
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expr, ParseError> {
        if self.peek_op() == Some(Op::Minus) {
            self.advance();
            let expr = self.parse_unary()?;
            return Ok(Expr::Unary {
                op: UnaryOp::Negate,
                expr: Box::new(expr),
            });
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Result<Expr, ParseError> {
        let Some(token) = self.peek().cloned() else {
            return Err(ParseError {
                line: self.last_line,
                message: "expected expression".into(),
            });
        };
        let line = token.line;
        let expr = match token.kind {
            TokenKind::LParen => {
                self.advance();
                self.parse_paren_expr(line)?
            }
            TokenKind::LBracket => {
                self.advance();
                match self.parse_bracket_items()? {
                    BracketItems::List(items) => Expr::ArrayLit(items),
                    BracketItems::Repeat(value, count) => Expr::ArrayRepeat {
                        line,
                        value: Box::new(value),
                        count: Box::new(count),
                    },
                }
            }
            TokenKind::Word(word) => {
                self.advance();
                self.parse_word_primary(word)?
            }
            TokenKind::FString(parts) => {
                self.advance();
                self.parse_fstring_parts(&parts, line)?
            }
            TokenKind::CmdSub => {
                self.advance();
                let mut words = Vec::new();
                loop {
                    let Some(next) = self.peek().cloned() else {
                        return Err(ParseError {
                            line,
                            message: "expected `)` to close `$(`".into(),
                        });
                    };
                    match next.kind {
                        TokenKind::Word(word) => {
                            self.advance();
                            words.push(word);
                        }
                        TokenKind::RParen => {
                            self.advance();
                            break;
                        }
                        TokenKind::Newline => {
                            return Err(ParseError {
                                line,
                                message: "expected `)` to close `$(`".into(),
                            });
                        }
                        _ => {
                            return Err(ParseError {
                                line: next.line,
                                message: "unexpected token inside `$(...)`".into(),
                            });
                        }
                    }
                }
                let mut words = words.into_iter();
                let Some(first) = words.next() else {
                    return Err(ParseError {
                        line,
                        message: "expected command inside `$(...)`".into(),
                    });
                };
                let name = self.word_to_arg(&first);
                let mut args = Vec::new();
                for word in words {
                    args.push(self.word_to_arg(&word));
                }
                Expr::Capture {
                    line,
                    name: Box::new(name),
                    args,
                }
            }
            TokenKind::RParen
            | TokenKind::LBrace
            | TokenKind::RBrace
            | TokenKind::RBracket
            | TokenKind::Comma
            | TokenKind::Semi
            | TokenKind::Newline => {
                return Err(ParseError {
                    line,
                    message: "expected expression".into(),
                });
            }
        };
        self.parse_postfix(expr, line)
    }

    fn parse_paren_expr(&mut self, line: usize) -> Result<Expr, ParseError> {
        self.skip_newlines();
        if matches!(self.peek().map(|t| &t.kind), Some(TokenKind::RParen)) {
            self.advance();
            return Ok(Expr::DictLit(Vec::new()));
        }
        let first = self.parse_expr()?;
        if self.peek_keyword() == Some(":") {
            self.advance();
            let value = self.parse_expr()?;
            let mut pairs = vec![(first, value)];
            while matches!(self.peek().map(|t| &t.kind), Some(TokenKind::Comma)) {
                self.advance();
                self.skip_newlines();
                if matches!(self.peek().map(|t| &t.kind), Some(TokenKind::RParen)) {
                    break;
                }
                let key = self.parse_expr()?;
                if self.peek_keyword() != Some(":") {
                    return Err(ParseError {
                        line: self.here(),
                        message: "expected `:` in dict literal".into(),
                    });
                }
                self.advance();
                let value = self.parse_expr()?;
                pairs.push((key, value));
            }
            self.expect("`)`", |kind| matches!(kind, TokenKind::RParen))?;
            return Ok(Expr::DictLit(pairs));
        }
        let _ = line;
        self.expect("`)`", |kind| matches!(kind, TokenKind::RParen))?;
        Ok(first)
    }

    fn parse_bracket_items(&mut self) -> Result<BracketItems, ParseError> {
        self.skip_newlines();
        if matches!(self.peek().map(|t| &t.kind), Some(TokenKind::RBracket)) {
            self.advance();
            return Ok(BracketItems::List(Vec::new()));
        }
        let first = self.parse_expr()?;
        match self.peek().map(|t| &t.kind) {
            Some(TokenKind::Semi) => {
                self.advance();
                let count = self.parse_expr()?;
                self.expect("`]`", |kind| matches!(kind, TokenKind::RBracket))?;
                Ok(BracketItems::Repeat(first, count))
            }
            Some(TokenKind::Comma) => {
                let mut items = vec![first];
                while matches!(self.peek().map(|t| &t.kind), Some(TokenKind::Comma)) {
                    self.advance();
                    self.skip_newlines();
                    if matches!(self.peek().map(|t| &t.kind), Some(TokenKind::RBracket)) {
                        break;
                    }
                    items.push(self.parse_expr()?);
                }
                self.expect("`]`", |kind| matches!(kind, TokenKind::RBracket))?;
                Ok(BracketItems::List(items))
            }
            _ => {
                self.expect("`]`", |kind| matches!(kind, TokenKind::RBracket))?;
                Ok(BracketItems::List(vec![first]))
            }
        }
    }

    fn parse_word_primary(&mut self, word: Word) -> Result<Expr, ParseError> {
        let line = word.line;

        if word.plain() == Some("Vec")
            && matches!(self.peek().map(|t| &t.kind), Some(TokenKind::LBracket))
        {
            self.advance();
            return match self.parse_bracket_items()? {
                BracketItems::List(items) => Ok(Expr::ListLit(items)),
                BracketItems::Repeat(value, count) => Ok(Expr::MethodCall {
                    line,
                    object: Box::new(Expr::ListLit(vec![value])),
                    method: "repeat".into(),
                    args: vec![count],
                }),
            };
        }

        if matches!(self.peek().map(|t| &t.kind), Some(TokenKind::LParen)) {
            self.advance();
            let args = self.parse_call_args()?;
            if let Some(text) = word.plain() {
                if let Some(rest) = text.strip_prefix('-')
                    && (is_ident(rest) || is_namespaced(rest))
                {
                    return Ok(Expr::Unary {
                        op: UnaryOp::Negate,
                        expr: Box::new(Expr::Call {
                            line,
                            name: self.interner.intern(rest),
                            args,
                        }),
                    });
                }
                if text.contains('.') {
                    let segments: Vec<&str> = text.split('.').collect();
                    if segments.len() >= 2 && segments.iter().all(|part| is_ident(part)) {
                        let mut object = Expr::Var(self.interner.intern(segments[0]));
                        for part in &segments[1..segments.len() - 1] {
                            object = Expr::Field {
                                line,
                                object: Box::new(object),
                                name: part.to_string(),
                            };
                        }
                        return Ok(Expr::MethodCall {
                            line,
                            object: Box::new(object),
                            method: segments.last().unwrap().to_string(),
                            args,
                        });
                    }
                }
                if is_ident(text) || is_namespaced(text) {
                    return Ok(Expr::Call {
                        line,
                        name: self.interner.intern(text),
                        args,
                    });
                }
            }
            if let Some(name) = word.var_name() {
                return Ok(Expr::Call {
                    line,
                    name: self.interner.intern(name),
                    args,
                });
            }
            if let [Part::Var(variable), Part::Text(tail)] = word.parts.as_slice() {
                if let Some(tail) = tail.strip_prefix('.') {
                    let segments: Vec<&str> = tail.split('.').collect();
                    if !segments.is_empty() && segments.iter().all(|part| is_ident(part)) {
                        let mut object = Expr::Var(self.interner.intern(variable));
                        for part in &segments[..segments.len() - 1] {
                            object = Expr::Field {
                                line,
                                object: Box::new(object),
                                name: part.to_string(),
                            };
                        }
                        return Ok(Expr::MethodCall {
                            line,
                            object: Box::new(object),
                            method: segments.last().unwrap().to_string(),
                            args,
                        });
                    }
                }
            }
            return Err(ParseError {
                line,
                message: format!("`{}` cannot be called", word.raw_text()),
            });
        }

        self.word_to_expr(&word)
    }

    fn field_chain(&mut self, base: Expr, tail: &str, line: usize) -> Expr {
        let mut expr = base;
        for part in tail.split('.') {
            if !part.is_empty() {
                expr = Expr::Field {
                    line,
                    object: Box::new(expr),
                    name: part.to_string(),
                };
            }
        }
        expr
    }

    fn dotted_ident_expr(&mut self, text: &str, line: usize) -> Option<Expr> {
        let segments: Vec<&str> = text.split('.').collect();
        if segments.len() < 2 || !segments.iter().all(|part| is_ident(part)) {
            return None;
        }
        let base = Expr::Var(self.interner.intern(segments[0]));
        Some(self.field_chain(base, &segments[1..].join("."), line))
    }

    fn parse_call_args(&mut self) -> Result<Vec<Expr>, ParseError> {
        let mut args = Vec::new();
        self.skip_newlines();
        if matches!(self.peek().map(|t| &t.kind), Some(TokenKind::RParen)) {
            self.advance();
            return Ok(args);
        }
        loop {
            args.push(self.parse_expr()?);
            self.skip_newlines();
            match self.peek().map(|t| &t.kind) {
                Some(TokenKind::Comma) => {
                    self.advance();
                    self.skip_newlines();
                    if matches!(self.peek().map(|t| &t.kind), Some(TokenKind::RParen)) {
                        self.advance();
                        break;
                    }
                }
                Some(TokenKind::RParen) => {
                    self.advance();
                    break;
                }
                _ => {
                    return Err(ParseError {
                        line: self.here(),
                        message: "expected `,` or `)` in arguments".into(),
                    });
                }
            }
        }
        Ok(args)
    }

    fn parse_postfix(&mut self, mut expr: Expr, line: usize) -> Result<Expr, ParseError> {
        loop {
            match self.peek().map(|t| &t.kind) {
                Some(TokenKind::LBracket) => {
                    self.advance();
                    let index = self.parse_expr()?;
                    self.expect("`]` after the index", |kind| {
                        matches!(kind, TokenKind::RBracket)
                    })?;
                    expr = Expr::Index {
                        line,
                        object: Box::new(expr),
                        index: Box::new(index),
                    };
                }
                Some(TokenKind::Word(word)) => {
                    let Some(tail) = word.plain().and_then(|text| text.strip_prefix('.')) else {
                        break;
                    };
                    let segments: Vec<String> =
                        tail.split('.').map(str::to_string).collect();
                    if segments.is_empty() || !segments.iter().all(|part| is_ident(part)) {
                        break;
                    }
                    if matches!(self.peek_at(1).map(|t| &t.kind), Some(TokenKind::LParen)) {
                        self.advance();
                        self.advance();
                        let args = self.parse_call_args()?;
                        let method = segments.last().unwrap().clone();
                        for part in &segments[..segments.len() - 1] {
                            expr = Expr::Field {
                                line,
                                object: Box::new(expr),
                                name: part.clone(),
                            };
                        }
                        expr = Expr::MethodCall {
                            line,
                            object: Box::new(expr),
                            method,
                            args,
                        };
                    } else {
                        self.advance();
                        for part in segments {
                            expr = Expr::Field {
                                line,
                                object: Box::new(expr),
                                name: part,
                            };
                        }
                    }
                }
                _ => break,
            }
        }
        Ok(expr)
    }
}
