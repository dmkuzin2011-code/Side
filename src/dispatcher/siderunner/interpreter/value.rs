use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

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

/// Thread-safe shared mutable cell: cloning shares the same allocation and
/// every access locks a per-object mutex
pub struct Shared<T>(Arc<Mutex<T>>);

impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: fmt::Debug> fmt::Debug for Shared<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Shared").field(&*self.borrow()).finish()
    }
}

impl<T> Shared<T> {
    pub fn new(value: T) -> Self {
        Self(Arc::new(Mutex::new(value)))
    }

    pub fn borrow(&self) -> MutexGuard<'_, T> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub fn borrow_mut(&self) -> MutexGuard<'_, T> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub fn ptr_eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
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
    Str(Arc<str>),
    /// Result of an `f"…"` literal: a separate string subtype with `.format()`
    FString(Arc<str>),
    Bool(bool),
    Null,
    Array(Shared<Vec<Value>>),
    List(Shared<Vec<Value>>),
    Dict(Shared<BTreeMap<String, Value>>),
    Result(Arc<StdResult>),
    Option(Arc<Option<Value>>),
    File(Shared<FileHandle>),
    Process(Shared<std::process::Child>),
    Listener(Shared<ListenerHandle>),
    Connection(Shared<ConnectionHandle>),
    Library(Shared<LibraryHandle>),
    Buffer(Shared<BufferHandle>),
    Struct(Shared<StructInstance>),
    Channel(Arc<ChannelHandle>),
    Mutex(Arc<LockShared>),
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
                a.ptr_eq(b) || *a.borrow() == *b.borrow()
            }
            (Value::Dict(a), Value::Dict(b)) => a.ptr_eq(b) || *a.borrow() == *b.borrow(),
            (Value::Result(a), Value::Result(b)) => match (&**a, &**b) {
                (StdResult::Ok(x), StdResult::Ok(y)) => x == y,
                (StdResult::Err(x), StdResult::Err(y)) => x == y,
                _ => false,
            },
            (Value::Option(a), Value::Option(b)) => a == b,
            (Value::File(a), Value::File(b)) => a.ptr_eq(b),
            (Value::Process(a), Value::Process(b)) => a.ptr_eq(b),
            (Value::Listener(a), Value::Listener(b)) => a.ptr_eq(b),
            (Value::Connection(a), Value::Connection(b)) => a.ptr_eq(b),
            (Value::Library(a), Value::Library(b)) => a.ptr_eq(b),
            (Value::Buffer(a), Value::Buffer(b)) => a.ptr_eq(b),
            (Value::Channel(a), Value::Channel(b)) => {
                Arc::ptr_eq(a, b) || Arc::ptr_eq(&a.shared, &b.shared)
            }
            (Value::Mutex(a), Value::Mutex(b)) => Arc::ptr_eq(a, b),
            (Value::Struct(a), Value::Struct(b)) => {
                a.ptr_eq(b) || {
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
            | Value::Struct(_)
            | Value::Channel(_)
            | Value::Mutex(_) => true,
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
            Value::Channel(channel) => format!("Channel({})", channel.shared.capacity()),
            Value::Mutex(lock) => format!("Mutex({})", if lock.is_locked() { "locked" } else { "unlocked" }),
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
            Value::Channel(_) => "channel",
            Value::Mutex(_) => "mutex",
        }
        .to_string()
    }
}

/// A channel shared between workers; values are shared by reference
#[derive(Debug)]
pub struct ChannelHandle {
    pub shared: Arc<ChannelShared>,
}

impl ChannelHandle {
    pub fn new(capacity: usize) -> Self {
        Self {
            shared: Arc::new(ChannelShared::new(capacity)),
        }
    }
}

#[derive(Debug)]
struct ChannelState {
    queue: VecDeque<(u64, Value)>,
    next_id: u64,
    capacity: usize,
    closed: bool,
}

#[derive(Debug)]
pub struct ChannelShared {
    state: Mutex<ChannelState>,
    not_empty: Condvar,
    not_full: Condvar,
}

impl ChannelShared {
    pub fn new(capacity: usize) -> Self {
        Self {
            state: Mutex::new(ChannelState {
                queue: VecDeque::new(),
                next_id: 0,
                capacity,
                closed: false,
            }),
            not_empty: Condvar::new(),
            not_full: Condvar::new(),
        }
    }

    pub fn capacity(&self) -> usize {
        self.lock().capacity
    }

    fn lock(&self) -> MutexGuard<'_, ChannelState> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub fn send(&self, item: Value) -> Result<(), String> {
        let mut state = self.lock();
        loop {
            if state.closed {
                return Err("send on closed channel".into());
            }
            if state.capacity == 0 {
                let id = state.next_id;
                state.next_id = state.next_id.wrapping_add(1);
                state.queue.push_back((id, item));
                self.not_empty.notify_one();
                while state.queue.iter().any(|(queued, _)| *queued == id) {
                    if state.closed {
                        if let Some(position) =
                            state.queue.iter().position(|(queued, _)| *queued == id)
                        {
                            state.queue.remove(position);
                        }
                        return Err("send on closed channel".into());
                    }
                    state = self
                        .not_full
                        .wait(state)
                        .unwrap_or_else(|error| error.into_inner());
                }
                return Ok(());
            } else if state.queue.len() < state.capacity {
                state.queue.push_back((0, item));
                self.not_empty.notify_one();
                return Ok(());
            } else {
                state = self
                    .not_full
                    .wait(state)
                    .unwrap_or_else(|error| error.into_inner());
            }
        }
    }

    pub fn try_send(&self, item: Value) -> Result<bool, String> {
        let mut state = self.lock();
        if state.closed {
            return Err("send on closed channel".into());
        }
        if state.capacity == 0 || state.queue.len() >= state.capacity {
            return Ok(false);
        }
        state.queue.push_back((0, item));
        self.not_empty.notify_one();
        Ok(true)
    }

    pub fn receive(&self) -> Option<Value> {
        let mut state = self.lock();
        loop {
            if let Some((_, item)) = state.queue.pop_front() {
                self.not_full.notify_all();
                return Some(item);
            }
            if state.closed {
                return None;
            }
            state = self
                .not_empty
                .wait(state)
                .unwrap_or_else(|error| error.into_inner());
        }
    }

    pub fn try_receive(&self) -> Option<Value> {
        let mut state = self.lock();
        let item = state.queue.pop_front().map(|(_, item)| item);
        if item.is_some() {
            self.not_full.notify_all();
        }
        item
    }

    pub fn close(&self) {
        let mut state = self.lock();
        state.closed = true;
        self.not_empty.notify_all();
        self.not_full.notify_all();
    }

    pub fn len(&self) -> usize {
        self.lock().queue.len()
    }

    pub fn is_closed(&self) -> bool {
        self.lock().closed
    }
}

/// A simple blocking lock usable as an explicit critical-section guard
#[derive(Debug, Default)]
pub struct LockShared {
    locked: Mutex<bool>,
    condvar: Condvar,
}

impl LockShared {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock_state(&self) -> MutexGuard<'_, bool> {
        self.locked.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub fn lock(&self) {
        let mut locked = self.lock_state();
        while *locked {
            locked = self
                .condvar
                .wait(locked)
                .unwrap_or_else(|error| error.into_inner());
        }
        *locked = true;
    }

    pub fn try_lock(&self) -> bool {
        let mut locked = self.lock_state();
        if *locked {
            false
        } else {
            *locked = true;
            true
        }
    }

    pub fn unlock(&self) {
        let mut locked = self.lock_state();
        *locked = false;
        self.condvar.notify_one();
    }

    pub fn is_locked(&self) -> bool {
        *self.lock_state()
    }
}
