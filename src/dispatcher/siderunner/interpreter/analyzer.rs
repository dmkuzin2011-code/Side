//! Static safety checks for `.side` programs (`side analyze`, `side run --strict`).
//!
//! The analyzer walks the AST before execution and reports places that are
//! likely to fail at runtime: unchecked `unwrap()`, conversions that can fail,
//! divisions without a zero check, `File.read()` without `exists()`, and
//! unreachable statements.

use std::collections::HashSet;
use std::fmt;

use super::ast::{
    BinaryOp, Expr, FStringPart, LValue, Pattern, Program, Stmt, Symbol, UnaryOp,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Warning {
    pub line: usize,
    pub rule: &'static str,
    pub message: String,
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} [{}]", self.message, self.rule)
    }
}

#[derive(Clone, Default)]
struct Context {
    /// Variables whose Result/Option is known to be safe to unwrap
    checked: HashSet<Symbol>,
    /// Variables compared with zero in an enclosing condition
    zero_checked: HashSet<Symbol>,
    /// Path expressions passed to `exists(...)` in the current scope
    exists_paths: Vec<Expr>,
}

pub fn analyze(program: &Program) -> Vec<Warning> {
    let mut analyzer = Analyzer {
        program,
        warnings: Vec::new(),
    };
    let mut context = Context::default();
    analyzer.stmts(&program.stmts, &mut context);
    analyzer.warnings.sort_by_key(|warning| warning.line);
    analyzer.warnings.dedup();
    analyzer.warnings
}

struct Analyzer<'a> {
    program: &'a Program,
    warnings: Vec<Warning>,
}

impl<'a> Analyzer<'a> {
    fn name(&self, symbol: Symbol) -> &str {
        self.program.interner.name(symbol)
    }

    fn warn(&mut self, line: usize, rule: &'static str, message: impl Into<String>) {
        self.warnings.push(Warning {
            line,
            rule,
            message: message.into(),
        });
    }

    fn stmts(&mut self, stmts: &[Stmt], ctx: &mut Context) {
        let mut terminated = false;
        for stmt in stmts {
            if terminated {
                self.warn(
                    stmt_line(stmt),
                    "unreachable",
                    "unreachable code after return/break/continue/exit",
                );
                break;
            }
            self.stmt(stmt, ctx);
            if terminates(stmt) {
                terminated = true;
            }
        }
    }

    fn stmt(&mut self, stmt: &Stmt, ctx: &mut Context) {
        match stmt {
            Stmt::Command { line, name, args } => {
                self.expr(name, ctx, *line);
                for arg in args {
                    self.expr(arg, ctx, *line);
                }
            }
            Stmt::Set {
                line, target, value, ..
            } => {
                match target {
                    LValue::Index { object, index } => {
                        self.expr(object, ctx, *line);
                        self.expr(index, ctx, *line);
                    }
                    LValue::Field { object, .. } => self.expr(object, ctx, *line),
                    LValue::Var(_) => {}
                }
                self.expr(value, ctx, *line);
            }
            Stmt::Struct { line, fields, .. } => {
                for field in fields {
                    if let Some(default) = &field.default {
                        self.expr(default, ctx, *line);
                    }
                }
            }
            Stmt::Go { line, args, .. } => {
                for arg in args {
                    self.expr(arg, ctx, *line);
                }
            }
            Stmt::ExprStmt { line, expr } => self.expr(expr, ctx, *line),
            Stmt::If {
                line,
                branches,
                else_body,
            } => {
                for (condition, body) in branches {
                    self.expr(condition, ctx, *line);
                    let mut inner = ctx.clone();
                    self.collect_true_guards(condition, &mut inner);
                    self.stmts(body, &mut inner);
                }
                for (condition, body) in branches {
                    if body.last().is_some_and(terminates) {
                        self.collect_false_guards(condition, ctx);
                    }
                }
                if let Some(body) = else_body {
                    self.stmts(body, ctx);
                }
            }
            Stmt::While {
                line,
                condition,
                body,
            } => {
                self.expr(condition, ctx, *line);
                let mut inner = ctx.clone();
                self.collect_true_guards(condition, &mut inner);
                self.stmts(body, &mut inner);
            }
            Stmt::For {
                line,
                iterable,
                body,
                ..
            } => {
                self.expr(iterable, ctx, *line);
                self.stmts(body, ctx);
            }
            Stmt::Switch {
                line,
                subject,
                cases,
                else_body,
            } => {
                self.expr(subject, ctx, *line);
                for (case_line, values, body) in cases {
                    for value in values {
                        self.expr(value, ctx, *case_line);
                    }
                    self.stmts(body, ctx);
                }
                if let Some(body) = else_body {
                    self.stmts(body, ctx);
                }
            }
            Stmt::Match {
                line,
                subject,
                arms,
                else_body,
            } => {
                self.expr(subject, ctx, *line);
                for (arm_line, pattern, body) in arms {
                    let mut inner = ctx.clone();
                    if pattern_variable(pattern).is_some()
                        && let Expr::Var(subject_symbol) = subject
                    {
                        inner.checked.insert(*subject_symbol);
                    }
                    if let Pattern::Literal(value) = pattern {
                        self.expr(value, ctx, *arm_line);
                    }
                    self.stmts(body, &mut inner);
                }
                if let Some(body) = else_body {
                    self.stmts(body, ctx);
                }
            }
            Stmt::Function { body, .. } => {
                let mut fresh = Context::default();
                self.stmts(body, &mut fresh);
            }
            Stmt::Extern { .. } => {}
            Stmt::Try {
                body,
                catch_var,
                catch_body,
                ..
            } => {
                self.stmts(body, ctx);
                let mut inner = ctx.clone();
                inner.checked.remove(catch_var);
                self.stmts(catch_body, &mut inner);
            }
            Stmt::Return { line, value } => {
                if let Some(value) = value {
                    self.expr(value, ctx, *line);
                }
            }
            Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Exit { .. } => {}
        }
    }

    fn expr(&mut self, expr: &Expr, ctx: &mut Context, line: usize) {
        match expr {
            Expr::Int(_) | Expr::Float(_) | Expr::Str(_) | Expr::Bool(_) | Expr::Var(_) => {}
            Expr::Template(_) => {}
            Expr::Field { line, object, .. } => self.expr(object, ctx, *line),
            Expr::FString(parts) => {
                for part in parts {
                    if let FStringPart::Expr(expr) = part {
                        self.expr(expr, ctx, line);
                    }
                }
            }
            Expr::Capture { line, name, args } => {
                self.expr(name, ctx, *line);
                for arg in args {
                    self.expr(arg, ctx, *line);
                }
            }
            Expr::ArrayLit(items) | Expr::ListLit(items) => {
                for item in items {
                    self.expr(item, ctx, line);
                }
            }
            Expr::ArrayRepeat {
                line,
                value,
                count,
            } => {
                self.expr(value, ctx, *line);
                self.expr(count, ctx, *line);
            }
            Expr::DictLit(pairs) => {
                for (key, value) in pairs {
                    self.expr(key, ctx, line);
                    self.expr(value, ctx, line);
                }
            }
            Expr::Range { line, start, end } => {
                self.expr(start, ctx, *line);
                self.expr(end, ctx, *line);
            }
            Expr::Index {
                line,
                object,
                index,
            } => {
                self.expr(object, ctx, *line);
                self.expr(index, ctx, *line);
            }
            Expr::Call {
                line,
                name,
                args,
            } => {
                for arg in args {
                    self.expr(arg, ctx, *line);
                }
                let function = self.name(*name).to_string();
                if function == "exists"
                    && let Some(path) = args.first()
                {
                    ctx.exists_paths.push(path.clone());
                }
                self.check_conversion(*line, &function, args);
            }
            Expr::MethodCall {
                line,
                object,
                method,
                args,
            } => {
                self.expr(object, ctx, *line);
                for arg in args {
                    self.expr(arg, ctx, *line);
                }
                if method == "unwrap" && args.is_empty() {
                    match &**object {
                        Expr::Var(symbol) => {
                            if !ctx.checked.contains(symbol) {
                                let name = self.name(*symbol).to_string();
                                self.warn(
                                    *line,
                                    "unwrap",
                                    format!(
                                        "unwrap() on `{name}` without an is_ok()/is_some() check; use match or unwrap_or"
                                    ),
                                );
                            }
                        }
                        _ => self.warn(
                            *line,
                            "unwrap",
                            "unwrap() on an unchecked result; use match or unwrap_or",
                        ),
                    }
                }
                if method == "read" && args.is_empty() {
                    self.check_file_read(*line, object, ctx);
                }
            }
            Expr::Unary { expr, .. } => self.expr(expr, ctx, line),
            Expr::Binary { op, left, right } => {
                self.expr(left, ctx, line);
                self.expr(right, ctx, line);
                if matches!(op, BinaryOp::Divide | BinaryOp::Modulo) {
                    self.check_divisor(line, right, ctx);
                }
            }
        }
    }

    fn check_conversion(&mut self, line: usize, function: &str, args: &[Expr]) {
        let is_int = matches!(
            function,
            "int"
                | "int8"
                | "int16"
                | "int32"
                | "int64"
                | "uint8"
                | "uint16"
                | "uint32"
                | "uint64"
        );
        let is_float = matches!(function, "float" | "float32");
        if !is_int && !is_float {
            return;
        }
        let Some(argument) = args.first() else {
            return;
        };
        match argument {
            Expr::Int(_) | Expr::Float(_) | Expr::Bool(_) => {}
            Expr::Str(symbol) => {
                let text = self.name(*symbol).trim().to_string();
                let valid = if is_int {
                    text.parse::<i64>().is_ok()
                } else {
                    text.parse::<f64>().is_ok()
                };
                if !valid {
                    self.warn(
                        line,
                        "conversion",
                        format!(
                            "{function}(\"{text}\") will always fail: not a numeric literal"
                        ),
                    );
                }
            }
            Expr::Var(symbol) => {
                let name = self.name(*symbol).to_string();
                let suggestion = if is_int { "try_int" } else { "try_float" };
                self.warn(
                    line,
                    "conversion",
                    format!(
                        "{function}(${name}) may fail at runtime on non-numeric input; use {suggestion}(${name}) or validate with regex_match first"
                    ),
                );
            }
            Expr::Call {
                line: call_line,
                name,
                ..
            } if self.name(*name) == "input" => {
                let suggestion = if is_int { "try_int" } else { "try_float" };
                self.warn(
                    *call_line,
                    "conversion",
                    format!(
                        "{function}(input(...)) may fail on non-numeric input; use {suggestion}(input(...))"
                    ),
                );
            }
            _ => {
                let suggestion = if is_int { "try_int" } else { "try_float" };
                self.warn(
                    line,
                    "conversion",
                    format!(
                        "{function}(...) may fail at runtime on non-numeric input; use {suggestion}(...) or validate first"
                    ),
                );
            }
        }
    }

    fn check_divisor(&mut self, line: usize, divisor: &Expr, ctx: &Context) {
        match divisor {
            Expr::Int(0) => self.warn(line, "division", "division by zero: divisor is 0"),
            Expr::Float(value) if *value == 0.0 => {
                self.warn(line, "division", "division by zero: divisor is 0.0");
            }
            Expr::Int(_) | Expr::Float(_) => {}
            Expr::Var(symbol) => {
                if !ctx.zero_checked.contains(symbol) {
                    let name = self.name(*symbol).to_string();
                    self.warn(
                        line,
                        "division",
                        format!("possible division by zero: check `${name} != 0` first"),
                    );
                }
            }
            _ => self.warn(
                line,
                "division",
                "possible division by zero: divisor is not a non-zero literal",
            ),
        }
    }

    fn check_file_read(&mut self, line: usize, object: &Expr, ctx: &Context) {
        if let Expr::Call { name, args, .. } = object
            && self.name(*name) == "File"
            && let Some(path) = args.first()
        {
            if !ctx.exists_paths.contains(path) {
                self.warn(
                    line,
                    "file",
                    "read() on a File without an exists(path) check; reading a missing file fails at runtime",
                );
            }
            return;
        }
        if ctx.exists_paths.is_empty() {
            self.warn(
                line,
                "file",
                "read() without an exists(path) check; reading a missing file fails at runtime",
            );
        }
    }
}

impl Analyzer<'_> {
    fn collect_true_guards(&self, expr: &Expr, ctx: &mut Context) {
        match expr {
            Expr::Binary {
                op: BinaryOp::And | BinaryOp::Or,
                left,
                right,
            } => {
                self.collect_true_guards(left, ctx);
                self.collect_true_guards(right, ctx);
            }
            Expr::Unary {
                op: UnaryOp::Not,
                expr,
            } => self.collect_false_guards(expr, ctx),
            Expr::MethodCall {
                object,
                method,
                args,
                ..
            } if args.is_empty() => {
                if matches!(method.as_str(), "is_ok" | "is_some")
                    && let Expr::Var(symbol) = &**object
                {
                    ctx.checked.insert(*symbol);
                }
            }
            Expr::Binary {
                op: BinaryOp::Eq | BinaryOp::NotEq,
                left,
                right,
            } => collect_zero_guards(left, right, ctx),
            Expr::Call { name, args, .. }
                if self.name(*name) == "exists" && args.len() == 1 =>
            {
                if let Some(path) = args.first() {
                    ctx.exists_paths.push(path.clone());
                }
            }
            _ => {}
        }
    }

    fn collect_false_guards(&self, expr: &Expr, ctx: &mut Context) {
        match expr {
            Expr::Unary {
                op: UnaryOp::Not,
                expr,
            } => self.collect_true_guards(expr, ctx),
            Expr::MethodCall {
                object,
                method,
                args,
                ..
            } if args.is_empty() => {
                if matches!(method.as_str(), "is_err" | "is_none")
                    && let Expr::Var(symbol) = &**object
                {
                    ctx.checked.insert(*symbol);
                }
            }
            Expr::Binary {
                op: BinaryOp::Eq | BinaryOp::NotEq,
                left,
                right,
            } => collect_zero_guards(left, right, ctx),
            _ => {}
        }
    }
}


fn pattern_variable(pattern: &Pattern) -> Option<Symbol> {
    match pattern {
        Pattern::Ok(symbol) | Pattern::Err(symbol) | Pattern::Some(symbol) => Some(*symbol),
        Pattern::None | Pattern::Literal(_) => None,
    }
}

fn terminates(stmt: &Stmt) -> bool {
    matches!(
        stmt,
        Stmt::Return { .. } | Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Exit { .. }
    )
}

fn stmt_line(stmt: &Stmt) -> usize {
    match stmt {
        Stmt::Command { line, .. }
        | Stmt::Set { line, .. }
        | Stmt::ExprStmt { line, .. }
        | Stmt::If { line, .. }
        | Stmt::While { line, .. }
        | Stmt::For { line, .. }
        | Stmt::Switch { line, .. }
        | Stmt::Match { line, .. }
        | Stmt::Function { line, .. }
        | Stmt::Struct { line, .. }
        | Stmt::Go { line, .. }
        | Stmt::Extern { line, .. }
        | Stmt::Try { line, .. }
        | Stmt::Return { line, .. }
        | Stmt::Break { line }
        | Stmt::Continue { line }
        | Stmt::Exit { line } => *line,
    }
}

fn collect_zero_guards(left: &Expr, right: &Expr, ctx: &mut Context) {
    match (left, right) {
        (Expr::Var(symbol), Expr::Int(0)) | (Expr::Int(0), Expr::Var(symbol)) => {
            ctx.zero_checked.insert(*symbol);
        }
        (Expr::Var(symbol), Expr::Float(value)) | (Expr::Float(value), Expr::Var(symbol))
            if *value == 0.0 =>
        {
            ctx.zero_checked.insert(*symbol);
        }
        _ => {}
    }
}
