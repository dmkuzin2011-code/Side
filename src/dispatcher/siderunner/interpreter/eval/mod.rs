use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::hash::{BuildHasherDefault, Hasher};
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;
use std::sync::Arc;
use std::thread::JoinHandle;

use regex::Regex;

use super::ast::{
    BinaryOp, Expr, ExternFn, ExternType, FStringPart, Interner, LValue, Param, Pattern, Program,
    Stmt, StructDef, Symbol, UnaryOp,
};
use super::lexer::Part;
use super::modules::SourceMap;
use super::stdlib::native::{self, ExternLibrary};
use super::value::{
    FileHandle, FileMode, StdResult, StructInstance, TransferValue, Value,
};

/// Identity-style hasher for interned symbols: avoids SipHash on every variable access
#[derive(Default)]
struct SymbolHasher(u64);

impl Hasher for SymbolHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        let mut hash = self.0;
        for byte in bytes {
            hash = (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3);
        }
        self.0 = hash;
    }

    fn write_u32(&mut self, value: u32) {
        self.0 = (u64::from(value) + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32;
    }
}

type SymbolMap<V> = HashMap<Symbol, V, BuildHasherDefault<SymbolHasher>>;

fn new_symbol_map<V>(capacity: usize) -> SymbolMap<V> {
    SymbolMap::with_capacity_and_hasher(capacity, BuildHasherDefault::default())
}

/// One scope an error passed through: the function it happened in and its line
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorFrame {
    pub function: String,
    pub line: usize,
    /// Resolved script or module file for `line`, `None` when the source is anonymous
    pub file: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeError {
    pub line: usize,
    pub message: String,
    /// Innermost frame first, filled while the error unwinds through calls
    pub trace: Vec<ErrorFrame>,
}

impl RuntimeError {
    pub fn new(line: usize, message: impl Into<String>) -> Self {
        Self {
            line,
            message: message.into(),
            trace: Vec::new(),
        }
    }
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self
            .trace
            .first()
            .and_then(|frame| frame.file.as_ref().map(|file| (file, frame.line)))
        {
            Some((file, line)) => write!(f, "{}:{}: {}", file, line, self.message)?,
            None => write!(f, "Line [{}]: {}", self.line, self.message)?,
        }
        let mut previous: Option<(&str, usize, Option<&str>)> = None;
        for frame in &self.trace {
            let key = (frame.function.as_str(), frame.line, frame.file.as_deref());
            if previous == Some(key) {
                continue;
            }
            previous = Some(key);
            match &frame.file {
                Some(file) => write!(f, "\n  at {} ({}:{})", frame.function, file, frame.line)?,
                None => write!(f, "\n  at {} (line {})", frame.function, frame.line)?,
            }
        }
        Ok(())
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
    line: usize,
}

struct WorkerHandle {
    line: usize,
    name: String,
    handle: JoinHandle<Result<(), String>>,
}

struct WorkerRunner;

impl CommandRunner for WorkerRunner {
    fn run(&mut self, _line: usize, name: &str, args: &[String]) -> Result<i32, String> {
        let status = Command::new(super::stdlib::resolve_program(name))
            .args(args)
            .status()
            .map_err(|e| format!("failed to start `{name}`: {e}"))?;
        Ok(status.code().unwrap_or(-1))
    }

    fn capture(
        &mut self,
        _line: usize,
        name: &str,
        args: &[String],
    ) -> Result<(i32, String), String> {
        let output = Command::new(super::stdlib::resolve_program(name))
            .args(args)
            .output()
            .map_err(|e| format!("failed to start `{name}`: {e}"))?;
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        Ok((output.status.code().unwrap_or(-1), stdout))
    }
}

#[allow(dead_code)]
pub fn execute(program: &Program, runner: &mut dyn CommandRunner) -> Result<(), RuntimeError> {
    execute_with_args(program, runner, &[])
}

/// Executes a program with script arguments exposed as `$args`
pub fn execute_with_args(
    program: &Program,
    runner: &mut dyn CommandRunner,
    args: &[String],
) -> Result<(), RuntimeError> {
    let map = SourceMap::default();
    execute_with_source(program, runner, args, &map)
}

/// Context passed to plugin hooks (`hook_before_run`, `hook_after_run`, `hook_on_error`)
#[derive(Debug, Clone, Default)]
pub struct RunContext {
    pub command: String,
    pub target: String,
    pub project_dir: Option<String>,
}

/// Executes a program and maps error lines back to files through `source_map`
pub fn execute_with_source(
    program: &Program,
    runner: &mut dyn CommandRunner,
    args: &[String],
    source_map: &SourceMap,
) -> Result<(), RuntimeError> {
    execute_with_context(program, runner, args, source_map, None)
}

/// Executes a program with plugin hooks around it
pub fn execute_with_context(
    program: &Program,
    runner: &mut dyn CommandRunner,
    args: &[String],
    source_map: &SourceMap,
    context: Option<&RunContext>,
) -> Result<(), RuntimeError> {
    let mut interpreter = create_interpreter(program, runner, args, source_map);
    if let Some(context) = context {
        interpreter.call_hook("hook_before_run", context, 0, None)?;
    }
    let outcome = interpreter.exec_block(&program.stmts);
    let flow = match outcome {
        Ok(flow) => flow,
        Err(mut error) => {
            if error.trace.is_empty() {
                let (file, line) = source_map.resolve(error.line);
                error.line = line;
                error.trace.push(ErrorFrame {
                    function: "main".to_string(),
                    line,
                    file,
                });
            }
            if let Some(context) = context {
                let message = error.to_string();
                let _ = interpreter.call_hook("hook_on_error", context, 1, Some(&message));
                let _ = interpreter.call_hook("hook_after_run", context, 1, Some(&message));
            }
            return Err(error);
        }
    };
    let with_main_frame = |mut error: RuntimeError, line: usize| {
        let (file, resolved) = source_map.resolve(line);
        error.trace.push(ErrorFrame {
            function: "main".to_string(),
            line: resolved,
            file,
        });
        error
    };
    let result = match flow {
        Flow::Next | Flow::Exit => interpreter.run_entry_main(),
        Flow::Break(line) => Err(with_main_frame(
            RuntimeError::new(line, "`break` outside of a loop"),
            line,
        )),
        Flow::Continue(line) => Err(with_main_frame(
            RuntimeError::new(line, "`continue` outside of a loop"),
            line,
        )),
        Flow::Return(line, _) => Err(with_main_frame(
            RuntimeError::new(line, "`return` outside of a function"),
            line,
        )),
    };
    let result = match result {
        Ok(()) => interpreter.join_workers().map_err(|error| {
            let line = error.line;
            with_main_frame(error, line)
        }),
        Err(error) => Err(error),
    };
    if let Some(context) = context {
        match &result {
            Ok(()) => {
                let _ = interpreter.call_hook("hook_after_run", context, 0, None);
            }
            Err(error) => {
                let message = error.to_string();
                let _ = interpreter.call_hook("hook_on_error", context, 1, Some(&message));
                let _ = interpreter.call_hook("hook_after_run", context, 1, Some(&message));
            }
        }
    }
    result
}

/// Runs one worker function on a fresh interpreter with its own thread-local state
pub fn run_worker_function(
    program: Arc<Program>,
    source_map: SourceMap,
    function: Symbol,
    args: Vec<TransferValue>,
) -> Result<(), RuntimeError> {
    let mut runner = WorkerRunner;
    let line = program
        .stmts
        .iter()
        .find_map(|stmt| match stmt {
            Stmt::Function { line, name, .. } if *name == function => Some(*line),
            _ => None,
        })
        .unwrap_or(0);
    let mut interpreter = create_interpreter(&program, &mut runner, &[], &source_map);
    let mut values = Vec::with_capacity(args.len());
    for arg in args {
        values.push(
            arg.into_value()
                .map_err(|message| RuntimeError::new(line, message))?,
        );
    }
    let result = interpreter.call_function(line, function, values);
    let joined = interpreter.join_workers();
    result?;
    joined
}

fn create_interpreter<'a>(
    program: &'a Program,
    runner: &'a mut dyn CommandRunner,
    args: &[String],
    source_map: &'a SourceMap,
) -> Interpreter<'a> {
    let mut functions: SymbolMap<Rc<Function>> = SymbolMap::default();
    for stmt in &program.stmts {
        if let Stmt::Function {
            line,
            name,
            params,
            body,
        } = stmt
        {
            functions.insert(
                *name,
                Rc::new(Function {
                    params: params.clone(),
                    body: body.clone(),
                    line: *line,
                }),
            );
        }
    }

    let interner = &program.interner;
    let mut structs: HashMap<String, Rc<StructDef>> = HashMap::new();
    for stmt in &program.stmts {
        if let Stmt::Struct {
            line,
            name,
            fields,
        } = stmt
        {
            let struct_name = interner.name(*name).to_string();
            structs.insert(
                struct_name.clone(),
                Rc::new(StructDef {
                    name: struct_name,
                    line: *line,
                    fields: fields.clone(),
                }),
            );
        }
    }
    let mut struct_methods: HashMap<String, HashMap<String, Symbol>> = HashMap::new();
    for stmt in &program.stmts {
        if let Stmt::Function { name, params, .. } = stmt {
            let full = interner.name(*name);
            if let Some((struct_name, method_name)) = full.split_once("::")
                && structs.contains_key(struct_name)
                && params
                    .first()
                    .is_some_and(|param| interner.name(param.name) == "self")
            {
                struct_methods
                    .entry(struct_name.to_string())
                    .or_default()
                    .insert(method_name.to_string(), *name);
            }
        }
    }
    let strings: Vec<Rc<str>> = interner
        .names()
        .iter()
        .map(|name| Rc::from(name.as_str()))
        .collect();
    Interpreter {
        runner,
        variables: SymbolMap::default(),
        functions,
        structs,
        struct_methods,
        worker_program: Arc::new(program.clone()),
        worker_source_map: source_map.clone(),
        workers: Vec::new(),
        externs: HashMap::new(),
        extern_functions: HashMap::new(),
        last_status: Cell::new(0),
        args: args.to_vec(),
        source_map,
        call_stack: Vec::new(),
        called_main: false,
        interner,
        strings,
        status_sym: interner.lookup("status"),
        none_sym: interner.lookup("None"),
        args_sym: interner.lookup("args"),
        main_sym: interner.lookup("main"),
    }
}

struct Interpreter<'a> {
    runner: &'a mut dyn CommandRunner,
    variables: SymbolMap<Value>,
    functions: SymbolMap<Rc<Function>>,
    structs: HashMap<String, Rc<StructDef>>,
    struct_methods: HashMap<String, HashMap<String, Symbol>>,
    worker_program: Arc<Program>,
    worker_source_map: SourceMap,
    workers: Vec<WorkerHandle>,
    externs: HashMap<String, Rc<RefCell<ExternLibrary>>>,
    extern_functions: HashMap<String, (Rc<RefCell<ExternLibrary>>, ExternFn)>,
    last_status: Cell<i64>,
    args: Vec<String>,
    source_map: &'a SourceMap,
    call_stack: Vec<Symbol>,
    called_main: bool,
    interner: &'a Interner,
    /// String literals resolved once per run: `Expr::Str` clones the `Rc` only
    strings: Vec<Rc<str>>,
    status_sym: Option<Symbol>,
    none_sym: Option<Symbol>,
    args_sym: Option<Symbol>,
    main_sym: Option<Symbol>,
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
                        self.variables.insert(*name, value);
                    }
                    LValue::Index { object, index } => {
                        let container = self.eval(object, *line)?;
                        let index = self.eval(index, *line)?;
                        index_set(&container, index, value, *line)?;
                    }
                    LValue::Field { object, name } => {
                        let container = self.eval(object, *line)?;
                        let Value::Struct(instance) = container else {
                            return Err(RuntimeError::new(
                                *line,
                                format!("{} has no field `{name}`", container.type_name()),
                            ));
                        };
                        let mut instance = instance.borrow_mut();
                        if !instance.set(name, value) {
                            return Err(RuntimeError::new(
                                *line,
                                format!(
                                    "struct `{}` has no field `{name}`",
                                    instance.type_name
                                ),
                            ));
                        }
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
                    self.variables.insert(*var, item);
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
                                    self.variables.insert(*name, inner.clone());
                                    true
                                }
                                StdResult::Err(_) => false,
                            },
                            _ => false,
                        },
                        Pattern::Err(name) => match &value {
                            Value::Result(result) => match &**result {
                                StdResult::Err(inner) => {
                                    self.variables.insert(*name, inner.clone());
                                    true
                                }
                                StdResult::Ok(_) => false,
                            },
                            _ => false,
                        },
                        Pattern::Some(name) => match &value {
                            Value::Option(option) => match &**option {
                                Some(inner) => {
                                    self.variables.insert(*name, inner.clone());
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
            Stmt::Function { .. } | Stmt::Struct { .. } => Ok(Flow::Next),
            Stmt::Go { line, name, args } => {
                let function_name = self.interner.name(*name).to_string();
                if !self.functions.contains_key(name) {
                    return Err(RuntimeError::new(
                        *line,
                        format!("unknown worker function `{function_name}`"),
                    ));
                }
                let mut transfer_args = Vec::with_capacity(args.len());
                for arg in args {
                    let value = self.eval(arg, *line)?;
                    transfer_args.push(TransferValue::from_value(&value).map_err(|message| {
                        RuntimeError::new(*line, message)
                    })?);
                }
                let program = self.worker_program.clone();
                let source_map = self.worker_source_map.clone();
                let symbol = *name;
                let worker_name = function_name.clone();
                let handle = std::thread::Builder::new()
                    .name(format!("side-{function_name}"))
                    .spawn(move || {
                        run_worker_function(program, source_map, symbol, transfer_args)
                            .map_err(|error| error.to_string())
                    })
                    .map_err(|error| {
                        RuntimeError::new(
                            *line,
                            format!("failed to spawn worker `{function_name}`: {error}"),
                        )
                    })?;
                self.workers.push(WorkerHandle {
                    line: *line,
                    name: worker_name,
                    handle,
                });
                Ok(Flow::Next)
            }
            Stmt::Extern {
                line,
                library,
                namespace,
                functions,
            } => {
                let namespace = namespace
                    .clone()
                    .unwrap_or_else(|| extern_namespace(library));
                let handle = match self.externs.get(&namespace) {
                    Some(handle) => handle.clone(),
                    None => {
                        let loaded = ExternLibrary::load(library)
                            .map_err(|message| RuntimeError::new(*line, message))?;
                        let handle = Rc::new(RefCell::new(loaded));
                        self.externs.insert(namespace.clone(), handle.clone());
                        handle
                    }
                };
                for function in functions {
                    let full_name =
                        format!("{namespace}::{}", self.interner.name(function.name));
                    self.extern_functions
                        .insert(full_name, (handle.clone(), function.clone()));
                }
                Ok(Flow::Next)
            }
            Stmt::Try {
                body,
                catch_var,
                catch_body,
                ..
            } => match self.exec_block(body) {
                Ok(flow) => Ok(flow),
                Err(error) => {
                    let previous = self
                        .variables
                        .insert(*catch_var, Value::Str(error.message.into()));
                    let result = self.exec_block(catch_body);
                    match previous {
                        Some(old) => {
                            self.variables.insert(*catch_var, old);
                        }
                        None => {
                            self.variables.remove(catch_var);
                        }
                    }
                    result
                }
            },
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
                    .map_err(|message| RuntimeError::new(*line, message))?;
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
                return Err(RuntimeError::new(
                    line,
                    format!(
                        "range bounds must be int, got {} and {}",
                        start.type_name(),
                        end.type_name()
                    ),
                ));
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
                .map(|key| Value::Str(key.clone().into()))
                .collect()),
            Value::Str(text) | Value::FString(text) => Ok(text
                .chars()
                .map(|c| Value::Str(Rc::from(c.to_string())))
                .collect()),
            other => Err(RuntimeError::new(
                line,
                format!("cannot iterate over {}", other.type_name()),
            )),
        }
    }

    fn eval_string(&mut self, expr: &Expr, line: usize) -> Result<String, RuntimeError> {
        Ok(self.eval(expr, line)?.to_text())
    }

    fn lookup(&self, name: Symbol, line: usize) -> Result<Value, RuntimeError> {
        if let Some(value) = self.variables.get(&name) {
            return Ok(value.clone());
        }
        if Some(name) == self.status_sym {
            return Ok(Value::Int(self.last_status.get()));
        }
        if Some(name) == self.none_sym {
            return Ok(Value::Option(Rc::new(None)));
        }
        if Some(name) == self.args_sym {
            let items = self
                .args
                .iter()
                .map(|arg| Value::Str(Rc::from(arg.as_str())))
                .collect::<Vec<_>>();
            return Ok(Value::List(Rc::new(RefCell::new(items))));
        }
        Err(RuntimeError::new(
            line,
            format!("undefined variable `{}`", self.interner.name(name)),
        ))
    }

    fn lookup_text(&self, name: &str, line: usize) -> Result<Value, RuntimeError> {
        if let Some(symbol) = self.interner.lookup(name) {
            return self.lookup(symbol, line);
        }
        match name {
            "status" => Ok(Value::Int(self.last_status.get())),
            "None" => Ok(Value::Option(Rc::new(None))),
            "args" => {
                let items = self
                    .args
                    .iter()
                    .map(|arg| Value::Str(Rc::from(arg.as_str())))
                    .collect::<Vec<_>>();
                Ok(Value::List(Rc::new(RefCell::new(items))))
            }
            _ => Err(RuntimeError::new(
                line,
                format!("undefined variable `{name}`"),
            )),
        }
    }

    fn interpolate(&self, parts: &[Part], line: usize) -> Result<String, RuntimeError> {
        let mut out = String::new();
        for part in parts {
            match part {
                Part::Text(text) => out.push_str(text),
                Part::Var(name) => out.push_str(&self.lookup_text(name, line)?.to_text()),
            }
        }
        Ok(out)
    }

    fn eval(&mut self, expr: &Expr, line: usize) -> Result<Value, RuntimeError> {
        match expr {
            Expr::Int(n) => Ok(Value::Int(*n)),
            Expr::Float(f) => Ok(Value::Float(*f)),
            Expr::Bool(b) => Ok(Value::Bool(*b)),
            Expr::Str(s) => Ok(Value::Str(self.strings[s.0 as usize].clone())),
            Expr::Var(name) => self.lookup(*name, line),
            Expr::Template(parts) => Ok(Value::Str(self.interpolate(parts, line)?.into())),
            Expr::FString(parts) => {
                let mut out = String::new();
                for part in parts {
                    match part {
                        FStringPart::Text(text) => out.push_str(text),
                        FStringPart::Expr(expr) => {
                            let value = self.eval(expr, line)?;
                            out.push_str(&value.to_text());
                        }
                    }
                }
                Ok(Value::FString(out.into()))
            }
            Expr::Field {
                line: field_line,
                object,
                name,
            } => {
                let object = self.eval(object, *field_line)?;
                let Value::Struct(instance) = object else {
                    return Err(RuntimeError::new(
                        *field_line,
                        format!("{} has no field `{name}`", object.type_name()),
                    ));
                };
                let instance = instance.borrow();
                instance.get(name).cloned().ok_or_else(|| {
                    RuntimeError::new(
                        *field_line,
                        format!("struct `{}` has no field `{name}`", instance.type_name),
                    )
                })
            }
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
                    .map_err(|message| RuntimeError::new(*capture_line, message))?;
                self.last_status.set(status as i64);
                let text = output.trim().to_string();
                match text.parse::<i64>() {
                    Ok(number) => Ok(Value::Int(number)),
                    Err(_) => Ok(Value::Str(text.into())),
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
                    return Err(RuntimeError::new(
                        *repeat_line,
                        format!("array size must be int, got {}", count.type_name()),
                    ));
                };
                if count < 0 {
                    return Err(RuntimeError::new(
                        *repeat_line,
                        format!("array size must not be negative: {count}"),
                    ));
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
                    let (Value::Str(key) | Value::FString(key)) = key else {
                        return Err(RuntimeError::new(
                            line,
                            format!("dict keys must be strings, got {}", key.type_name()),
                        ));
                    };
                    let key = key.to_string();
                    let value = self.eval(value, line)?;
                    map.insert(key, value);
                }
                Ok(Value::Dict(Rc::new(RefCell::new(map))))
            }
            Expr::Range { line, .. } => Err(RuntimeError::new(
                *line,
                "a range can only be used in a `for` loop",
            )),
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
                if !self.functions.contains_key(name)
                    && let Some(def) = self.structs.get(self.interner.name(*name)).cloned()
                {
                    return self.construct_struct(*call_line, &def, values);
                }
                self.call_function(*call_line, *name, values)
            }
            Expr::MethodCall {
                line: method_line,
                object,
                method,
                args,
            } => {
                if let Expr::Var(symbol) = &**object
                    && self.interner.name(*symbol) == "Buffer"
                    && !self.variables.contains_key(symbol)
                {
                    let mut values = Vec::with_capacity(args.len());
                    for arg in args {
                        values.push(self.eval(arg, *method_line)?);
                    }
                    return self.call_buffer_static(*method_line, method, values);
                }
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
                        other => Err(RuntimeError::new(
                            line,
                            format!("cannot negate {}", other.type_name()),
                        )),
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

    fn construct_struct(
        &mut self,
        line: usize,
        def: &StructDef,
        args: Vec<Value>,
    ) -> Result<Value, RuntimeError> {
        if args.len() > def.fields.len() {
            return Err(RuntimeError::new(
                line,
                format!(
                    "`{}` expects at most {} field(s), got {}",
                    def.name,
                    def.fields.len(),
                    args.len()
                ),
            ));
        }
        let mut fields = Vec::with_capacity(def.fields.len());
        for (index, field) in def.fields.iter().enumerate() {
            let value = if let Some(arg) = args.get(index) {
                arg.clone()
            } else if let Some(default) = &field.default {
                self.eval(default, line)?
            } else {
                Value::Null
            };
            fields.push((field.name.clone(), value));
        }
        Ok(Value::Struct(Rc::new(RefCell::new(StructInstance {
            type_name: def.name.clone(),
            fields,
        }))))
    }

    fn call_struct_method(
        &mut self,
        line: usize,
        instance: Rc<RefCell<StructInstance>>,
        method: &str,
        args: Vec<Value>,
    ) -> Result<Value, RuntimeError> {
        let type_name = instance.borrow().type_name.clone();
        let symbol = self
            .struct_methods
            .get(&type_name)
            .and_then(|methods| methods.get(method))
            .copied();
        let Some(symbol) = symbol else {
            return Err(RuntimeError::new(
                line,
                format!("`{type_name}` has no method `{method}`"),
            ));
        };
        let mut call_args = Vec::with_capacity(args.len() + 1);
        call_args.push(Value::Struct(instance));
        call_args.extend(args);
        self.call_function(line, symbol, call_args)
    }

    fn call_function(
        &mut self,
        line: usize,
        name: Symbol,
        args: Vec<Value>,
    ) -> Result<Value, RuntimeError> {
        let interner = self.interner;
        let full_name = interner.name(name);
        if full_name.contains("::")
            && let Some((library, function)) = self.extern_functions.get(full_name).cloned()
        {
            return self.call_extern(line, &library, &function, args);
        }
        if let Some(function) = self.functions.get(&name).cloned() {
            if Some(name) == self.main_sym {
                self.called_main = true;
            }
            if args.len() > function.params.len() {
                return Err(RuntimeError::new(
                    line,
                    format!(
                        "`{}` expects at most {} argument(s), got {}",
                        interner.name(name),
                        function.params.len(),
                        args.len()
                    ),
                ));
            }
            let mut env: SymbolMap<Value> = new_symbol_map(function.params.len());
            for (index, param) in function.params.iter().enumerate() {
                let value = if let Some(value) = args.get(index) {
                    value.clone()
                } else if let Some(default) = &param.default {
                    let saved = std::mem::replace(&mut self.variables, env.clone());
                    let evaluated = self.eval(default, line);
                    self.variables = saved;
                    evaluated?
                } else {
                    return Err(RuntimeError::new(
                        line,
                        format!(
                            "missing argument `{}` for `{}`",
                            interner.name(param.name),
                            interner.name(name)
                        ),
                    ));
                };
                env.insert(param.name, value);
            }
            let saved = std::mem::replace(&mut self.variables, env);
            self.call_stack.push(name);
            let result = self.exec_block(&function.body);
            self.call_stack.pop();
            self.variables = saved;
            let flow = match result {
                Ok(flow) => flow,
                Err(mut error) => {
                    self.attach_call_frame(&mut error, interner.name(name), line);
                    return Err(error);
                }
            };
            return match flow {
                Flow::Return(_, value) => Ok(value),
                Flow::Next => Ok(Value::Null),
                Flow::Break(l) => {
                    Err(self.scope_error(RuntimeError::new(l, "`break` outside of a loop")))
                }
                Flow::Continue(l) => {
                    Err(self.scope_error(RuntimeError::new(l, "`continue` outside of a loop")))
                }
                Flow::Exit => Err(self.scope_error(RuntimeError::new(
                    line,
                    "`exit` is only allowed outside of functions",
                ))),
            };
        }
        self.call_builtin(line, interner.name(name), args)
    }

    fn call_extern(
        &mut self,
        line: usize,
        library: &Rc<RefCell<ExternLibrary>>,
        function: &ExternFn,
        args: Vec<Value>,
    ) -> Result<Value, RuntimeError> {
        let symbol = self.interner.name(function.name).to_string();
        if args.len() != function.params.len() {
            return Err(RuntimeError::new(
                line,
                format!(
                    "`{symbol}` expects {} argument(s), got {}",
                    function.params.len(),
                    args.len()
                ),
            ));
        }
        let param_names: Vec<(&str, ExternType)> = function
            .params
            .iter()
            .map(|(name, ty)| (self.interner.name(*name), *ty))
            .collect();
        let library = library.borrow();
        native::call_extern(&library, &symbol, &param_names, function.ret, &args)
            .map_err(|message| RuntimeError::new(line, message))
    }

    fn join_workers(&mut self) -> Result<(), RuntimeError> {
        let workers = std::mem::take(&mut self.workers);
        for worker in workers {
            match worker.handle.join() {
                Ok(Ok(())) => {}
                Ok(Err(message)) => {
                    return Err(RuntimeError::new(
                        worker.line,
                        format!("worker `{}` failed: {message}", worker.name),
                    ));
                }
                Err(_) => {
                    return Err(RuntimeError::new(
                        worker.line,
                        format!("worker `{}` panicked", worker.name),
                    ));
                }
            }
        }
        Ok(())
    }

    /// Calls a plugin hook when the script defines one, passing the run context dict
    fn call_hook(
        &mut self,
        name: &str,
        context: &RunContext,
        status: i64,
        error: Option<&str>,
    ) -> Result<(), RuntimeError> {
        let Some(symbol) = self.interner.lookup(name) else {
            return Ok(());
        };
        let Some(function) = self.functions.get(&symbol).cloned() else {
            return Ok(());
        };
        let mut map = BTreeMap::new();
        map.insert("event".to_string(), Value::Str(Rc::from(name)));
        map.insert(
            "command".to_string(),
            Value::Str(Rc::from(context.command.as_str())),
        );
        map.insert(
            "target".to_string(),
            Value::Str(Rc::from(context.target.as_str())),
        );
        let args: Vec<Value> = self
            .args
            .iter()
            .map(|arg| Value::Str(Rc::from(arg.as_str())))
            .collect();
        map.insert("args".to_string(), Value::List(Rc::new(RefCell::new(args))));
        if let Some(dir) = &context.project_dir {
            map.insert("project".to_string(), Value::Str(Rc::from(dir.as_str())));
        }
        map.insert("status".to_string(), Value::Int(status));
        map.insert(
            "error".to_string(),
            match error {
                Some(message) => Value::Option(Rc::new(Some(Value::Str(Rc::from(message))))),
                None => Value::Option(Rc::new(None)),
            },
        );
        let line = function.line;
        let context_value = Value::Dict(Rc::new(RefCell::new(map)));
        self.call_function(line, symbol, vec![context_value])?;
        Ok(())
    }

    /// Calls the reserved `main` function when the script defines one and did not
    /// call it itself. `Ok(..)` (or any non-Result value) is success, `Err(..)` fails
    /// the script with the error message.
    fn run_entry_main(&mut self) -> Result<(), RuntimeError> {
        let Some(main_sym) = self.main_sym else {
            return Ok(());
        };
        let Some(function) = self.functions.get(&main_sym).cloned() else {
            return Ok(());
        };
        if self.called_main {
            return Ok(());
        }
        let line = function.line;
        let value = match self.call_function(line, main_sym, Vec::new()) {
            Ok(value) => value,
            Err(mut error) => {
                let (file, resolved) = self.location_for_line(line);
                if error.trace.len() > 1
                    && error.trace.last().is_some_and(|frame| {
                        frame.function == "main" && frame.line == resolved && frame.file == file
                    })
                {
                    error.trace.pop();
                }
                return Err(error);
            }
        };
        if let Value::Result(result) = &value
            && let StdResult::Err(error) = &**result
        {
            let (file, resolved) = self.location_for_line(line);
            let mut failure =
                RuntimeError::new(resolved, format!("main returned Err({})", error.to_text()));
            failure.trace.push(ErrorFrame {
                function: "main".to_string(),
                line: resolved,
                file,
            });
            return Err(failure);
        }
        Ok(())
    }

    fn location_for_line(&self, line: usize) -> (Option<String>, usize) {
        self.source_map.resolve(line)
    }

    /// Adds the failing scope (first error) or the caller scope to the trace
    fn attach_call_frame(&mut self, error: &mut RuntimeError, function: &str, call_line: usize) {
        if error.trace.is_empty() {
            let (file, line) = self.location_for_line(error.line);
            error.line = line;
            error.trace.push(ErrorFrame {
                function: function.to_string(),
                line,
                file,
            });
        }
        let caller = self
            .call_stack
            .last()
            .map(|symbol| self.interner.name(*symbol).to_string())
            .unwrap_or_else(|| "main".to_string());
        let (file, line) = self.location_for_line(call_line);
        error.trace.push(ErrorFrame {
            function: caller,
            line,
            file,
        });
    }

    /// An error produced by the interpreter itself inside the current function
    fn scope_error(&self, mut error: RuntimeError) -> RuntimeError {
        if error.trace.is_empty() {
            let function = self
                .call_stack
                .last()
                .map(|symbol| self.interner.name(*symbol).to_string())
                .unwrap_or_else(|| "main".to_string());
            let (file, line) = self.location_for_line(error.line);
            error.line = line;
            error.trace.push(ErrorFrame {
                function,
                line,
                file,
            });
        }
        error
    }
}

/// Namespace for `extern "…"` calls: a bare name is used as-is, a path becomes
/// the file stem with non-identifier characters replaced by `_`
fn extern_namespace(spec: &str) -> String {
    let is_ident = {
        let mut chars = spec.chars();
        matches!(chars.next(), Some(c) if c.is_alphabetic() || c == '_')
            && chars.all(|c| c.is_alphanumeric() || c == '_')
    };
    if is_ident {
        return spec.to_string();
    }
    let file = spec.rsplit(['/', '\\']).next().unwrap_or(spec);
    let stem = file.rsplit_once('.').map(|(stem, _)| stem).unwrap_or(file);
    let mut namespace: String = stem
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '_' { c } else { '_' })
        .collect();
    if namespace.is_empty() || namespace.starts_with(|c: char| c.is_ascii_digit()) {
        namespace.insert(0, '_');
    }
    namespace
}

mod builtins;
mod methods;
mod ops;

use ops::*;
