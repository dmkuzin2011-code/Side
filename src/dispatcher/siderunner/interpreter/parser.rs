use std::fmt;

use super::ast::{BinaryOp, Expr, Stmt, UnaryOp};
use super::lexer::{Part, Token, TokenKind, Word, lex};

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

fn word_to_arg(word: &Word) -> Expr {
    match word.parts.as_slice() {
        [Part::Text(text)] => Expr::Str(text.clone()),
        [Part::Var(name)] => Expr::Var(name.clone()),
        parts => Expr::Template(parts.to_vec()),
    }
}

fn word_to_expr(word: &Word) -> Result<Expr, ParseError> {
    if !word.quoted {
        // `!x` / `!$x` written without a space before the operand
        let negated = match word.parts.first() {
            Some(Part::Text(text)) => text.strip_prefix('!'),
            _ => None,
        };
        if let Some(rest) = negated {
            let parts: Vec<Part> = if rest.is_empty() {
                word.parts[1..].to_vec()
            } else {
                let mut parts = word.parts.clone();
                parts[0] = Part::Text(rest.to_string());
                parts
            };
            if !parts.is_empty() {
                let inner = word_to_expr(&Word {
                    parts,
                    quoted: false,
                    line: word.line,
                })?;
                return Ok(Expr::Unary {
                    op: UnaryOp::Not,
                    expr: Box::new(inner),
                });
            }
        }
    }
    if let Some(name) = word.var_name() {
        return Ok(Expr::Var(name.to_string()));
    }
    if let Some(text) = word.plain() {
        if text == "true" {
            return Ok(Expr::Bool(true));
        }
        if text == "false" {
            return Ok(Expr::Bool(false));
        }
        if let Ok(number) = text.parse::<i64>() {
            return Ok(Expr::Int(number));
        }
        if text.contains('.')
            && let Ok(number) = text.parse::<f64>()
        {
            return Ok(Expr::Float(number));
        }
        if is_ident(text) {
            return Ok(Expr::Var(text.to_string()));
        }
        return Err(ParseError {
            line: word.line,
            message: format!("unexpected `{text}` in expression"),
        });
    }
    match word.parts.as_slice() {
        [Part::Text(text)] => Ok(Expr::Str(text.clone())),
        parts => Ok(Expr::Template(parts.to_vec())),
    }
}

fn binary(op: BinaryOp, left: Expr, right: Expr) -> Expr {
    Expr::Binary {
        op,
        left: Box::new(left),
        right: Box::new(right),
    }
}

pub fn parse(source: &str) -> Result<Vec<Stmt>, ParseError> {
    let tokens = lex(source)?;
    let mut parser = Parser {
        tokens,
        pos: 0,
        last_line: 1,
    };
    let program = parser.parse_block()?;
    if let Some(token) = parser.peek() {
        let found = match &token.kind {
            TokenKind::Word(word) => format!("`{}`", word.raw_text()),
            TokenKind::LParen => "`(`".into(),
            TokenKind::RParen => "`)`".into(),
            TokenKind::LBrace => "`{`".into(),
            TokenKind::RBrace => "`}`".into(),
            TokenKind::LBracket => "`[`".into(),
            TokenKind::RBracket => "`]`".into(),
            TokenKind::Newline => "newline".into(),
        };
        return Err(ParseError {
            line: token.line,
            message: format!("unexpected {found}"),
        });
    }
    Ok(program)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    last_line: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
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

    fn expect_line_end(&mut self) -> Result<(), ParseError> {
        let next = self
            .peek()
            .map(|t| (t.line, matches!(t.kind, TokenKind::Newline)));
        match next {
            None => Ok(()),
            Some((_, true)) => {
                self.advance();
                Ok(())
            }
            Some((line, false)) => Err(ParseError {
                line,
                message: "expected end of line".into(),
            }),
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

    fn peek_op(&self) -> Option<Op> {
        word_op(self.peek_plain()?)
    }

    /// Parses statements until EOF or a closing `}` (left unconsumed)
    fn parse_block(&mut self) -> Result<Vec<Stmt>, ParseError> {
        let mut stmts = Vec::new();
        loop {
            self.skip_newlines();
            let Some(token) = self.peek() else { break };
            match &token.kind {
                TokenKind::Word(_) => {}
                TokenKind::RBrace => break,
                _ => {
                    return Err(ParseError {
                        line: token.line,
                        message: "unexpected token".into(),
                    });
                }
            }
            if self.peek_plain().and_then(|w| w.plain()) == Some("else") {
                break;
            }
            stmts.push(self.parse_stmt()?);
        }
        Ok(stmts)
    }

    fn parse_stmt(&mut self) -> Result<Stmt, ParseError> {
        let line = self.here();
        let keyword = self.peek_plain().and_then(|w| w.plain()).map(str::to_string);
        match keyword.as_deref() {
            Some("if") => {
                self.advance();
                self.parse_if(line)
            }
            Some("while") => {
                self.advance();
                self.parse_while(line)
            }
            Some("set") => {
                self.advance();
                self.parse_set(line)
            }
            _ => self.parse_command(line),
        }
    }

    fn parse_command(&mut self, line: usize) -> Result<Stmt, ParseError> {
        let mut words = Vec::new();
        while let Some(token) = self.peek() {
            match &token.kind {
                TokenKind::Word(word) => {
                    let word = word.clone();
                    self.advance();
                    words.push(word);
                }
                TokenKind::Newline => {
                    self.advance();
                    break;
                }
                _ => {
                    return Err(ParseError {
                        line: token.line,
                        message: "unexpected `{`, `}`, `[`, `]`, `(` or `)` in command arguments"
                            .into(),
                    });
                }
            }
        }
        let mut words = words.into_iter();
        let name = word_to_arg(&words.next().expect("command has at least one word"));
        let args = words.map(|word| word_to_arg(&word)).collect();
        Ok(Stmt::Command { line, name, args })
    }

    fn parse_set(&mut self, line: usize) -> Result<Stmt, ParseError> {
        let Some(token) = self.peek().cloned() else {
            return Err(ParseError {
                line,
                message: "expected variable name after `set`".into(),
            });
        };
        let name = match &token.kind {
            TokenKind::Word(word) => word
                .plain()
                .filter(|text| is_ident(text))
                .map(str::to_string),
            _ => None,
        }
        .ok_or_else(|| ParseError {
            line: token.line,
            message: "expected variable name after `set`".into(),
        })?;
        self.advance();

        if self.peek_op() != Some(Op::Assign) {
            return Err(ParseError {
                line: self.here(),
                message: "expected `=` after variable name".into(),
            });
        }
        self.advance();

        let value = self.parse_expr()?;
        self.expect_line_end()?;
        Ok(Stmt::Set { line, name, value })
    }

    /// Parses `[ <condition> ] {` followed by the block body
    fn parse_condition_block(&mut self) -> Result<(Expr, Vec<Stmt>), ParseError> {
        self.expect("`[`", |kind| matches!(kind, TokenKind::LBracket))?;
        let condition = self.parse_expr()?;
        self.expect("`]` to close the condition", |kind| {
            matches!(kind, TokenKind::RBracket)
        })?;
        self.expect("`{` to open the block", |kind| {
            matches!(kind, TokenKind::LBrace)
        })?;
        self.expect_line_end()?;
        let body = self.parse_block()?;
        Ok((condition, body))
    }

    fn expect_block_close(&mut self, opener: &str, line: usize) -> Result<(), ParseError> {
        match self.peek() {
            Some(Token {
                kind: TokenKind::RBrace,
                ..
            }) => {
                self.advance();
            }
            _ => {
                return Err(ParseError {
                    line: self.here(),
                    message: format!("expected `}}` to close `{opener}` from line {line}"),
                });
            }
        }
        match self.peek() {
            None => Ok(()),
            Some(token) if matches!(token.kind, TokenKind::Newline) => {
                self.skip_newlines();
                Ok(())
            }
            Some(token) => Err(ParseError {
                line: token.line,
                message: "expected end of line after `}`".into(),
            }),
        }
    }

    fn parse_if(&mut self, line: usize) -> Result<Stmt, ParseError> {
        let (condition, body) = self.parse_condition_block()?;
        let mut branches = vec![(condition, body)];
        let mut else_body = None;

        loop {
            let close_line = self.here();
            if !matches!(self.peek().map(|t| &t.kind), Some(TokenKind::RBrace)) {
                return Err(ParseError {
                    line: close_line,
                    message: format!("expected `}}` to close `if` from line {line}"),
                });
            }
            self.advance();
            self.skip_newlines();

            let Some(token) = self.peek() else { break };
            let TokenKind::Word(word) = &token.kind else { break };
            if word.plain() != Some("else") {
                if token.line == close_line {
                    return Err(ParseError {
                        line: token.line,
                        message: format!(
                            "unexpected `{}` after `}}`: expected end of line",
                            word.raw_text()
                        ),
                    });
                }
                break;
            }

            let else_line = token.line;
            self.advance();
            if self.peek_plain().and_then(|w| w.plain()) == Some("if") {
                self.advance();
                let (condition, body) = self.parse_condition_block()?;
                branches.push((condition, body));
                continue;
            }

            self.expect("`{`", |kind| matches!(kind, TokenKind::LBrace))?;
            self.expect_line_end()?;
            else_body = Some(self.parse_block()?);
            self.expect_block_close("else", else_line)?;
            break;
        }

        Ok(Stmt::If {
            line,
            branches,
            else_body,
        })
    }

    fn parse_while(&mut self, line: usize) -> Result<Stmt, ParseError> {
        let (condition, body) = self.parse_condition_block()?;
        self.expect_block_close("while", line)?;
        Ok(Stmt::While { line, condition, body })
    }

    fn parse_expr(&mut self) -> Result<Expr, ParseError> {
        self.parse_or()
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
        match token.kind {
            TokenKind::LParen => {
                self.advance();
                let expr = self.parse_expr()?;
                self.expect("`)`", |kind| matches!(kind, TokenKind::RParen))?;
                Ok(expr)
            }
            TokenKind::Word(word) => {
                self.advance();
                word_to_expr(&word)
            }
            TokenKind::RParen
            | TokenKind::LBrace
            | TokenKind::RBrace
            | TokenKind::LBracket
            | TokenKind::RBracket
            | TokenKind::Newline => Err(ParseError {
                line: token.line,
                message: "expected expression".into(),
            }),
        }
    }
}
