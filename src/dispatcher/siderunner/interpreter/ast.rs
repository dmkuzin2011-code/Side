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
pub enum Expr {
    Int(i64),
    Float(f64),
    Str(Symbol),
    Bool(bool),
    Var(Symbol),
    /// String with `$var` interpolation, e.g. `"hello $name"`
    Template(Vec<Part>),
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

#[derive(Debug, Clone, PartialEq)]
pub enum LValue {
    Var(Symbol),
    Index { name: Symbol, index: Expr },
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
