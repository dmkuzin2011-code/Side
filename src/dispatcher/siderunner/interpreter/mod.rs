mod ast;
mod eval;
mod lexer;
mod modules;
mod parser;
mod runner;
mod stdlib;
mod value;

// Public surface of the interpreter; some items are used only by the test module
#[allow(unused_imports)]
pub use ast::{BinaryOp, Expr, LValue, Param, Pattern, Stmt, UnaryOp};
#[allow(unused_imports)]
pub use eval::{
    CommandRunner, ErrorFrame, RuntimeError, execute, execute_with_args, execute_with_source,
};
#[allow(unused_imports)]
pub use lexer::{Part, TokenKind, Word, lex};
#[allow(unused_imports)]
pub use modules::{SourceLocation, SourceMap, expand_includes};
#[allow(unused_imports)]
pub use parser::{ParseError, parse};
pub use runner::run_script;
#[allow(unused_imports)]
pub use value::{FileMode, StdResult, Value};
