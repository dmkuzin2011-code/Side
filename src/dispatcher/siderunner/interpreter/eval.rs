use std::cmp::Ordering;
use std::collections::HashMap;
use std::fmt;

use super::ast::{BinaryOp, Expr, Stmt, UnaryOp};
use super::lexer::Part;
use super::value::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeError {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Line [{}]: {}", self.line, self.message)
    }
}

impl std::error::Error for RuntimeError {}

pub trait CommandRunner {
    fn run(&mut self, line: usize, name: &str, args: &[String]) -> Result<(), String>;
}

pub fn execute(program: &[Stmt], runner: &mut dyn CommandRunner) -> Result<(), RuntimeError> {
    let mut interpreter = Interpreter {
        runner,
        variables: HashMap::new(),
    };
    interpreter.exec_block(program)
}

struct Interpreter<'a> {
    runner: &'a mut dyn CommandRunner,
    variables: HashMap<String, Value>,
}

impl Interpreter<'_> {
    fn exec_block(&mut self, stmts: &[Stmt]) -> Result<(), RuntimeError> {
        for stmt in stmts {
            self.exec_stmt(stmt)?;
        }
        Ok(())
    }

    fn exec_stmt(&mut self, stmt: &Stmt) -> Result<(), RuntimeError> {
        match stmt {
            Stmt::Set { line, name, value } => {
                let value = self.eval(value, *line)?;
                self.variables.insert(name.clone(), value);
                Ok(())
            }
            Stmt::If {
                line,
                branches,
                else_body,
            } => {
                for (condition, body) in branches {
                    if self.eval(condition, *line)?.truthy() {
                        return self.exec_block(body);
                    }
                }
                if let Some(body) = else_body {
                    return self.exec_block(body);
                }
                Ok(())
            }
            Stmt::While {
                line,
                condition,
                body,
            } => {
                while self.eval(condition, *line)?.truthy() {
                    self.exec_block(body)?;
                }
                Ok(())
            }
            Stmt::Command { line, name, args } => {
                let name = self.eval_string(name, *line)?;
                let mut values = Vec::with_capacity(args.len());
                for arg in args {
                    values.push(self.eval_string(arg, *line)?);
                }
                if name == "print" {
                    println!("{}", values.join(" "));
                    return Ok(());
                }
                self.runner
                    .run(*line, &name, &values)
                    .map_err(|message| RuntimeError {
                        line: *line,
                        message,
                    })
            }
        }
    }

    fn eval_string(&self, expr: &Expr, line: usize) -> Result<String, RuntimeError> {
        Ok(self.eval(expr, line)?.to_text())
    }

    fn lookup(&self, name: &str, line: usize) -> Result<Value, RuntimeError> {
        self.variables
            .get(name)
            .cloned()
            .ok_or_else(|| RuntimeError {
                line,
                message: format!("undefined variable `{name}`"),
            })
    }

    fn interpolate(&self, parts: &[Part], line: usize) -> Result<String, RuntimeError> {
        let mut out = String::new();
        for part in parts {
            match part {
                Part::Text(text) => out.push_str(text),
                Part::Var(name) => out.push_str(&self.lookup(name, line)?.to_text()),
            }
        }
        Ok(out)
    }

    fn eval(&self, expr: &Expr, line: usize) -> Result<Value, RuntimeError> {
        match expr {
            Expr::Int(n) => Ok(Value::Int(*n)),
            Expr::Float(f) => Ok(Value::Float(*f)),
            Expr::Bool(b) => Ok(Value::Bool(*b)),
            Expr::Str(s) => Ok(Value::Str(s.clone())),
            Expr::Var(name) => self.lookup(name, line),
            Expr::Template(parts) => Ok(Value::Str(self.interpolate(parts, line)?)),
            Expr::Unary { op, expr } => {
                let value = self.eval(expr, line)?;
                match op {
                    UnaryOp::Not => Ok(Value::Bool(!value.truthy())),
                    UnaryOp::Negate => match value {
                        Value::Int(n) => Ok(Value::Int(-n)),
                        Value::Float(f) => Ok(Value::Float(-f)),
                        other => Err(RuntimeError {
                            line,
                            message: format!("cannot negate {}", other.type_name()),
                        }),
                    },
                }
            }
            Expr::Binary { op, left, right } => match op {
                BinaryOp::And => {
                    if !self.eval(left, line)?.truthy() {
                        return Ok(Value::Bool(false));
                    }
                    Ok(Value::Bool(self.eval(right, line)?.truthy()))
                }
                BinaryOp::Or => {
                    if self.eval(left, line)?.truthy() {
                        return Ok(Value::Bool(true));
                    }
                    Ok(Value::Bool(self.eval(right, line)?.truthy()))
                }
                _ => {
                    let left = self.eval(left, line)?;
                    let right = self.eval(right, line)?;
                    apply_binary(*op, left, right, line)
                }
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum Arith {
    Add,
    Subtract,
    Multiply,
    Divide,
    Modulo,
}

impl Arith {
    fn verb(self) -> &'static str {
        match self {
            Arith::Add => "add",
            Arith::Subtract => "subtract",
            Arith::Multiply => "multiply",
            Arith::Divide => "divide",
            Arith::Modulo => "modulo",
        }
    }
}

fn numeric_pair(left: &Value, right: &Value) -> Option<(f64, f64)> {
    match (left, right) {
        (Value::Int(a), Value::Int(b)) => Some((*a as f64, *b as f64)),
        (Value::Int(a), Value::Float(b)) => Some((*a as f64, *b)),
        (Value::Float(a), Value::Int(b)) => Some((*a, *b as f64)),
        (Value::Float(a), Value::Float(b)) => Some((*a, *b)),
        _ => None,
    }
}

fn values_equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Str(a), Value::Str(b)) => a == b,
        (Value::Bool(a), Value::Bool(b)) => a == b,
        _ => match numeric_pair(left, right) {
            Some((a, b)) => a == b,
            None => false,
        },
    }
}

fn arithmetic(op: Arith, left: Value, right: Value, line: usize) -> Result<Value, RuntimeError> {
    if let (Value::Int(a), Value::Int(b)) = (&left, &right) {
        let (a, b) = (*a, *b);
        return match op {
            Arith::Add => Ok(Value::Int(a + b)),
            Arith::Subtract => Ok(Value::Int(a - b)),
            Arith::Multiply => Ok(Value::Int(a * b)),
            Arith::Divide => {
                if b == 0 {
                    Err(division_by_zero(line, "division"))
                } else {
                    Ok(Value::Int(a / b))
                }
            }
            Arith::Modulo => {
                if b == 0 {
                    Err(division_by_zero(line, "modulo"))
                } else {
                    Ok(Value::Int(a % b))
                }
            }
        };
    }

    let Some((a, b)) = numeric_pair(&left, &right) else {
        return Err(type_error(op.verb(), &left, &right, line));
    };
    let value = match op {
        Arith::Add => a + b,
        Arith::Subtract => a - b,
        Arith::Multiply => a * b,
        Arith::Divide => {
            if b == 0.0 {
                return Err(division_by_zero(line, "division"));
            }
            a / b
        }
        Arith::Modulo => {
            if b == 0.0 {
                return Err(division_by_zero(line, "modulo"));
            }
            a % b
        }
    };
    Ok(Value::Float(value))
}

fn apply_binary(
    op: BinaryOp,
    left: Value,
    right: Value,
    line: usize,
) -> Result<Value, RuntimeError> {
    match op {
        BinaryOp::Eq => Ok(Value::Bool(values_equal(&left, &right))),
        BinaryOp::NotEq => Ok(Value::Bool(!values_equal(&left, &right))),
        BinaryOp::Add => {
            if let (Value::Str(a), Value::Str(b)) = (&left, &right) {
                return Ok(Value::Str(format!("{a}{b}")));
            }
            arithmetic(Arith::Add, left, right, line)
        }
        BinaryOp::Subtract => arithmetic(Arith::Subtract, left, right, line),
        BinaryOp::Multiply => arithmetic(Arith::Multiply, left, right, line),
        BinaryOp::Divide => arithmetic(Arith::Divide, left, right, line),
        BinaryOp::Modulo => arithmetic(Arith::Modulo, left, right, line),
        BinaryOp::Lt => compare_order(&left, &right, line, Ordering::is_lt),
        BinaryOp::LtEq => compare_order(&left, &right, line, Ordering::is_le),
        BinaryOp::Gt => compare_order(&left, &right, line, Ordering::is_gt),
        BinaryOp::GtEq => compare_order(&left, &right, line, Ordering::is_ge),
        BinaryOp::And | BinaryOp::Or => unreachable!("short-circuit ops are evaluated in eval"),
    }
}

fn compare_order(
    left: &Value,
    right: &Value,
    line: usize,
    test: fn(Ordering) -> bool,
) -> Result<Value, RuntimeError> {
    if let (Value::Str(a), Value::Str(b)) = (left, right) {
        return Ok(Value::Bool(test(a.cmp(b))));
    }
    if let Some((a, b)) = numeric_pair(left, right) {
        let Some(ordering) = a.partial_cmp(&b) else {
            return Ok(Value::Bool(false));
        };
        return Ok(Value::Bool(test(ordering)));
    }
    Err(RuntimeError {
        line,
        message: format!(
            "cannot compare {} and {}",
            left.type_name(),
            right.type_name()
        ),
    })
}

fn division_by_zero(line: usize, what: &str) -> RuntimeError {
    RuntimeError {
        line,
        message: format!("{what} by zero"),
    }
}

fn type_error(verb: &str, left: &Value, right: &Value, line: usize) -> RuntimeError {
    RuntimeError {
        line,
        message: format!(
            "cannot {verb} {} and {}",
            left.type_name(),
            right.type_name()
        ),
    }
}
