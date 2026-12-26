use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;

use super::stdlib::native::LibraryHandle;
use super::stdlib::net::{ConnectionHandle, ListenerHandle};

#[derive(Debug, Clone)]
pub enum Value {
    Int(i64),
    Float(f64),
    Str(String),
    Bool(bool),
    Null,
    Array(Rc<RefCell<Vec<Value>>>),
    List(Rc<RefCell<Vec<Value>>>),
    Dict(Rc<RefCell<BTreeMap<String, Value>>>),
    Result(Rc<StdResult>),
    Option(Rc<Option<Value>>),
    File(Rc<RefCell<FileHandle>>),
    Process(Rc<RefCell<std::process::Child>>),
    Listener(Rc<RefCell<ListenerHandle>>),
    Connection(Rc<RefCell<ConnectionHandle>>),
    Library(Rc<RefCell<LibraryHandle>>),
}

#[derive(Debug, Clone)]
pub enum StdResult {
    Ok(Value),
    Err(Value),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileMode {
    Read,
    Write,
    Append,
    ReadWrite,
}

#[derive(Debug)]
pub struct FileHandle {
    pub path: PathBuf,
    pub mode: FileMode,
    pub closed: bool,
    pub started: bool,
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Value::Int(a), Value::Int(b)) => a == b,
            (Value::Float(a), Value::Float(b)) => a == b,
            (Value::Int(a), Value::Float(b)) => *a as f64 == *b,
            (Value::Float(a), Value::Int(b)) => *a == *b as f64,
            (Value::Str(a), Value::Str(b)) => a == b,
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Null, Value::Null) => true,
            (Value::Array(a), Value::Array(b)) | (Value::List(a), Value::List(b)) => {
                *a.borrow() == *b.borrow()
            }
            (Value::Dict(a), Value::Dict(b)) => *a.borrow() == *b.borrow(),
            (Value::Result(a), Value::Result(b)) => match (&**a, &**b) {
                (StdResult::Ok(x), StdResult::Ok(y)) => x == y,
                (StdResult::Err(x), StdResult::Err(y)) => x == y,
                _ => false,
            },
            (Value::Option(a), Value::Option(b)) => a == b,
            (Value::File(a), Value::File(b)) => Rc::ptr_eq(a, b),
            (Value::Process(a), Value::Process(b)) => Rc::ptr_eq(a, b),
            (Value::Listener(a), Value::Listener(b)) => Rc::ptr_eq(a, b),
            (Value::Connection(a), Value::Connection(b)) => Rc::ptr_eq(a, b),
            (Value::Library(a), Value::Library(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }
}

fn format_items(items: &[Value]) -> String {
    let parts: Vec<String> = items.iter().map(Value::to_text).collect();
    format!("[{}]", parts.join(", "))
}

impl Value {
    pub fn truthy(&self) -> bool {
        match self {
            Value::Int(n) => *n != 0,
            Value::Float(f) => *f != 0.0,
            Value::Str(s) => !s.is_empty(),
            Value::Bool(b) => *b,
            Value::Null => false,
            Value::Array(items) | Value::List(items) => !items.borrow().is_empty(),
            Value::Dict(map) => !map.borrow().is_empty(),
            Value::Result(_)
            | Value::Option(_)
            | Value::File(_)
            | Value::Process(_)
            | Value::Listener(_)
            | Value::Connection(_)
            | Value::Library(_) => true,
        }
    }

    pub fn to_text(&self) -> String {
        match self {
            Value::Int(n) => n.to_string(),
            Value::Float(f) => {
                if f.is_finite() && f.fract() == 0.0 {
                    format!("{f:.1}")
                } else {
                    f.to_string()
                }
            }
            Value::Str(s) => s.clone(),
            Value::Bool(b) => b.to_string(),
            Value::Null => "null".into(),
            Value::Array(items) | Value::List(items) => format_items(&items.borrow()),
            Value::Dict(map) => {
                let parts: Vec<String> = map
                    .borrow()
                    .iter()
                    .map(|(k, v)| format!("{k}: {}", v.to_text()))
                    .collect();
                format!("{{{}}}", parts.join(", "))
            }
            Value::Result(result) => match &**result {
                StdResult::Ok(value) => format!("Ok({})", value.to_text()),
                StdResult::Err(error) => format!("Err({})", error.to_text()),
            },
            Value::Option(option) => match &**option {
                Some(value) => format!("Some({})", value.to_text()),
                None => "None".into(),
            },
            Value::File(file) => format!("File({})", file.borrow().path.display()),
            Value::Process(process) => format!("Process({})", process.borrow().id()),
            Value::Listener(listener) => format!("Listener({})", listener.borrow().local_addr),
            Value::Connection(connection) => {
                format!("Connection({})", connection.borrow().peer_addr)
            }
            Value::Library(library) => format!("Library({})", library.borrow().path),
        }
    }

    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Int(_) => "int",
            Value::Float(_) => "float",
            Value::Str(_) => "string",
            Value::Bool(_) => "bool",
            Value::Null => "null",
            Value::Array(_) => "array",
            Value::List(_) => "vec",
            Value::Dict(_) => "dict",
            Value::Result(_) => "result",
            Value::Option(_) => "option",
            Value::File(_) => "file",
            Value::Process(_) => "process",
            Value::Listener(_) => "listener",
            Value::Connection(_) => "connection",
            Value::Library(_) => "library",
        }
    }
}
