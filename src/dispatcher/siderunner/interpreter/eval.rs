use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;

use regex::Regex;

use super::ast::{BinaryOp, Expr, LValue, Param, Pattern, Stmt, UnaryOp};
use super::async_std;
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
            Stmt::Set { line, target, value } => {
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
                let status = self
                    .runner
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
                let (status, output) = self
                    .runner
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

    fn call_builtin(
        &mut self,
        line: usize,
        name: &str,
        args: Vec<Value>,
    ) -> Result<Value, RuntimeError> {
        match name {
            "print" => {
                let parts: Vec<String> = args.iter().map(Value::to_text).collect();
                println!("{}", parts.join(" "));
                Ok(Value::Null)
            }
            "len" => {
                check_arity(name, &args, 1, 1, line)?;
                match &args[0] {
                    Value::Str(text) => Ok(Value::Int(text.chars().count() as i64)),
                    Value::Array(items) | Value::List(items) => {
                        Ok(Value::Int(items.borrow().len() as i64))
                    }
                    Value::Dict(map) => Ok(Value::Int(map.borrow().len() as i64)),
                    other => Err(RuntimeError {
                        line,
                        message: format!("`len` expects string, array, vec or dict, got {}", other.type_name()),
                    }),
                }
            }
            "str" => {
                check_arity(name, &args, 1, 1, line)?;
                Ok(Value::Str(args[0].to_text()))
            }
            "int" => {
                check_arity(name, &args, 1, 1, line)?;
                match &args[0] {
                    Value::Int(n) => Ok(Value::Int(*n)),
                    Value::Float(f) => Ok(Value::Int(*f as i64)),
                    Value::Bool(b) => Ok(Value::Int(*b as i64)),
                    Value::Str(text) => text
                        .trim()
                        .parse::<i64>()
                        .map(Value::Int)
                        .map_err(|_| RuntimeError {
                            line,
                            message: format!("cannot convert `{text}` to int"),
                        }),
                    other => Err(RuntimeError {
                        line,
                        message: format!("cannot convert {} to int", other.type_name()),
                    }),
                }
            }
            "float" => {
                check_arity(name, &args, 1, 1, line)?;
                match &args[0] {
                    Value::Int(n) => Ok(Value::Float(*n as f64)),
                    Value::Float(f) => Ok(Value::Float(*f)),
                    Value::Bool(b) => Ok(Value::Float(if *b { 1.0 } else { 0.0 })),
                    Value::Str(text) => text
                        .trim()
                        .parse::<f64>()
                        .map(Value::Float)
                        .map_err(|_| RuntimeError {
                            line,
                            message: format!("cannot convert `{text}` to float"),
                        }),
                    other => Err(RuntimeError {
                        line,
                        message: format!("cannot convert {} to float", other.type_name()),
                    }),
                }
            }
            "bool" => {
                check_arity(name, &args, 1, 1, line)?;
                Ok(Value::Bool(args[0].truthy()))
            }
            "typeof" => {
                check_arity(name, &args, 1, 1, line)?;
                Ok(Value::Str(args[0].type_name().to_string()))
            }
            "Ok" => {
                check_arity(name, &args, 1, 1, line)?;
                Ok(Value::Result(Rc::new(StdResult::Ok(args[0].clone()))))
            }
            "Err" => {
                check_arity(name, &args, 1, 1, line)?;
                Ok(Value::Result(Rc::new(StdResult::Err(args[0].clone()))))
            }
            "Some" => {
                check_arity(name, &args, 1, 1, line)?;
                Ok(Value::Option(Rc::new(Some(args[0].clone()))))
            }
            "File" => {
                check_arity(name, &args, 1, 2, line)?;
                let Value::Str(path) = &args[0] else {
                    return Err(RuntimeError {
                        line,
                        message: format!("`File` expects a path string, got {}", args[0].type_name()),
                    });
                };
                let mode = match args.get(1) {
                    None => FileMode::ReadWrite,
                    Some(Value::Str(mode)) => match mode.as_str() {
                        "r" => FileMode::Read,
                        "w" => FileMode::Write,
                        "a" => FileMode::Append,
                        "rw" | "r+" | "w+" => FileMode::ReadWrite,
                        other => {
                            return Err(RuntimeError {
                                line,
                                message: format!(
                                    "unknown file mode `{other}` (expected r, w, a or rw)"
                                ),
                            });
                        }
                    },
                    Some(other) => {
                        return Err(RuntimeError {
                            line,
                            message: format!("file mode must be a string, got {}", other.type_name()),
                        });
                    }
                };
                Ok(Value::File(Rc::new(RefCell::new(FileHandle {
                    path: PathBuf::from(path),
                    mode,
                    closed: false,
                    started: false,
                }))))
            }
            "env" => {
                check_arity(name, &args, 1, 1, line)?;
                let Value::Str(key) = &args[0] else {
                    return Err(RuntimeError {
                        line,
                        message: format!("env expects a variable name, got {}", args[0].type_name()),
                    });
                };
                Ok(Value::Option(Rc::new(std::env::var(key).ok().map(Value::Str))))
            }
            "env_or" => {
                check_arity(name, &args, 2, 2, line)?;
                let (Value::Str(key), Value::Str(default)) = (&args[0], &args[1]) else {
                    return Err(RuntimeError {
                        line,
                        message: "env_or expects two strings".into(),
                    });
                };
                Ok(Value::Str(
                    std::env::var(key).unwrap_or_else(|_| default.clone()),
                ))
            }
            "spawn" => {
                check_arity(name, &args, 1, 2, line)?;
                let Value::Str(program) = &args[0] else {
                    return Err(RuntimeError {
                        line,
                        message: format!("spawn expects a command name, got {}", args[0].type_name()),
                    });
                };
                let mut command = Command::new(program);
                match args.get(1) {
                    None => {}
                    Some(Value::List(items)) | Some(Value::Array(items)) => {
                        for item in items.borrow().iter() {
                            let Value::Str(arg) = item else {
                                return Err(RuntimeError {
                                    line,
                                    message: format!(
                                        "spawn arguments must be strings, got {}",
                                        item.type_name()
                                    ),
                                });
                            };
                            command.arg(arg);
                        }
                    }
                    Some(other) => {
                        return Err(RuntimeError {
                            line,
                            message: format!(
                                "spawn expects a vec of argument strings, got {}",
                                other.type_name()
                            ),
                        });
                    }
                }
                let child = command.spawn().map_err(|e| RuntimeError {
                    line,
                    message: format!("failed to spawn `{program}`: {e}"),
                })?;
                Ok(Value::Process(Rc::new(RefCell::new(child))))
            }
            "regex_match" | "regex_find" | "regex_find_all" | "regex_replace" => {
                let expected = if name == "regex_replace" { 3 } else { 2 };
                check_arity(name, &args, expected, expected, line)?;
                let (Some(Value::Str(pattern)), Some(Value::Str(text))) = (args.first(), args.get(1))
                else {
                    return Err(RuntimeError {
                        line,
                        message: format!("{name} expects string arguments"),
                    });
                };
                let regex = Regex::new(pattern).map_err(|e| RuntimeError {
                    line,
                    message: format!("invalid regex `{pattern}`: {e}"),
                })?;
                match name {
                    "regex_match" => Ok(Value::Bool(regex.is_match(text))),
                    "regex_find" => Ok(Value::Option(Rc::new(
                        regex
                            .find(text)
                            .map(|matched| Value::Str(matched.as_str().to_string())),
                    ))),
                    "regex_find_all" => {
                        let found: Vec<Value> = regex
                            .find_iter(text)
                            .map(|matched| Value::Str(matched.as_str().to_string()))
                            .collect();
                        Ok(Value::List(Rc::new(RefCell::new(found))))
                    }
                    _ => {
                        let Some(Value::Str(replacement)) = args.get(2) else {
                            return Err(RuntimeError {
                                line,
                                message: "regex_replace expects a replacement string".into(),
                            });
                        };
                        Ok(Value::Str(
                            regex
                                .replace_all(text, replacement.as_str())
                                .into_owned(),
                        ))
                    }
                }
            }
            "async::fetch" => {
                check_arity(name, &args, 1, 1, line)?;
                let Value::Str(url) = &args[0] else {
                    return Err(RuntimeError {
                        line,
                        message: format!("async::fetch expects a URL string, got {}", args[0].type_name()),
                    });
                };
                Ok(result_value(async_std::fetch(url)))
            }
            "async::fetch_all" => {
                check_arity(name, &args, 1, 1, line)?;
                let urls = match &args[0] {
                    Value::List(items) | Value::Array(items) => {
                        let mut urls = Vec::new();
                        for item in items.borrow().iter() {
                            let Value::Str(url) = item else {
                                return Err(RuntimeError {
                                    line,
                                    message: format!(
                                        "async::fetch_all expects URL strings, got {}",
                                        item.type_name()
                                    ),
                                });
                            };
                            urls.push(url.clone());
                        }
                        urls
                    }
                    other => {
                        return Err(RuntimeError {
                            line,
                            message: format!(
                                "async::fetch_all expects a vec of URLs, got {}",
                                other.type_name()
                            ),
                        });
                    }
                };
                let results: Vec<Value> = async_std::fetch_all(urls)
                    .into_iter()
                    .map(result_value)
                    .collect();
                Ok(Value::List(Rc::new(RefCell::new(results))))
            }
            _ => Err(RuntimeError {
                line,
                message: format!("unknown function `{name}`"),
            }),
        }
    }

    fn call_method(
        &mut self,
        line: usize,
        object: Value,
        method: &str,
        args: Vec<Value>,
    ) -> Result<Value, RuntimeError> {
        match object {
            Value::List(items) => match method {
                "append" => {
                    check_arity(method, &args, 1, 1, line)?;
                    items.borrow_mut().push(args[0].clone());
                    Ok(Value::Null)
                }
                "extend" => {
                    check_arity(method, &args, 1, 1, line)?;
                    let extra = match &args[0] {
                        Value::List(other) | Value::Array(other) => other.borrow().clone(),
                        Value::Str(text) => text.chars().map(|c| Value::Str(c.to_string())).collect(),
                        other => {
                            return Err(RuntimeError {
                                line,
                                message: format!("cannot extend vec with {}", other.type_name()),
                            });
                        }
                    };
                    items.borrow_mut().extend(extra);
                    Ok(Value::Null)
                }
                "insert" => {
                    check_arity(method, &args, 2, 2, line)?;
                    let Value::Int(at) = args[0] else {
                        return Err(RuntimeError {
                            line,
                            message: "`insert` expects an int index".into(),
                        });
                    };
                    let len = items.borrow().len() as i64;
                    if at < 0 || at > len {
                        return Err(RuntimeError {
                            line,
                            message: format!("insert index {at} out of range (length {len})"),
                        });
                    }
                    items.borrow_mut().insert(at as usize, args[1].clone());
                    Ok(Value::Null)
                }
                "pop" => {
                    check_arity(method, &args, 0, 1, line)?;
                    let mut items = items.borrow_mut();
                    if items.is_empty() {
                        return Err(RuntimeError {
                            line,
                            message: "pop from empty vec".into(),
                        });
                    }
                    let index = match args.first() {
                        None => items.len() as i64 - 1,
                        Some(Value::Int(index)) => normalize_index(*index, items.len(), line)? as i64,
                        Some(other) => {
                            return Err(RuntimeError {
                                line,
                                message: format!("pop index must be int, got {}", other.type_name()),
                            });
                        }
                    };
                    Ok(items.remove(index as usize))
                }
                "remove" => {
                    check_arity(method, &args, 1, 1, line)?;
                    let mut items = items.borrow_mut();
                    if let Some(position) = items.iter().position(|item| *item == args[0]) {
                        items.remove(position);
                        Ok(Value::Null)
                    } else {
                        Err(RuntimeError {
                            line,
                            message: format!("value {} not found in vec", args[0].to_text()),
                        })
                    }
                }
                "index" => {
                    check_arity(method, &args, 1, 1, line)?;
                    let items = items.borrow();
                    items
                        .iter()
                        .position(|item| *item == args[0])
                        .map(|index| Value::Int(index as i64))
                        .ok_or_else(|| RuntimeError {
                            line,
                            message: format!("value {} not found in vec", args[0].to_text()),
                        })
                }
                "clear" => {
                    check_arity(method, &args, 0, 0, line)?;
                    items.borrow_mut().clear();
                    Ok(Value::Null)
                }
                "reverse" => {
                    check_arity(method, &args, 0, 0, line)?;
                    items.borrow_mut().reverse();
                    Ok(Value::Null)
                }
                "copy" => {
                    check_arity(method, &args, 0, 0, line)?;
                    Ok(Value::List(Rc::new(RefCell::new(items.borrow().clone()))))
                }
                "repeat" => {
                    check_arity(method, &args, 1, 1, line)?;
                    let Value::Int(count) = args[0] else {
                        return Err(RuntimeError {
                            line,
                            message: "`repeat` expects an int count".into(),
                        });
                    };
                    if count < 0 {
                        return Err(RuntimeError {
                            line,
                            message: format!("repeat count must not be negative: {count}"),
                        });
                    }
                    let base = items.borrow().clone();
                    let mut out = Vec::with_capacity(base.len() * count as usize);
                    for _ in 0..count {
                        out.extend(base.iter().cloned());
                    }
                    Ok(Value::List(Rc::new(RefCell::new(out))))
                }
                _ => Err(no_method(method, "vec", line)),
            },
            Value::Array(items) => match method {
                "copy" => {
                    check_arity(method, &args, 0, 0, line)?;
                    Ok(Value::Array(Rc::new(RefCell::new(items.borrow().clone()))))
                }
                "to_list" => {
                    check_arity(method, &args, 0, 0, line)?;
                    Ok(Value::List(Rc::new(RefCell::new(items.borrow().clone()))))
                }
                "reverse" => {
                    check_arity(method, &args, 0, 0, line)?;
                    items.borrow_mut().reverse();
                    Ok(Value::Null)
                }
                _ => Err(no_method(method, "array", line)),
            },
            Value::Dict(map) => match method {
                "keys" => {
                    check_arity(method, &args, 0, 0, line)?;
                    let keys = map.borrow().keys().cloned().map(Value::Str).collect();
                    Ok(Value::List(Rc::new(RefCell::new(keys))))
                }
                "values" => {
                    check_arity(method, &args, 0, 0, line)?;
                    let values = map.borrow().values().cloned().collect();
                    Ok(Value::List(Rc::new(RefCell::new(values))))
                }
                "get" => {
                    check_arity(method, &args, 1, 2, line)?;
                    let Value::Str(key) = &args[0] else {
                        return Err(RuntimeError {
                            line,
                            message: format!("dict keys must be strings, got {}", args[0].type_name()),
                        });
                    };
                    Ok(map
                        .borrow()
                        .get(key)
                        .cloned()
                        .unwrap_or_else(|| args.get(1).cloned().unwrap_or(Value::Null)))
                }
                "contains" => {
                    check_arity(method, &args, 1, 1, line)?;
                    let Value::Str(key) = &args[0] else {
                        return Err(RuntimeError {
                            line,
                            message: format!("dict keys must be strings, got {}", args[0].type_name()),
                        });
                    };
                    Ok(Value::Bool(map.borrow().contains_key(key)))
                }
                "pop" => {
                    check_arity(method, &args, 1, 1, line)?;
                    let Value::Str(key) = &args[0] else {
                        return Err(RuntimeError {
                            line,
                            message: format!("dict keys must be strings, got {}", args[0].type_name()),
                        });
                    };
                    map.borrow_mut().remove(key).ok_or_else(|| RuntimeError {
                        line,
                        message: format!("key `{key}` not found"),
                    })
                }
                "clear" => {
                    check_arity(method, &args, 0, 0, line)?;
                    map.borrow_mut().clear();
                    Ok(Value::Null)
                }
                _ => Err(no_method(method, "dict", line)),
            },
            Value::Str(text) => match method {
                "upper" => {
                    check_arity(method, &args, 0, 0, line)?;
                    Ok(Value::Str(text.to_uppercase()))
                }
                "lower" => {
                    check_arity(method, &args, 0, 0, line)?;
                    Ok(Value::Str(text.to_lowercase()))
                }
                "strip" => {
                    check_arity(method, &args, 0, 0, line)?;
                    Ok(Value::Str(text.trim().to_string()))
                }
                "split" => {
                    check_arity(method, &args, 0, 1, line)?;
                    let parts: Vec<Value> = match args.first() {
                        None => text.split_whitespace().map(|s| Value::Str(s.to_string())).collect(),
                        Some(Value::Str(sep)) => {
                            text.split(sep.as_str()).map(|s| Value::Str(s.to_string())).collect()
                        }
                        Some(other) => {
                            return Err(RuntimeError {
                                line,
                                message: format!("split separator must be a string, got {}", other.type_name()),
                            });
                        }
                    };
                    Ok(Value::List(Rc::new(RefCell::new(parts))))
                }
                "replace" => {
                    check_arity(method, &args, 2, 2, line)?;
                    let (Value::Str(from), Value::Str(to)) = (&args[0], &args[1]) else {
                        return Err(RuntimeError {
                            line,
                            message: "`replace` expects two strings".into(),
                        });
                    };
                    Ok(Value::Str(text.replace(from.as_str(), to.as_str())))
                }
                "contains" => {
                    check_arity(method, &args, 1, 1, line)?;
                    let Value::Str(needle) = &args[0] else {
                        return Err(RuntimeError {
                            line,
                            message: "`contains` expects a string".into(),
                        });
                    };
                    Ok(Value::Bool(text.contains(needle.as_str())))
                }
                "starts_with" => {
                    check_arity(method, &args, 1, 1, line)?;
                    let Value::Str(prefix) = &args[0] else {
                        return Err(RuntimeError {
                            line,
                            message: "`starts_with` expects a string".into(),
                        });
                    };
                    Ok(Value::Bool(text.starts_with(prefix.as_str())))
                }
                "ends_with" => {
                    check_arity(method, &args, 1, 1, line)?;
                    let Value::Str(suffix) = &args[0] else {
                        return Err(RuntimeError {
                            line,
                            message: "`ends_with` expects a string".into(),
                        });
                    };
                    Ok(Value::Bool(text.ends_with(suffix.as_str())))
                }
                "find" => {
                    check_arity(method, &args, 1, 1, line)?;
                    let Value::Str(needle) = &args[0] else {
                        return Err(RuntimeError {
                            line,
                            message: "`find` expects a string".into(),
                        });
                    };
                    let position = text
                        .find(needle.as_str())
                        .map(|byte_index| text[..byte_index].chars().count() as i64)
                        .unwrap_or(-1);
                    Ok(Value::Int(position))
                }
                _ => Err(no_method(method, "string", line)),
            },
            Value::Result(result) => match method {
                "is_ok" => {
                    check_arity(method, &args, 0, 0, line)?;
                    Ok(Value::Bool(matches!(&*result, StdResult::Ok(_))))
                }
                "is_err" => {
                    check_arity(method, &args, 0, 0, line)?;
                    Ok(Value::Bool(matches!(&*result, StdResult::Err(_))))
                }
                "unwrap" => {
                    check_arity(method, &args, 0, 0, line)?;
                    match &*result {
                        StdResult::Ok(value) => Ok(value.clone()),
                        StdResult::Err(error) => Err(RuntimeError {
                            line,
                            message: format!("unwrap on Err({})", error.to_text()),
                        }),
                    }
                }
                "unwrap_or" => {
                    check_arity(method, &args, 1, 1, line)?;
                    match &*result {
                        StdResult::Ok(value) => Ok(value.clone()),
                        StdResult::Err(_) => Ok(args[0].clone()),
                    }
                }
                "ok" => {
                    check_arity(method, &args, 0, 0, line)?;
                    Ok(Value::Option(Rc::new(match &*result {
                        StdResult::Ok(value) => Some(value.clone()),
                        StdResult::Err(_) => None,
                    })))
                }
                "err" => {
                    check_arity(method, &args, 0, 0, line)?;
                    Ok(Value::Option(Rc::new(match &*result {
                        StdResult::Err(error) => Some(error.clone()),
                        StdResult::Ok(_) => None,
                    })))
                }
                _ => Err(no_method(method, "result", line)),
            },
            Value::Option(option) => match method {
                "is_some" => {
                    check_arity(method, &args, 0, 0, line)?;
                    Ok(Value::Bool(option.is_some()))
                }
                "is_none" => {
                    check_arity(method, &args, 0, 0, line)?;
                    Ok(Value::Bool(option.is_none()))
                }
                "unwrap" => {
                    check_arity(method, &args, 0, 0, line)?;
                    option.as_ref().clone().ok_or_else(|| RuntimeError {
                        line,
                        message: "unwrap on None".into(),
                    })
                }
                "unwrap_or" => {
                    check_arity(method, &args, 1, 1, line)?;
                    Ok(option.as_ref().clone().unwrap_or_else(|| args[0].clone()))
                }
                _ => Err(no_method(method, "option", line)),
            },
            Value::File(handle) => match method {
                "write" => {
                    check_arity(method, &args, 1, 2, line)?;
                    let Value::Str(text) = &args[0] else {
                        return Err(RuntimeError {
                            line,
                            message: format!("write expects a string, got {}", args[0].type_name()),
                        });
                    };
                    if let Some(encoding) = args.get(1) {
                        let Value::Str(encoding) = encoding else {
                            return Err(RuntimeError {
                                line,
                                message: "encoding must be a string".into(),
                            });
                        };
                        if !is_utf8_name(encoding) {
                            return Err(RuntimeError {
                                line,
                                message: format!("unsupported encoding `{encoding}` (only UTF-8)"),
                            });
                        }
                    }
                    let mut handle = handle.borrow_mut();
                    if handle.closed {
                        return Err(RuntimeError {
                            line,
                            message: "file is closed".into(),
                        });
                    }
                    if handle.mode == FileMode::Read {
                        return Err(RuntimeError {
                            line,
                            message: format!(
                                "file `{}` is opened read-only",
                                handle.path.display()
                            ),
                        });
                    }
                    let append = handle.mode == FileMode::Append || handle.started;
                    let mut options = OpenOptions::new();
                    options.write(true).create(true);
                    if append {
                        options.append(true);
                    } else {
                        options.truncate(true);
                    }
                    let mut file = options.open(&handle.path).map_err(|e| RuntimeError {
                        line,
                        message: format!("cannot open `{}`: {e}", handle.path.display()),
                    })?;
                    file.write_all(text.as_bytes()).map_err(|e| RuntimeError {
                        line,
                        message: format!("cannot write `{}`: {e}", handle.path.display()),
                    })?;
                    handle.started = true;
                    Ok(Value::Null)
                }
                "read" => {
                    check_arity(method, &args, 0, 0, line)?;
                    let handle = handle.borrow();
                    if handle.closed {
                        return Err(RuntimeError {
                            line,
                            message: "file is closed".into(),
                        });
                    }
                    let text = fs::read_to_string(&handle.path).map_err(|e| RuntimeError {
                        line,
                        message: format!("cannot read `{}`: {e}", handle.path.display()),
                    })?;
                    Ok(Value::Str(text))
                }
                "close" => {
                    check_arity(method, &args, 0, 0, line)?;
                    handle.borrow_mut().closed = true;
                    Ok(Value::Null)
                }
                _ => Err(no_method(method, "file", line)),
            },
            Value::Process(child) => match method {
                "wait" => {
                    check_arity(method, &args, 0, 0, line)?;
                    let status = child.borrow_mut().wait().map_err(|e| RuntimeError {
                        line,
                        message: format!("wait failed: {e}"),
                    })?;
                    Ok(Value::Int(status.code().unwrap_or(-1) as i64))
                }
                "try_wait" => {
                    check_arity(method, &args, 0, 0, line)?;
                    let status = child.borrow_mut().try_wait().map_err(|e| RuntimeError {
                        line,
                        message: format!("try_wait failed: {e}"),
                    })?;
                    Ok(Value::Option(Rc::new(
                        status.map(|status| Value::Int(status.code().unwrap_or(-1) as i64)),
                    )))
                }
                "kill" => {
                    check_arity(method, &args, 0, 0, line)?;
                    child.borrow_mut().kill().map_err(|e| RuntimeError {
                        line,
                        message: format!("kill failed: {e}"),
                    })?;
                    Ok(Value::Null)
                }
                "pid" | "id" => {
                    check_arity(method, &args, 0, 0, line)?;
                    Ok(Value::Int(child.borrow().id() as i64))
                }
                _ => Err(no_method(method, "process", line)),
            },
            other => Err(no_method(method, other.type_name(), line)),
        }
    }
}

fn result_value(result: Result<String, String>) -> Value {
    match result {
        Ok(body) => Value::Result(Rc::new(StdResult::Ok(Value::Str(body)))),
        Err(error) => Value::Result(Rc::new(StdResult::Err(Value::Str(error)))),
    }
}

fn no_method(method: &str, type_name: &str, line: usize) -> RuntimeError {
    RuntimeError {
        line,
        message: format!("`{type_name}` has no method `{method}`"),
    }
}

fn is_utf8_name(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "utf-8" | "utf8" | "utf_8"
    )
}

fn check_arity(
    name: &str,
    args: &[Value],
    min: usize,
    max: usize,
    line: usize,
) -> Result<(), RuntimeError> {
    if args.len() < min || args.len() > max {
        let expected = if min == max {
            format!("{min}")
        } else {
            format!("{min}..={max}")
        };
        return Err(RuntimeError {
            line,
            message: format!(
                "`{name}` expects {expected} argument(s), got {}",
                args.len()
            ),
        });
    }
    Ok(())
}

fn normalize_index(index: i64, len: usize, line: usize) -> Result<usize, RuntimeError> {
    let len_i = len as i64;
    let resolved = if index < 0 { len_i + index } else { index };
    if resolved < 0 || resolved >= len_i {
        return Err(RuntimeError {
            line,
            message: format!("index {index} out of range (length {len})"),
        });
    }
    Ok(resolved as usize)
}

fn index_get(object: &Value, index: &Value, line: usize) -> Result<Value, RuntimeError> {
    match object {
        Value::Array(items) | Value::List(items) => {
            let Value::Int(index) = index else {
                return Err(RuntimeError {
                    line,
                    message: format!(
                        "{} index must be int, got {}",
                        object.type_name(),
                        index.type_name()
                    ),
                });
            };
            let items = items.borrow();
            let position = normalize_index(*index, items.len(), line)?;
            Ok(items[position].clone())
        }
        Value::Dict(map) => {
            let Value::Str(key) = index else {
                return Err(RuntimeError {
                    line,
                    message: format!("dict keys must be strings, got {}", index.type_name()),
                });
            };
            map.borrow()
                .get(key)
                .cloned()
                .ok_or_else(|| RuntimeError {
                    line,
                    message: format!("key `{key}` not found"),
                })
        }
        Value::Str(text) => {
            let Value::Int(index) = index else {
                return Err(RuntimeError {
                    line,
                    message: format!("string index must be int, got {}", index.type_name()),
                });
            };
            let chars: Vec<char> = text.chars().collect();
            let position = normalize_index(*index, chars.len(), line)?;
            Ok(Value::Str(chars[position].to_string()))
        }
        other => Err(RuntimeError {
            line,
            message: format!("{} cannot be indexed", other.type_name()),
        }),
    }
}

fn index_set(
    object: &Value,
    index: Value,
    value: Value,
    line: usize,
) -> Result<(), RuntimeError> {
    match object {
        Value::Array(items) | Value::List(items) => {
            let Value::Int(index) = index else {
                return Err(RuntimeError {
                    line,
                    message: format!(
                        "{} index must be int, got {}",
                        object.type_name(),
                        index.type_name()
                    ),
                });
            };
            let mut items = items.borrow_mut();
            let position = normalize_index(index, items.len(), line)?;
            items[position] = value;
            Ok(())
        }
        Value::Dict(map) => {
            let Value::Str(key) = index else {
                return Err(RuntimeError {
                    line,
                    message: format!("dict keys must be strings, got {}", index.type_name()),
                });
            };
            map.borrow_mut().insert(key, value);
            Ok(())
        }
        Value::Str(_) => Err(RuntimeError {
            line,
            message: "strings are immutable".into(),
        }),
        other => Err(RuntimeError {
            line,
            message: format!("{} cannot be assigned by index", other.type_name()),
        }),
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
    if matches!(
        (left, right),
        (Value::Int(_), Value::Float(_)) | (Value::Float(_), Value::Int(_))
    ) {
        return numeric_pair(left, right).is_some_and(|(a, b)| a == b);
    }
    left == right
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
        BinaryOp::Add => match (&left, &right) {
            (Value::Str(a), Value::Str(b)) => Ok(Value::Str(format!("{a}{b}"))),
            (Value::List(a), Value::List(b)) => {
                let mut items = a.borrow().clone();
                items.extend(b.borrow().iter().cloned());
                Ok(Value::List(Rc::new(RefCell::new(items))))
            }
            (Value::Array(a), Value::Array(b)) => {
                let mut items = a.borrow().clone();
                items.extend(b.borrow().iter().cloned());
                Ok(Value::Array(Rc::new(RefCell::new(items))))
            }
            _ => arithmetic(Arith::Add, left, right, line),
        },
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
