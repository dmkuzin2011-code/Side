use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;

use regex::Regex;

use super::ast::{BinaryOp, Expr, LValue, Param, Pattern, Stmt, UnaryOp};
use super::lexer::Part;
use super::value::{FileHandle, FileMode, StdResult, Value};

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
    /// Runs a command and returns its exit code; `Err` only when it cannot be started
    fn run(&mut self, line: usize, name: &str, args: &[String]) -> Result<i32, String>;

    /// Runs a command and returns `(exit code, stdout)`
    fn capture(
        &mut self,
        line: usize,
        name: &str,
        args: &[String],
    ) -> Result<(i32, String), String>;
}

/// How a statement influences control flow
enum Flow {
    Next,
    Break(usize),
    Continue(usize),
    Exit,
    Return(usize, Value),
}

#[derive(Clone)]
struct Function {
    params: Vec<Param>,
    body: Vec<Stmt>,
}

#[allow(dead_code)]
pub fn execute(program: &[Stmt], runner: &mut dyn CommandRunner) -> Result<(), RuntimeError> {
    execute_with_args(program, runner, &[])
}

/// Executes a program with script arguments exposed as `$args`
pub fn execute_with_args(
    program: &[Stmt],
    runner: &mut dyn CommandRunner,
    args: &[String],
) -> Result<(), RuntimeError> {
    let mut functions = HashMap::new();
    for stmt in program {
        if let Stmt::Function {
            name, params, body, ..
        } = stmt
        {
            functions.insert(
                name.clone(),
                Function {
                    params: params.clone(),
                    body: body.clone(),
                },
            );
        }
    }

    let mut interpreter = Interpreter {
        runner,
        variables: HashMap::new(),
        functions,
        last_status: Cell::new(0),
        args: args.to_vec(),
    };
    match interpreter.exec_block(program)? {
        Flow::Next | Flow::Exit => Ok(()),
        Flow::Break(line) => Err(RuntimeError {
            line,
            message: "`break` outside of a loop".into(),
        }),
        Flow::Continue(line) => Err(RuntimeError {
            line,
            message: "`continue` outside of a loop".into(),
        }),
        Flow::Return(line, _) => Err(RuntimeError {
            line,
            message: "`return` outside of a function".into(),
        }),
    }
}

struct Interpreter<'a> {
    runner: &'a mut dyn CommandRunner,
    variables: HashMap<String, Value>,
    functions: HashMap<String, Function>,
    last_status: Cell<i64>,
    args: Vec<String>,
}

impl Interpreter<'_> {
    fn exec_block(&mut self, stmts: &[Stmt]) -> Result<Flow, RuntimeError> {
        for stmt in stmts {
            let flow = self.exec_stmt(stmt)?;
            if !matches!(flow, Flow::Next) {
                return Ok(flow);
            }
        }
        Ok(Flow::Next)
    }

    fn exec_stmt(&mut self, stmt: &Stmt) -> Result<Flow, RuntimeError> {
        match stmt {
            Stmt::Set {
                line,
                target,
                value,
            } => {
                let value = self.eval(value, *line)?;
                match target {
                    LValue::Var(name) => {
                        self.variables.insert(name.clone(), value);
                    }
                    LValue::Index { name, index } => {
                        let container = self.lookup(name, *line)?;
                        let index = self.eval(index, *line)?;
                        index_set(&container, index, value, *line)?;
                    }
                }
                Ok(Flow::Next)
            }
            Stmt::ExprStmt { line, expr } => {
                self.eval(expr, *line)?;
                Ok(Flow::Next)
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
                Ok(Flow::Next)
            }
            Stmt::While {
                line,
                condition,
                body,
            } => {
                while self.eval(condition, *line)?.truthy() {
                    match self.exec_block(body)? {
                        Flow::Break(_) => break,
                        Flow::Continue(_) => continue,
                        flow @ (Flow::Exit | Flow::Return(..)) => return Ok(flow),
                        Flow::Next => {}
                    }
                }
                Ok(Flow::Next)
            }
            Stmt::For {
                line,
                var,
                iterable,
                body,
            } => {
                let items = self.iterable_items(iterable, *line)?;
                for item in items {
                    self.variables.insert(var.clone(), item);
                    match self.exec_block(body)? {
                        Flow::Break(_) => break,
                        Flow::Continue(_) => continue,
                        flow @ (Flow::Exit | Flow::Return(..)) => return Ok(flow),
                        Flow::Next => {}
                    }
                }
                Ok(Flow::Next)
            }
            Stmt::Switch {
                line,
                subject,
                cases,
                else_body,
            } => {
                let value = self.eval(subject, *line)?;
                for (case_line, case_values, body) in cases {
                    for case_value in case_values {
                        let case_value = self.eval(case_value, *case_line)?;
                        if values_equal(&value, &case_value) {
                            return self.exec_block(body);
                        }
                    }
                }
                if let Some(body) = else_body {
                    return self.exec_block(body);
                }
                Ok(Flow::Next)
            }
            Stmt::Match {
                line,
                subject,
                arms,
                else_body,
            } => {
                let value = self.eval(subject, *line)?;
                for (case_line, pattern, body) in arms {
                    let matches = match pattern {
                        Pattern::Ok(name) => match &value {
                            Value::Result(result) => match &**result {
                                StdResult::Ok(inner) => {
                                    self.variables.insert(name.clone(), inner.clone());
                                    true
                                }
                                StdResult::Err(_) => false,
                            },
                            _ => false,
                        },
                        Pattern::Err(name) => match &value {
                            Value::Result(result) => match &**result {
                                StdResult::Err(inner) => {
                                    self.variables.insert(name.clone(), inner.clone());
                                    true
                                }
                                StdResult::Ok(_) => false,
                            },
                            _ => false,
                        },
                        Pattern::Some(name) => match &value {
                            Value::Option(option) => match &**option {
                                Some(inner) => {
                                    self.variables.insert(name.clone(), inner.clone());
                                    true
                                }
                                None => false,
                            },
                            _ => false,
                        },
                        Pattern::None => {
                            matches!(&value, Value::Option(option) if option.is_none())
                        }
                        Pattern::Literal(expr) => {
                            let expected = self.eval(expr, *case_line)?;
                            values_equal(&value, &expected)
                        }
                    };
                    if matches {
                        return self.exec_block(body);
                    }
                }
                if let Some(body) = else_body {
                    return self.exec_block(body);
                }
                Ok(Flow::Next)
            }
            Stmt::Function { .. } => Ok(Flow::Next),
            Stmt::Return { line, value } => {
                let value = match value {
                    Some(expr) => self.eval(expr, *line)?,
                    None => Value::Null,
                };
                Ok(Flow::Return(*line, value))
            }
            Stmt::Break { line } => Ok(Flow::Break(*line)),
            Stmt::Continue { line } => Ok(Flow::Continue(*line)),
            Stmt::Exit { .. } => Ok(Flow::Exit),
            Stmt::Command { line, name, args } => {
                let name = self.eval_string(name, *line)?;
                let mut values = Vec::with_capacity(args.len());
                for arg in args {
                    values.push(self.eval_string(arg, *line)?);
                }
                if name == "print" {
                    println!("{}", values.join(" "));
                    return Ok(Flow::Next);
                }
                let status =
                    self.runner
                        .run(*line, &name, &values)
                        .map_err(|message| RuntimeError {
                            line: *line,
                            message,
                        })?;
                self.last_status.set(status as i64);
                Ok(Flow::Next)
            }
        }
    }

    fn iterable_items(&mut self, iterable: &Expr, line: usize) -> Result<Vec<Value>, RuntimeError> {
        if let Expr::Range { start, end, .. } = iterable {
            let start = self.eval(start, line)?;
            let end = self.eval(end, line)?;
            let (Value::Int(a), Value::Int(b)) = (&start, &end) else {
                return Err(RuntimeError {
                    line,
                    message: format!(
                        "range bounds must be int, got {} and {}",
                        start.type_name(),
                        end.type_name()
                    ),
                });
            };
            return Ok(if a < b {
                (*a..*b).map(Value::Int).collect()
            } else {
                Vec::new()
            });
        }
        let value = self.eval(iterable, line)?;
        match value {
            Value::Int(n) => Ok((0..n.max(0)).map(Value::Int).collect()),
            Value::Array(items) | Value::List(items) => Ok(items.borrow().clone()),
            Value::Dict(map) => Ok(map
                .borrow()
                .keys()
                .map(|key| Value::Str(key.clone()))
                .collect()),
            Value::Str(text) => Ok(text.chars().map(|c| Value::Str(c.to_string())).collect()),
            other => Err(RuntimeError {
                line,
                message: format!("cannot iterate over {}", other.type_name()),
            }),
        }
    }

    fn eval_string(&mut self, expr: &Expr, line: usize) -> Result<String, RuntimeError> {
        Ok(self.eval(expr, line)?.to_text())
    }

    fn lookup(&self, name: &str, line: usize) -> Result<Value, RuntimeError> {
        if let Some(value) = self.variables.get(name) {
            return Ok(value.clone());
        }
        match name {
            "status" => return Ok(Value::Int(self.last_status.get())),
            "None" => return Ok(Value::Option(Rc::new(None))),
            "args" => {
                let items = self
                    .args
                    .iter()
                    .cloned()
                    .map(Value::Str)
                    .collect::<Vec<_>>();
                return Ok(Value::List(Rc::new(RefCell::new(items))));
            }
            _ => {}
        }
        Err(RuntimeError {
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

    fn eval(&mut self, expr: &Expr, line: usize) -> Result<Value, RuntimeError> {
        match expr {
            Expr::Int(n) => Ok(Value::Int(*n)),
            Expr::Float(f) => Ok(Value::Float(*f)),
            Expr::Bool(b) => Ok(Value::Bool(*b)),
            Expr::Str(s) => Ok(Value::Str(s.clone())),
            Expr::Var(name) => self.lookup(name, line),
            Expr::Template(parts) => Ok(Value::Str(self.interpolate(parts, line)?)),
            Expr::Capture {
                line: capture_line,
                name,
                args,
            } => {
                let name = self.eval_string(name, *capture_line)?;
                let mut values = Vec::with_capacity(args.len());
                for arg in args {
                    values.push(self.eval_string(arg, *capture_line)?);
                }
                let (status, output) =
                    self.runner
                        .capture(*capture_line, &name, &values)
                        .map_err(|message| RuntimeError {
                            line: *capture_line,
                            message,
                        })?;
                self.last_status.set(status as i64);
                let text = output.trim().to_string();
                match text.parse::<i64>() {
                    Ok(number) => Ok(Value::Int(number)),
                    Err(_) => Ok(Value::Str(text)),
                }
            }
            Expr::ArrayLit(items) => {
                let mut values = Vec::with_capacity(items.len());
                for item in items {
                    values.push(self.eval(item, line)?);
                }
                Ok(Value::Array(Rc::new(RefCell::new(values))))
            }
            Expr::ArrayRepeat {
                line: repeat_line,
                value,
                count,
            } => {
                let value = self.eval(value, *repeat_line)?;
                let count = self.eval(count, *repeat_line)?;
                let Value::Int(count) = count else {
                    return Err(RuntimeError {
                        line: *repeat_line,
                        message: format!("array size must be int, got {}", count.type_name()),
                    });
                };
                if count < 0 {
                    return Err(RuntimeError {
                        line: *repeat_line,
                        message: format!("array size must not be negative: {count}"),
                    });
                }
                let items = vec![value; count as usize];
                Ok(Value::Array(Rc::new(RefCell::new(items))))
            }
            Expr::ListLit(items) => {
                let mut values = Vec::with_capacity(items.len());
                for item in items {
                    values.push(self.eval(item, line)?);
                }
                Ok(Value::List(Rc::new(RefCell::new(values))))
            }
            Expr::DictLit(pairs) => {
                let mut map = BTreeMap::new();
                for (key, value) in pairs {
                    let key = self.eval(key, line)?;
                    let Value::Str(key) = key else {
                        return Err(RuntimeError {
                            line,
                            message: format!("dict keys must be strings, got {}", key.type_name()),
                        });
                    };
                    let value = self.eval(value, line)?;
                    map.insert(key, value);
                }
                Ok(Value::Dict(Rc::new(RefCell::new(map))))
            }
            Expr::Range { line, .. } => Err(RuntimeError {
                line: *line,
                message: "a range can only be used in a `for` loop".into(),
            }),
            Expr::Index {
                line: index_line,
                object,
                index,
            } => {
                let object = self.eval(object, *index_line)?;
                let index = self.eval(index, *index_line)?;
                index_get(&object, &index, *index_line)
            }
            Expr::Call {
                line: call_line,
                name,
                args,
            } => {
                let mut values = Vec::with_capacity(args.len());
                for arg in args {
                    values.push(self.eval(arg, *call_line)?);
                }
                self.call_function(*call_line, name, values)
            }
            Expr::MethodCall {
                line: method_line,
                object,
                method,
                args,
            } => {
                let object = self.eval(object, *method_line)?;
                let mut values = Vec::with_capacity(args.len());
                for arg in args {
                    values.push(self.eval(arg, *method_line)?);
                }
                self.call_method(*method_line, object, method, values)
            }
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

    fn call_function(
        &mut self,
        line: usize,
        name: &str,
        args: Vec<Value>,
    ) -> Result<Value, RuntimeError> {
        if let Some(function) = self.functions.get(name).cloned() {
            if args.len() > function.params.len() {
                return Err(RuntimeError {
                    line,
                    message: format!(
                        "`{name}` expects at most {} argument(s), got {}",
                        function.params.len(),
                        args.len()
                    ),
                });
            }
            let mut env: HashMap<String, Value> = HashMap::new();
            for (index, param) in function.params.iter().enumerate() {
                let value = if let Some(value) = args.get(index) {
                    value.clone()
                } else if let Some(default) = &param.default {
                    let saved = std::mem::replace(&mut self.variables, env.clone());
                    let evaluated = self.eval(default, line);
                    self.variables = saved;
                    evaluated?
                } else {
                    return Err(RuntimeError {
                        line,
                        message: format!("missing argument `{}` for `{name}`", param.name),
                    });
                };
                env.insert(param.name.clone(), value);
            }
            let saved = std::mem::replace(&mut self.variables, env);
            let result = self.exec_block(&function.body);
            self.variables = saved;
            return match result? {
                Flow::Return(_, value) => Ok(value),
                Flow::Next => Ok(Value::Null),
                Flow::Break(l) => Err(RuntimeError {
                    line: l,
                    message: "`break` outside of a loop".into(),
                }),
                Flow::Continue(l) => Err(RuntimeError {
                    line: l,
                    message: "`continue` outside of a loop".into(),
                }),
                Flow::Exit => Err(RuntimeError {
                    line,
                    message: "`exit` is only allowed outside of functions".into(),
                }),
            };
        }
        self.call_builtin(line, name, args)
    }
}

mod builtins;
mod methods;
mod ops;

use ops::*;
