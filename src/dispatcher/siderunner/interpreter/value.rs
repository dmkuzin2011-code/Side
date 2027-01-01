use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;

use super::stdlib::buffer::BufferHandle;
use super::stdlib::native::LibraryHandle;
use super::stdlib::net::{ConnectionHandle, ListenerHandle};

/// Fixed-width integer kinds: the explicit-width typing used at FFI boundaries
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntKind {
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
}

impl IntKind {
    pub fn name(self) -> &'static str {
        match self {
            IntKind::I8 => "int8",
            IntKind::I16 => "int16",
            IntKind::I32 => "int32",
            IntKind::I64 => "int64",
            IntKind::U8 => "uint8",
            IntKind::U16 => "uint16",
            IntKind::U32 => "uint32",
            IntKind::U64 => "uint64",
        }
    }

    pub fn bits(self) -> u32 {
        match self {
            IntKind::I8 | IntKind::U8 => 8,
            IntKind::I16 | IntKind::U16 => 16,
            IntKind::I32 | IntKind::U32 => 32,
            IntKind::I64 | IntKind::U64 => 64,
        }
    }

    pub fn signed(self) -> bool {
        matches!(
            self,
            IntKind::I8 | IntKind::I16 | IntKind::I32 | IntKind::I64
        )
    }

    /// Truncates `value` to the width, keeping two's complement bit patterns
    pub fn wrap(self, value: i128) -> i128 {
        let bits = self.bits();
        let modulus = 1i128 << bits;
        let masked = value.rem_euclid(modulus);
        if self.signed() && masked >= modulus / 2 {
            masked - modulus
        } else {
            masked
        }
    }

    /// Result kind of an arithmetic operation on two integer kinds
    pub fn promote(a: IntKind, b: IntKind) -> IntKind {
        if a == b {
            return a;
        }
        if a.bits() == b.bits() {
            if a.signed() == b.signed() {
                return a;
            }
            return match a.bits() {
                8 => IntKind::I16,
                16 => IntKind::I32,
                _ => IntKind::I64,
            };
        }
        if a.bits() > b.bits() { a } else { b }
    }
}

#[derive(Debug, Clone)]
pub enum Value {
    Int(i64),
    Float(f64),
    /// Integer with an explicit fixed width, produced by `int8(…)`, `uint32(…)`, FFI calls…
    TypedInt(i128, IntKind),
    /// Single-precision float, produced by `float32(…)` or FFI calls
    Float32(f32),
    Str(Rc<str>),
    /// Result of an `f"…"` literal: a separate string subtype with `.format()`
    FString(Rc<str>),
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
    Buffer(Rc<RefCell<BufferHandle>>),
    Struct(Rc<RefCell<StructInstance>>),
}

/// Instance of a user-defined `struct`: shared by reference, fields keep declaration order
#[derive(Debug, Clone)]
pub struct StructInstance {
    pub type_name: String,
    pub fields: Vec<(String, Value)>,
}

impl StructInstance {
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.fields
            .iter()
            .find(|(field, _)| field == name)
            .map(|(_, value)| value)
    }

    pub fn set(&mut self, name: &str, value: Value) -> bool {
        if let Some((_, slot)) = self.fields.iter_mut().find(|(field, _)| field == name) {
            *slot = value;
            true
        } else {
            false
        }
    }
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
            (Value::Int(a), Value::Float32(b)) => *a as f64 == *b as f64,
            (Value::Float32(a), Value::Int(b)) => *a as f64 == *b as f64,
            (Value::Float(a), Value::Float32(b)) => *a == *b as f64,
            (Value::Float32(a), Value::Float(b)) => *a as f64 == *b,
            (Value::Float32(a), Value::Float32(b)) => a == b,
            (Value::TypedInt(a, _), Value::TypedInt(b, _)) => a == b,
            (Value::Int(a), Value::TypedInt(b, _)) | (Value::TypedInt(b, _), Value::Int(a)) => {
                *a as i128 == *b
            }
            (Value::TypedInt(a, _), Value::Float(b)) | (Value::Float(b), Value::TypedInt(a, _)) => {
                *a as f64 == *b
            }
            (Value::TypedInt(a, _), Value::Float32(b))
            | (Value::Float32(b), Value::TypedInt(a, _)) => *a as f64 == *b as f64,
            (Value::Str(a) | Value::FString(a), Value::Str(b) | Value::FString(b)) => a == b,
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
            (Value::Buffer(a), Value::Buffer(b)) => Rc::ptr_eq(a, b),
            (Value::Struct(a), Value::Struct(b)) => {
                Rc::ptr_eq(a, b) || {
                    let a = a.borrow();
                    let b = b.borrow();
                    a.type_name == b.type_name
                        && a.fields.len() == b.fields.len()
                        && a.fields
                            .iter()
                            .all(|(name, value)| b.get(name) == Some(value))
                }
            }
            _ => false,
        }
    }
}

fn format_items(items: &[Value]) -> String {
    let parts: Vec<String> = items.iter().map(Value::to_text).collect();
    format!("[{}]", parts.join(", "))
}

fn format_float(f: f64) -> String {
    if f.is_finite() && f.fract() == 0.0 {
        format!("{f:.1}")
    } else {
        f.to_string()
    }
}

impl Value {
    /// Text when the value is a string or an f-string
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(text) | Value::FString(text) => Some(text),
            _ => None,
        }
    }

    pub fn truthy(&self) -> bool {
        match self {
            Value::Int(n) => *n != 0,
            Value::Float(f) => *f != 0.0,
            Value::TypedInt(n, _) => *n != 0,
            Value::Float32(f) => *f != 0.0,
            Value::Str(s) | Value::FString(s) => !s.is_empty(),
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
            | Value::Library(_)
            | Value::Buffer(_)
            | Value::Struct(_) => true,
        }
    }

    pub fn to_text(&self) -> String {
        match self {
            Value::Int(n) => n.to_string(),
            Value::Float(f) => format_float(*f),
            Value::Float32(f) => format_float(*f as f64),
            Value::TypedInt(n, _) => n.to_string(),
            Value::Str(s) | Value::FString(s) => s.to_string(),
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
            Value::Buffer(buffer) => match buffer.borrow().size() {
                Ok(size) => format!("Buffer({size})"),
                Err(_) => "Buffer(freed)".into(),
            },
            Value::Struct(instance) => {
                let instance = instance.borrow();
                let fields: Vec<String> = instance
                    .fields
                    .iter()
                    .map(|(name, value)| format!("{name}: {}", value.to_text()))
                    .collect();
                format!("{} {{ {} }}", instance.type_name, fields.join(", "))
            }
        }
    }

    pub fn type_name(&self) -> String {
        match self {
            Value::Int(_) => "int",
            Value::Float(_) => "float",
            Value::TypedInt(_, kind) => kind.name(),
            Value::Float32(_) => "float32",
            Value::Str(_) => "string",
            Value::FString(_) => "fstring",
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
            Value::Buffer(_) => "buffer",
            Value::Struct(instance) => return instance.borrow().type_name.clone(),
        }
        .to_string()
    }
}
