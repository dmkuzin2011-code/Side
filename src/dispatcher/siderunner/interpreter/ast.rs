use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

use super::lexer::Part;

/// Interned identifier or string literal id
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Symbol(pub u32);

/// FNV-1a hasher for the interner table: faster than SipHash on short names
#[derive(Default)]
struct NameHasher(u64);

impl Hasher for NameHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        let mut hash = if self.0 == 0 { 0xcbf2_9ce4_8422_2325 } else { self.0 };
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        self.0 = hash;
    }
}

/// Maps names to `Symbol` ids once per parse, so the AST and the runtime never
/// hash or clone strings for variable and function lookups
#[derive(Debug, Clone, Default)]
pub struct Interner {
    names: Vec<String>,
    ids: HashMap<String, u32, BuildHasherDefault<NameHasher>>,
}

impl Interner {
    pub fn intern(&mut self, name: &str) -> Symbol {
        if let Some(id) = self.ids.get(name) {
            return Symbol(*id);
        }
        let id = self.names.len() as u32;
        self.names.push(name.to_string());
        self.ids.insert(name.to_string(), id);
        Symbol(id)
    }

    pub fn name(&self, symbol: Symbol) -> &str {
        &self.names[symbol.0 as usize]
    }

    pub fn lookup(&self, name: &str) -> Option<Symbol> {
        self.ids.get(name).map(|id| Symbol(*id))
    }

    pub fn names(&self) -> &[String] {
        &self.names
    }
}

/// A parsed script: statements plus the name table their symbols refer to
#[derive(Debug, Clone)]
pub struct Program {
    pub stmts: Vec<Stmt>,
    pub interner: Interner,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Not,
    Negate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Modulo,
    Eq,
    NotEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    And,
    Or,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FStringPart {
    Text(String),
    Expr(Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Int(i64),
    Float(f64),
    Str(Symbol),
    Bool(bool),
    Var(Symbol),
    /// String with `$var` interpolation, e.g. `"hello $name"`
    Template(Vec<Part>),
    /// Python-like f-string: `f"hello {name}"`
    FString(Vec<FStringPart>),
    /// Field access on a struct: `self.x`, `point.x`
    Field {
        line: usize,
        object: Box<Expr>,
        name: String,
    },
    /// Output of `$(command args...)`, trimmed
    Capture {
        line: usize,
        name: Box<Expr>,
        args: Vec<Expr>,
    },
    ArrayLit(Vec<Expr>),
    /// `[value; count]` — fixed-size array filled with `value`
    ArrayRepeat {
        line: usize,
        value: Box<Expr>,
        count: Box<Expr>,
    },
    /// `Vec[1, 2, 3]` — dynamic list
    ListLit(Vec<Expr>),
    DictLit(Vec<(Expr, Expr)>),
    Range {
        line: usize,
        start: Box<Expr>,
        end: Box<Expr>,
    },
    Index {
        line: usize,
        object: Box<Expr>,
        index: Box<Expr>,
    },
    Call {
        line: usize,
        name: Symbol,
        args: Vec<Expr>,
    },
    MethodCall {
        line: usize,
        object: Box<Expr>,
        method: String,
        args: Vec<Expr>,
    },
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Pattern {
    Ok(Symbol),
    Err(Symbol),
    Some(Symbol),
    None,
    Literal(Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    pub name: Symbol,
    pub default: Option<Expr>,
}

/// C ABI types used by `extern` declarations
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternType {
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
    F32,
    F64,
    Bool,
    Str,
    Ptr,
    Buffer,
    Void,
}

impl ExternType {
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "int8" | "i8" => Self::I8,
            "int16" | "i16" => Self::I16,
            "int32" | "i32" => Self::I32,
            "int64" | "i64" => Self::I64,
            "uint8" | "u8" => Self::U8,
            "uint16" | "u16" => Self::U16,
            "uint32" | "u32" => Self::U32,
            "uint64" | "u64" => Self::U64,
            "float32" | "f32" => Self::F32,
            "float64" | "float" | "f64" => Self::F64,
            "bool" => Self::Bool,
            "string" | "str" => Self::Str,
            "ptr" | "pointer" => Self::Ptr,
            "Buffer" | "buffer" => Self::Buffer,
            "void" => Self::Void,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::I8 => "int8",
            Self::I16 => "int16",
            Self::I32 => "int32",
            Self::I64 => "int64",
            Self::U8 => "uint8",
            Self::U16 => "uint16",
            Self::U32 => "uint32",
            Self::U64 => "uint64",
            Self::F32 => "float32",
            Self::F64 => "float64",
            Self::Bool => "bool",
            Self::Str => "string",
            Self::Ptr => "ptr",
            Self::Buffer => "Buffer",
            Self::Void => "void",
        }
    }
}

/// One function signature inside an `extern` block
#[derive(Debug, Clone, PartialEq)]
pub struct ExternFn {
    pub name: Symbol,
    pub params: Vec<(Symbol, ExternType)>,
    pub ret: ExternType,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LValue {
    Var(Symbol),
    Index {
        object: Box<Expr>,
        index: Box<Expr>,
    },
    Field {
        object: Box<Expr>,
        name: String,
    },
}

/// One field in a `struct` declaration: `set x = 0` or `set x`
#[derive(Debug, Clone, PartialEq)]
pub struct FieldDef {
    pub name: String,
    pub default: Option<Expr>,
}

/// Runtime description of a `struct` type
#[derive(Debug, Clone, PartialEq)]
pub struct StructDef {
    pub name: String,
    pub line: usize,
    pub fields: Vec<FieldDef>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    Command {
        line: usize,
        name: Expr,
        args: Vec<Expr>,
    },
    Set {
        line: usize,
        target: LValue,
        value: Expr,
    },
    ExprStmt {
        line: usize,
        expr: Expr,
    },
    If {
        line: usize,
        /// `(condition, body)` pairs; more than one for `else if` / `elif`
        branches: Vec<(Expr, Vec<Stmt>)>,
        else_body: Option<Vec<Stmt>>,
    },
    While {
        line: usize,
        condition: Expr,
        body: Vec<Stmt>,
    },
    For {
        line: usize,
        var: Symbol,
        iterable: Expr,
        body: Vec<Stmt>,
    },
    Switch {
        line: usize,
        subject: Expr,
        /// `(line, values, body)` for each `case a, b { ... }`
        cases: Vec<(usize, Vec<Expr>, Vec<Stmt>)>,
        else_body: Option<Vec<Stmt>>,
    },
    Match {
        line: usize,
        subject: Expr,
        /// `(line, pattern, body)` for each `case <pattern> { ... }`
        arms: Vec<(usize, Pattern, Vec<Stmt>)>,
        else_body: Option<Vec<Stmt>>,
    },
    Function {
        line: usize,
        name: Symbol,
        params: Vec<Param>,
        body: Vec<Stmt>,
    },
    /// `struct Point { set x = 0; set y = 0 }`
    Struct {
        line: usize,
        name: Symbol,
        fields: Vec<FieldDef>,
    },
    /// `go worker(args...)` — starts a worker thread running a function
    Go {
        line: usize,
        name: Symbol,
        args: Vec<Expr>,
    },
    Extern {
        line: usize,
        /// Library path or bare name as written in `extern "…"`
        library: String,
        /// Optional namespace from `as name`; derived from the library name otherwise
        namespace: Option<String>,
        functions: Vec<ExternFn>,
    },
    /// `try { ... } catch [name] { ... }`: runtime errors from the body are
    /// bound to `name` (as a string) and the catch block runs instead
    Try {
        line: usize,
        body: Vec<Stmt>,
        catch_var: Symbol,
        catch_body: Vec<Stmt>,
    },
    Return {
        line: usize,
        value: Option<Expr>,
    },
    Break {
        line: usize,
    },
    Continue {
        line: usize,
    },
    Exit {
        line: usize,
    },
}
