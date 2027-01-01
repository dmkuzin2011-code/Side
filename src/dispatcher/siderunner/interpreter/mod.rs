mod analyzer;
mod ast;
mod eval;
mod formatter;
mod lexer;
mod modules;
mod parser;
mod runner;
mod stdlib;
mod value;

// Public surface of the interpreter; some items are used only by the test module
#[allow(unused_imports)]
pub use analyzer::{Warning, analyze};
pub use ast::{BinaryOp, Expr, LValue, Param, Pattern, Stmt, UnaryOp};
#[allow(unused_imports)]
pub use eval::{
    CommandRunner, ErrorFrame, RunContext, RuntimeError, execute, execute_with_args,
    execute_with_context, execute_with_source,
};
#[allow(unused_imports)]
pub use formatter::{FormatOptions, format_source};
pub use lexer::{FPart, Part, TokenKind, Word, lex};
#[allow(unused_imports)]
pub use modules::{PluginSource, SourceLocation, SourceMap, expand_includes, expand_with_plugins};
#[allow(unused_imports)]
pub use parser::{ParseError, parse};
pub use runner::run_script;
pub use stdlib::resolve_program;
#[allow(unused_imports)]
pub use value::{FileMode, StdResult, Value};
