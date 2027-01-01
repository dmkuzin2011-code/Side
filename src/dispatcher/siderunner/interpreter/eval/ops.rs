use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::Rc;

use super::super::ast::BinaryOp;
use super::super::value::{IntKind, StdResult, Value};
use super::RuntimeError;

pub(super) fn result_value(result: Result<String, String>) -> Value {
    match result {
        Ok(body) => Value::Result(Rc::new(StdResult::Ok(Value::Str(body.into())))),
        Err(error) => Value::Result(Rc::new(StdResult::Err(Value::Str(error.into())))),
    }
}

pub(super) fn no_method(method: &str, type_name: &str, line: usize) -> RuntimeError {
    RuntimeError::new(line, format!("`{type_name}` has no method `{method}`"))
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
        return Err(RuntimeError::new(
            line,
            format!(
                "`{name}` expects {expected} argument(s), got {}",
                args.len()
            ),
        ));
    }
    Ok(())
}

pub(super) fn normalize_index(index: i64, len: usize, line: usize) -> Result<usize, RuntimeError> {
    let len_i = len as i64;
    let resolved = if index < 0 { len_i + index } else { index };
    if resolved < 0 || resolved >= len_i {
        return Err(RuntimeError::new(
            line,
            format!("index {index} out of range (length {len})"),
        ));
    }
    Ok(resolved as usize)
}

pub(super) fn index_get(object: &Value, index: &Value, line: usize) -> Result<Value, RuntimeError> {
    match object {
        Value::Array(items) | Value::List(items) => {
            let Value::Int(index) = index else {
                return Err(RuntimeError::new(
                    line,
                    format!(
                        "{} index must be int, got {}",
                        object.type_name(),
                        index.type_name()
                    ),
                ));
            };
            let items = items.borrow();
            let position = normalize_index(*index, items.len(), line)?;
            Ok(items[position].clone())
        }
        Value::Dict(map) => {
            let (Value::Str(key) | Value::FString(key)) = index else {
                return Err(RuntimeError::new(
                    line,
                    format!("dict keys must be strings, got {}", index.type_name()),
                ));
            };
            map.borrow()
                .get(&**key)
                .cloned()
                .ok_or_else(|| RuntimeError::new(line, format!("key `{key}` not found")))
        }
        Value::Str(text) | Value::FString(text) => {
            let Value::Int(index) = index else {
                return Err(RuntimeError::new(
                    line,
                    format!("string index must be int, got {}", index.type_name()),
                ));
            };
            let chars: Vec<char> = text.chars().collect();
            let position = normalize_index(*index, chars.len(), line)?;
            Ok(Value::Str(chars[position].to_string().into()))
        }
        other => Err(RuntimeError::new(
            line,
            format!("{} cannot be indexed", other.type_name()),
        )),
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
                return Err(RuntimeError::new(
                    line,
                    format!(
                        "{} index must be int, got {}",
                        object.type_name(),
                        index.type_name()
                    ),
                ));
            };
            let mut items = items.borrow_mut();
            let position = normalize_index(index, items.len(), line)?;
            items[position] = value;
            Ok(())
        }
        Value::Dict(map) => {
            let (Value::Str(key) | Value::FString(key)) = index else {
                return Err(RuntimeError::new(
                    line,
                    format!("dict keys must be strings, got {}", index.type_name()),
                ));
            };
            map.borrow_mut().insert(key.to_string(), value);
            Ok(())
        }
        Value::Str(_) | Value::FString(_) => Err(RuntimeError::new(line, "strings are immutable")),
        other => Err(RuntimeError::new(
            line,
            format!("{} cannot be assigned by index", other.type_name()),
        )),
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

pub(super) fn as_f64(value: &Value) -> Option<f64> {
    match value {
        Value::Int(a) => Some(*a as f64),
        Value::TypedInt(a, _) => Some(*a as f64),
        Value::Float(a) => Some(*a),
        Value::Float32(a) => Some(*a as f64),
        _ => None,
    }
}

pub(super) fn numeric_pair(left: &Value, right: &Value) -> Option<(f64, f64)> {
    Some((as_f64(left)?, as_f64(right)?))
}

fn int_operand(value: &Value) -> Option<(i128, Option<IntKind>)> {
    match value {
        Value::Int(n) => Some((*n as i128, None)),
        Value::TypedInt(n, kind) => Some((*n, Some(*kind))),
        _ => None,
    }
}

pub(super) fn values_equal(left: &Value, right: &Value) -> bool {
    left == right
}

pub(super) fn arithmetic(
    op: Arith,
    left: Value,
    right: Value,
    line: usize,
) -> Result<Value, RuntimeError> {
    if let (Some((a, kind_a)), Some((b, kind_b))) = (int_operand(&left), int_operand(&right)) {
        let result_kind = match (kind_a, kind_b) {
            (None, None) => None,
            (Some(kind), None) | (None, Some(kind)) => Some(IntKind::promote(kind, IntKind::I64)),
            (Some(a), Some(b)) => Some(IntKind::promote(a, b)),
        };
        let raw = match op {
            Arith::Add => a.checked_add(b),
            Arith::Subtract => a.checked_sub(b),
            Arith::Multiply => a.checked_mul(b),
            Arith::Divide => {
                if b == 0 {
                    return Err(division_by_zero(line, "division"));
                }
                a.checked_div(b)
            }
            Arith::Modulo => {
                if b == 0 {
                    return Err(division_by_zero(line, "modulo"));
                }
                a.checked_rem(b)
            }
        };
        let Some(raw) = raw else {
            return Err(RuntimeError::new(line, "integer overflow"));
        };
        return match result_kind {
            None => Ok(Value::Int(raw as i64)),
            Some(kind) => Ok(Value::TypedInt(kind.wrap(raw), kind)),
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
    let single_precision = (matches!(left, Value::Float32(_))
        || matches!(right, Value::Float32(_)))
        && !matches!(left, Value::Float(_))
        && !matches!(right, Value::Float(_));
    if single_precision {
        Ok(Value::Float32(value as f32))
    } else {
        Ok(Value::Float(value))
    }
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
            (Value::Str(a) | Value::FString(a), Value::Str(b) | Value::FString(b)) => {
                let mut out = String::with_capacity(a.len() + b.len());
                out.push_str(a);
                out.push_str(b);
                Ok(Value::Str(out.into()))
            }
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
    if let (Value::Str(a) | Value::FString(a), Value::Str(b) | Value::FString(b)) = (left, right) {
        return Ok(Value::Bool(test(a.cmp(b))));
    }
    if let Some((a, b)) = numeric_pair(left, right) {
        let Some(ordering) = a.partial_cmp(&b) else {
            return Ok(Value::Bool(false));
        };
        return Ok(Value::Bool(test(ordering)));
    }
    Err(RuntimeError::new(
        line,
        format!(
            "cannot compare {} and {}",
            left.type_name(),
            right.type_name()
        ),
    ))
}

pub(super) fn division_by_zero(line: usize, what: &str) -> RuntimeError {
    RuntimeError::new(line, format!("{what} by zero"))
}

pub(super) fn type_error(verb: &str, left: &Value, right: &Value, line: usize) -> RuntimeError {
    RuntimeError::new(
        line,
        format!(
            "cannot {verb} {} and {}",
            left.type_name(),
            right.type_name()
        ),
    )
}
