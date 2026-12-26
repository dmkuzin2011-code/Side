use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::Rc;

use super::super::ast::BinaryOp;
use super::super::value::{StdResult, Value};
use super::RuntimeError;

pub(super) fn result_value(result: Result<String, String>) -> Value {
    match result {
        Ok(body) => Value::Result(Rc::new(StdResult::Ok(Value::Str(body)))),
        Err(error) => Value::Result(Rc::new(StdResult::Err(Value::Str(error)))),
    }
}

pub(super) fn no_method(method: &str, type_name: &str, line: usize) -> RuntimeError {
    RuntimeError {
        line,
        message: format!("`{type_name}` has no method `{method}`"),
    }
}

pub(super) fn is_utf8_name(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "utf-8" | "utf8" | "utf_8"
    )
}

pub(super) fn check_arity(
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

pub(super) fn normalize_index(index: i64, len: usize, line: usize) -> Result<usize, RuntimeError> {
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

pub(super) fn index_get(object: &Value, index: &Value, line: usize) -> Result<Value, RuntimeError> {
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
            map.borrow().get(key).cloned().ok_or_else(|| RuntimeError {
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

pub(super) fn index_set(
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
pub(super) enum Arith {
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

pub(super) fn numeric_pair(left: &Value, right: &Value) -> Option<(f64, f64)> {
    match (left, right) {
        (Value::Int(a), Value::Int(b)) => Some((*a as f64, *b as f64)),
        (Value::Int(a), Value::Float(b)) => Some((*a as f64, *b)),
        (Value::Float(a), Value::Int(b)) => Some((*a, *b as f64)),
        (Value::Float(a), Value::Float(b)) => Some((*a, *b)),
        _ => None,
    }
}

pub(super) fn values_equal(left: &Value, right: &Value) -> bool {
    if matches!(
        (left, right),
        (Value::Int(_), Value::Float(_)) | (Value::Float(_), Value::Int(_))
    ) {
        return numeric_pair(left, right).is_some_and(|(a, b)| a == b);
    }
    left == right
}

pub(super) fn arithmetic(
    op: Arith,
    left: Value,
    right: Value,
    line: usize,
) -> Result<Value, RuntimeError> {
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

pub(super) fn apply_binary(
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

pub(super) fn compare_order(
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

pub(super) fn division_by_zero(line: usize, what: &str) -> RuntimeError {
    RuntimeError {
        line,
        message: format!("{what} by zero"),
    }
}

pub(super) fn type_error(verb: &str, left: &Value, right: &Value, line: usize) -> RuntimeError {
    RuntimeError {
        line,
        message: format!(
            "cannot {verb} {} and {}",
            left.type_name(),
            right.type_name()
        ),
    }
}
