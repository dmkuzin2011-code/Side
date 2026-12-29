use crate::dispatcher::CONSOLE;
use rich_rust::markup::escape;

use super::super::value::IntKind;
use super::*;

impl Interpreter<'_> {
    pub(super) fn call_method(
        &mut self,
        line: usize,
        object: Value,
        method: &str,
        args: Vec<Value>,
    ) -> Result<Value, RuntimeError> {
        match object {
            Value::List(items) => match method {
                "append" => {
                    check_arity(method, &args, 1, 1, line)?;
                    items.borrow_mut().push(args[0].clone());
                    Ok(Value::Null)
                }
                "extend" => {
                    check_arity(method, &args, 1, 1, line)?;
                    let extra = match &args[0] {
                        Value::List(other) | Value::Array(other) => other.borrow().clone(),
                        Value::Str(text) => {
                            text.chars().map(|c| Value::Str(c.to_string().into())).collect()
                        }
                        other => {
                            return Err(RuntimeError::new(
                                line,
                                format!("cannot extend vec with {}", other.type_name()),
                            ));
                        }
                    };
                    items.borrow_mut().extend(extra);
                    Ok(Value::Null)
                }
                "insert" => {
                    check_arity(method, &args, 2, 2, line)?;
                    let Value::Int(at) = args[0] else {
                        return Err(RuntimeError::new(line, "`insert` expects an int index"));
                    };
                    let len = items.borrow().len() as i64;
                    if at < 0 || at > len {
                        return Err(RuntimeError::new(
                            line,
                            format!("insert index {at} out of range (length {len})"),
                        ));
                    }
                    items.borrow_mut().insert(at as usize, args[1].clone());
                    Ok(Value::Null)
                }
                "pop" => {
                    check_arity(method, &args, 0, 1, line)?;
                    let mut items = items.borrow_mut();
                    if items.is_empty() {
                        return Err(RuntimeError::new(line, "pop from empty vec"));
                    }
                    let index = match args.first() {
                        None => items.len() as i64 - 1,
                        Some(Value::Int(index)) => {
                            normalize_index(*index, items.len(), line)? as i64
                        }
                        Some(other) => {
                            return Err(RuntimeError::new(
                                line,
                                format!("pop index must be int, got {}", other.type_name()),
                            ));
                        }
                    };
                    Ok(items.remove(index as usize))
                }
                "remove" => {
                    check_arity(method, &args, 1, 1, line)?;
                    let mut items = items.borrow_mut();
                    if let Some(position) = items.iter().position(|item| *item == args[0]) {
                        items.remove(position);
                        Ok(Value::Null)
                    } else {
                        Err(RuntimeError::new(
                            line,
                            format!("value {} not found in vec", args[0].to_text()),
                        ))
                    }
                }
                "index" => {
                    check_arity(method, &args, 1, 1, line)?;
                    let items = items.borrow();
                    items
                        .iter()
                        .position(|item| *item == args[0])
                        .map(|index| Value::Int(index as i64))
                        .ok_or_else(|| {
                            RuntimeError::new(
                                line,
                                format!("value {} not found in vec", args[0].to_text()),
                            )
                        })
                }
                "clear" => {
                    check_arity(method, &args, 0, 0, line)?;
                    items.borrow_mut().clear();
                    Ok(Value::Null)
                }
                "reverse" => {
                    check_arity(method, &args, 0, 0, line)?;
                    items.borrow_mut().reverse();
                    Ok(Value::Null)
                }
                "copy" => {
                    check_arity(method, &args, 0, 0, line)?;
                    Ok(Value::List(Rc::new(RefCell::new(items.borrow().clone()))))
                }
                "repeat" => {
                    check_arity(method, &args, 1, 1, line)?;
                    let Value::Int(count) = args[0] else {
                        return Err(RuntimeError::new(line, "`repeat` expects an int count"));
                    };
                    if count < 0 {
                        return Err(RuntimeError::new(
                            line,
                            format!("repeat count must not be negative: {count}"),
                        ));
                    }
                    let base = items.borrow().clone();
                    let mut out = Vec::with_capacity(base.len() * count as usize);
                    for _ in 0..count {
                        out.extend(base.iter().cloned());
                    }
                    Ok(Value::List(Rc::new(RefCell::new(out))))
                }
                _ => Err(no_method(method, "vec", line)),
            },
            Value::Array(items) => match method {
                "copy" => {
                    check_arity(method, &args, 0, 0, line)?;
                    Ok(Value::Array(Rc::new(RefCell::new(items.borrow().clone()))))
                }
                "to_list" => {
                    check_arity(method, &args, 0, 0, line)?;
                    Ok(Value::List(Rc::new(RefCell::new(items.borrow().clone()))))
                }
                "reverse" => {
                    check_arity(method, &args, 0, 0, line)?;
                    items.borrow_mut().reverse();
                    Ok(Value::Null)
                }
                _ => Err(no_method(method, "array", line)),
            },
            Value::Dict(map) => match method {
                "keys" => {
                    check_arity(method, &args, 0, 0, line)?;
                    let keys = map.borrow().keys().map(|key| Value::Str(key.clone().into())).collect();
                    Ok(Value::List(Rc::new(RefCell::new(keys))))
                }
                "values" => {
                    check_arity(method, &args, 0, 0, line)?;
                    let values = map.borrow().values().cloned().collect();
                    Ok(Value::List(Rc::new(RefCell::new(values))))
                }
                "get" => {
                    check_arity(method, &args, 1, 2, line)?;
                    let Value::Str(key) = &args[0] else {
                        return Err(RuntimeError::new(
                            line,
                            format!("dict keys must be strings, got {}", args[0].type_name()),
                        ));
                    };
                    Ok(map
                        .borrow()
                        .get(&**key)
                        .cloned()
                        .unwrap_or_else(|| args.get(1).cloned().unwrap_or(Value::Null)))
                }
                "contains" => {
                    check_arity(method, &args, 1, 1, line)?;
                    let Value::Str(key) = &args[0] else {
                        return Err(RuntimeError::new(
                            line,
                            format!("dict keys must be strings, got {}", args[0].type_name()),
                        ));
                    };
                    Ok(Value::Bool(map.borrow().contains_key(&**key)))
                }
                "pop" => {
                    check_arity(method, &args, 1, 1, line)?;
                    let Value::Str(key) = &args[0] else {
                        return Err(RuntimeError::new(
                            line,
                            format!("dict keys must be strings, got {}", args[0].type_name()),
                        ));
                    };
                    map.borrow_mut()
                        .remove(&**key)
                        .ok_or_else(|| RuntimeError::new(line, format!("key `{key}` not found")))
                }
                "clear" => {
                    check_arity(method, &args, 0, 0, line)?;
                    map.borrow_mut().clear();
                    Ok(Value::Null)
                }
                _ => Err(no_method(method, "dict", line)),
            },
            Value::Str(text) => match method {
                "upper" => {
                    check_arity(method, &args, 0, 0, line)?;
                    Ok(Value::Str(text.to_uppercase().into()))
                }
                "lower" => {
                    check_arity(method, &args, 0, 0, line)?;
                    Ok(Value::Str(text.to_lowercase().into()))
                }
                "strip" => {
                    check_arity(method, &args, 0, 0, line)?;
                    Ok(Value::Str(text.trim().to_string().into()))
                }
                "split" => {
                    check_arity(method, &args, 0, 1, line)?;
                    let parts: Vec<Value> = match args.first() {
                        None => text
                            .split_whitespace()
                            .map(|s| Value::Str(s.to_string().into()))
                            .collect(),
                        Some(Value::Str(sep)) => text
                            .split(&**sep)
                            .map(|s| Value::Str(s.to_string().into()))
                            .collect(),
                        Some(other) => {
                            return Err(RuntimeError::new(
                                line,
                                format!(
                                    "split separator must be a string, got {}",
                                    other.type_name()
                                ),
                            ));
                        }
                    };
                    Ok(Value::List(Rc::new(RefCell::new(parts))))
                }
                "replace" => {
                    check_arity(method, &args, 2, 2, line)?;
                    let (Value::Str(from), Value::Str(to)) = (&args[0], &args[1]) else {
                        return Err(RuntimeError::new(line, "`replace` expects two strings"));
                    };
                    Ok(Value::Str(text.replace(&**from, &**to).into()))
                }
                "contains" => {
                    check_arity(method, &args, 1, 1, line)?;
                    let Value::Str(needle) = &args[0] else {
                        return Err(RuntimeError::new(line, "`contains` expects a string"));
                    };
                    Ok(Value::Bool(text.contains(&**needle)))
                }
                "starts_with" => {
                    check_arity(method, &args, 1, 1, line)?;
                    let Value::Str(prefix) = &args[0] else {
                        return Err(RuntimeError::new(line, "`starts_with` expects a string"));
                    };
                    Ok(Value::Bool(text.starts_with(&**prefix)))
                }
                "ends_with" => {
                    check_arity(method, &args, 1, 1, line)?;
                    let Value::Str(suffix) = &args[0] else {
                        return Err(RuntimeError::new(line, "`ends_with` expects a string"));
                    };
                    Ok(Value::Bool(text.ends_with(&**suffix)))
                }
                "find" => {
                    check_arity(method, &args, 1, 1, line)?;
                    let Value::Str(needle) = &args[0] else {
                        return Err(RuntimeError::new(line, "`find` expects a string"));
                    };
                    let position = text
                        .find(&**needle)
                        .map(|byte_index| text[..byte_index].chars().count() as i64)
                        .unwrap_or(-1);
                    Ok(Value::Int(position))
                }
                _ => Err(no_method(method, "string", line)),
            },
            Value::Result(result) => match method {
                "is_ok" => {
                    check_arity(method, &args, 0, 0, line)?;
                    Ok(Value::Bool(matches!(&*result, StdResult::Ok(_))))
                }
                "is_err" => {
                    check_arity(method, &args, 0, 0, line)?;
                    Ok(Value::Bool(matches!(&*result, StdResult::Err(_))))
                }
                "unwrap" => {
                    check_arity(method, &args, 0, 0, line)?;
                    match &*result {
                        StdResult::Ok(value) => Ok(value.clone()),
                        StdResult::Err(error) => Err(RuntimeError::new(
                            line,
                            format!("unwrap on Err({})", error.to_text()),
                        )),
                    }
                }
                "unwrap_or" => {
                    check_arity(method, &args, 1, 1, line)?;
                    match &*result {
                        StdResult::Ok(value) => Ok(value.clone()),
                        StdResult::Err(_) => Ok(args[0].clone()),
                    }
                }
                "ok" => {
                    check_arity(method, &args, 0, 0, line)?;
                    Ok(Value::Option(Rc::new(match &*result {
                        StdResult::Ok(value) => Some(value.clone()),
                        StdResult::Err(_) => None,
                    })))
                }
                "err" => {
                    check_arity(method, &args, 0, 0, line)?;
                    Ok(Value::Option(Rc::new(match &*result {
                        StdResult::Err(error) => Some(error.clone()),
                        StdResult::Ok(_) => None,
                    })))
                }
                _ => Err(no_method(method, "result", line)),
            },
            Value::Option(option) => match method {
                "is_some" => {
                    check_arity(method, &args, 0, 0, line)?;
                    Ok(Value::Bool(option.is_some()))
                }
                "is_none" => {
                    check_arity(method, &args, 0, 0, line)?;
                    Ok(Value::Bool(option.is_none()))
                }
                "unwrap" => {
                    check_arity(method, &args, 0, 0, line)?;
                    option
                        .as_ref()
                        .clone()
                        .ok_or_else(|| RuntimeError::new(line, "unwrap on None"))
                }
                "unwrap_or" => {
                    check_arity(method, &args, 1, 1, line)?;
                    Ok(option.as_ref().clone().unwrap_or_else(|| args[0].clone()))
                }
                _ => Err(no_method(method, "option", line)),
            },
            Value::File(handle) => match method {
                "write" => {
                    check_arity(method, &args, 1, 2, line)?;
                    let Value::Str(text) = &args[0] else {
                        return Err(RuntimeError::new(
                            line,
                            format!("write expects a string, got {}", args[0].type_name()),
                        ));
                    };
                    if let Some(encoding) = args.get(1) {
                        let Value::Str(encoding) = encoding else {
                            return Err(RuntimeError::new(line, "encoding must be a string"));
                        };
                        if !is_utf8_name(encoding) {
                            return Err(RuntimeError::new(
                                line,
                                format!("unsupported encoding `{encoding}` (only UTF-8)"),
                            ));
                        }
                    }
                    let mut handle = handle.borrow_mut();
                    if handle.closed {
                        return Err(RuntimeError::new(line, "file is closed"));
                    }
                    if handle.mode == FileMode::Read {
                        return Err(RuntimeError::new(
                            line,
                            format!("file `{}` is opened read-only", handle.path.display()),
                        ));
                    }
                    let append = handle.mode == FileMode::Append || handle.started;
                    let mut options = OpenOptions::new();
                    options.write(true).create(true);
                    if append {
                        options.append(true);
                    } else {
                        options.truncate(true);
                    }
                    let mut file = options.open(&handle.path).map_err(|e| {
                        RuntimeError::new(
                            line,
                            format!("cannot open `{}`: {e}", handle.path.display()),
                        )
                    })?;
                    file.write_all(text.as_bytes()).map_err(|e| {
                        RuntimeError::new(
                            line,
                            format!("cannot write `{}`: {e}", handle.path.display()),
                        )
                    })?;
                    handle.started = true;
                    Ok(Value::Null)
                }
                "read" => {
                    check_arity(method, &args, 0, 0, line)?;
                    let handle = handle.borrow();
                    if handle.closed {
                        return Err(RuntimeError::new(line, "file is closed"));
                    }
                    let text = fs::read_to_string(&handle.path).map_err(|e| {
                        RuntimeError::new(
                            line,
                            format!("cannot read `{}`: {e}", handle.path.display()),
                        )
                    })?;
                    Ok(Value::Str(text.into()))
                }
                "close" => {
                    check_arity(method, &args, 0, 0, line)?;
                    handle.borrow_mut().closed = true;
                    Ok(Value::Null)
                }
                _ => Err(no_method(method, "file", line)),
            },
            Value::Listener(listener) => match method {
                "accept" => {
                    check_arity(method, &args, 0, 0, line)?;
                    let connection = listener
                        .borrow()
                        .accept()
                        .map_err(|message| RuntimeError::new(line, message))?;
                    Ok(Value::Connection(Rc::new(RefCell::new(connection))))
                }
                "accept_timeout" => {
                    check_arity(method, &args, 1, 1, line)?;
                    let Value::Int(timeout_ms) = args[0] else {
                        return Err(RuntimeError::new(
                            line,
                            format!(
                                "accept_timeout expects a timeout in milliseconds, got {}",
                                args[0].type_name()
                            ),
                        ));
                    };
                    if timeout_ms < 0 {
                        return Err(RuntimeError::new(
                            line,
                            format!("accept_timeout must not be negative: {timeout_ms}"),
                        ));
                    }
                    let connection = listener
                        .borrow()
                        .accept_timeout(timeout_ms as u64)
                        .map_err(|message| RuntimeError::new(line, message))?;
                    Ok(Value::Option(Rc::new(connection.map(|connection| {
                        Value::Connection(Rc::new(RefCell::new(connection)))
                    }))))
                }
                "local_addr" => {
                    check_arity(method, &args, 0, 0, line)?;
                    Ok(Value::Str(listener.borrow().local_addr.clone().into()))
                }
                "close" => {
                    check_arity(method, &args, 0, 0, line)?;
                    listener.borrow_mut().close();
                    Ok(Value::Null)
                }
                "serve" => {
                    check_arity(method, &args, 1, 2, line)?;
                    let handler_name = args[0].to_text();
                    let Some(handler_symbol) = self.interner.lookup(&handler_name) else {
                        return Err(RuntimeError::new(
                            line,
                            format!("unknown handler function `{handler_name}`"),
                        ));
                    };
                    let handler_name = handler_name.clone();
                    let limit = match args.get(1) {
                        None => 0u64,
                        Some(Value::Int(limit)) if *limit >= 0 => *limit as u64,
                        Some(Value::Int(limit)) => {
                            return Err(RuntimeError::new(
                                line,
                                format!("serve limit must not be negative: {limit}"),
                            ));
                        }
                        Some(other) => {
                            return Err(RuntimeError::new(
                                line,
                                format!("serve limit must be an int, got {}", other.type_name()),
                            ));
                        }
                    };
                    let mut served = 0u64;
                    loop {
                        if limit > 0 && served >= limit {
                            break;
                        }
                        let connection = {
                            let listener = listener.borrow();
                            listener
                                .accept()
                                .map_err(|message| RuntimeError::new(line, message))?
                        };
                        let value = Value::Connection(Rc::new(RefCell::new(connection)));
                        if let Err(error) =
                            self.call_function(line, handler_symbol, vec![value.clone()])
                        {
                            CONSOLE.print(&format!(
                                "[red]\\[SERVE][/] handler `{handler_name}` failed: {}",
                                escape(&error.to_string())
                            ));
                            if let Value::Connection(connection) = &value {
                                connection.borrow_mut().close();
                            }
                        }
                        served += 1;
                    }
                    Ok(Value::Null)
                }
                _ => Err(no_method(method, "listener", line)),
            },
            Value::Connection(connection) => match method {
                "read" => {
                    check_arity(method, &args, 0, 0, line)?;
                    let text = connection
                        .borrow_mut()
                        .read()
                        .map_err(|message| RuntimeError::new(line, message))?;
                    Ok(Value::Str(text.into()))
                }
                "read_until" => {
                    check_arity(method, &args, 1, 1, line)?;
                    let Value::Str(marker) = &args[0] else {
                        return Err(RuntimeError::new(
                            line,
                            format!(
                                "read_until expects a string marker, got {}",
                                args[0].type_name()
                            ),
                        ));
                    };
                    let text = connection
                        .borrow_mut()
                        .read_until(marker)
                        .map_err(|message| RuntimeError::new(line, message))?;
                    Ok(Value::Option(Rc::new(text.map(|value| Value::Str(value.into())))))
                }
                "read_line" => {
                    check_arity(method, &args, 0, 0, line)?;
                    let text = connection
                        .borrow_mut()
                        .read_line()
                        .map_err(|message| RuntimeError::new(line, message))?;
                    Ok(Value::Option(Rc::new(text.map(|value| Value::Str(value.into())))))
                }
                "read_to_end" => {
                    check_arity(method, &args, 0, 0, line)?;
                    let text = connection
                        .borrow_mut()
                        .read_to_end()
                        .map_err(|message| RuntimeError::new(line, message))?;
                    Ok(Value::Str(text.into()))
                }
                "read_exact" => {
                    check_arity(method, &args, 1, 1, line)?;
                    let Value::Int(len) = args[0] else {
                        return Err(RuntimeError::new(
                            line,
                            format!(
                                "read_exact expects a byte count, got {}",
                                args[0].type_name()
                            ),
                        ));
                    };
                    if len < 0 {
                        return Err(RuntimeError::new(
                            line,
                            format!("read_exact length must not be negative: {len}"),
                        ));
                    }
                    let text = connection
                        .borrow_mut()
                        .read_exact(len as usize)
                        .map_err(|message| RuntimeError::new(line, message))?;
                    Ok(Value::Str(text.into()))
                }
                "try_read" => {
                    check_arity(method, &args, 0, 0, line)?;
                    let text = connection
                        .borrow_mut()
                        .try_read()
                        .map_err(|message| RuntimeError::new(line, message))?;
                    Ok(Value::Option(Rc::new(text.map(|value| Value::Str(value.into())))))
                }
                "write" => {
                    check_arity(method, &args, 1, 1, line)?;
                    let Value::Str(text) = &args[0] else {
                        return Err(RuntimeError::new(
                            line,
                            format!("write expects a string, got {}", args[0].type_name()),
                        ));
                    };
                    connection
                        .borrow_mut()
                        .write(text)
                        .map_err(|message| RuntimeError::new(line, message))?;
                    Ok(Value::Null)
                }
                "set_timeout" => {
                    check_arity(method, &args, 1, 1, line)?;
                    let Value::Int(timeout_ms) = args[0] else {
                        return Err(RuntimeError::new(
                            line,
                            format!(
                                "set_timeout expects milliseconds as int, got {}",
                                args[0].type_name()
                            ),
                        ));
                    };
                    if timeout_ms < 0 {
                        return Err(RuntimeError::new(
                            line,
                            format!("set_timeout must not be negative: {timeout_ms}"),
                        ));
                    }
                    connection.borrow_mut().set_timeout(timeout_ms as u64);
                    Ok(Value::Null)
                }
                "peer_addr" => {
                    check_arity(method, &args, 0, 0, line)?;
                    Ok(Value::Str(connection.borrow().peer_addr.clone().into()))
                }
                "local_addr" => {
                    check_arity(method, &args, 0, 0, line)?;
                    Ok(Value::Str(connection.borrow().local_addr.clone().into()))
                }
                "close" => {
                    check_arity(method, &args, 0, 0, line)?;
                    connection.borrow_mut().close();
                    Ok(Value::Null)
                }
                _ => Err(no_method(method, "connection", line)),
            },
            Value::Library(library) => match method {
                "has" => {
                    check_arity(method, &args, 1, 1, line)?;
                    let Value::Str(name) = &args[0] else {
                        return Err(RuntimeError::new(
                            line,
                            format!(
                                "has expects a symbol name string, got {}",
                                args[0].type_name()
                            ),
                        ));
                    };
                    Ok(Value::Bool(library.borrow().has(name)))
                }
                "call" => {
                    check_arity(method, &args, 1, 7, line)?;
                    let name = ffi_symbol_name(method, &args, line)?;
                    let int_args = ffi_int_args(method, &args, line)?;
                    let result = library
                        .borrow()
                        .call_int(name, &int_args)
                        .map_err(|message| RuntimeError::new(line, message))?;
                    Ok(Value::Int(result))
                }
                "call_i8" | "call_i16" | "call_i32" | "call_i64" | "call_u8" | "call_u16"
                | "call_u32" | "call_u64" => {
                    check_arity(method, &args, 1, 7, line)?;
                    let name = ffi_symbol_name(method, &args, line)?;
                    let kind = match method {
                        "call_i8" => IntKind::I8,
                        "call_i16" => IntKind::I16,
                        "call_i32" => IntKind::I32,
                        "call_i64" => IntKind::I64,
                        "call_u8" => IntKind::U8,
                        "call_u16" => IntKind::U16,
                        "call_u32" => IntKind::U32,
                        _ => IntKind::U64,
                    };
                    let int_args = ffi_int_args(method, &args, line)?;
                    let result = library
                        .borrow()
                        .call_kind(name, &int_args, kind)
                        .map_err(|message| RuntimeError::new(line, message))?;
                    Ok(Value::TypedInt(result, kind))
                }
                "call_f32" => {
                    check_arity(method, &args, 1, 7, line)?;
                    let name = ffi_symbol_name(method, &args, line)?;
                    let mut float_args = Vec::with_capacity(args.len() - 1);
                    for arg in &args[1..] {
                        match arg {
                            Value::Float32(value) => float_args.push(*value),
                            Value::Float(value) => float_args.push(*value as f32),
                            Value::Int(value) => float_args.push(*value as f32),
                            Value::TypedInt(value, _) => float_args.push(*value as f32),
                            other => {
                                return Err(RuntimeError::new(
                                    line,
                                    format!(
                                        "call_f32 accepts float arguments, got {}",
                                        other.type_name()
                                    ),
                                ));
                            }
                        }
                    }
                    let result = library
                        .borrow()
                        .call_f32(name, &float_args)
                        .map_err(|message| RuntimeError::new(line, message))?;
                    Ok(Value::Float32(result))
                }
                "call_bool" => {
                    check_arity(method, &args, 1, 7, line)?;
                    let name = ffi_symbol_name(method, &args, line)?;
                    let int_args = ffi_int_args(method, &args, line)?;
                    let result = library
                        .borrow()
                        .call_bool(name, &int_args)
                        .map_err(|message| RuntimeError::new(line, message))?;
                    Ok(Value::Bool(result))
                }
                "call_void" => {
                    check_arity(method, &args, 1, 7, line)?;
                    let name = ffi_symbol_name(method, &args, line)?;
                    let int_args = ffi_int_args(method, &args, line)?;
                    library
                        .borrow()
                        .call_void(name, &int_args)
                        .map_err(|message| RuntimeError::new(line, message))?;
                    Ok(Value::Null)
                }
                "call_float" => {
                    check_arity(method, &args, 1, 7, line)?;
                    let Value::Str(name) = &args[0] else {
                        return Err(RuntimeError::new(
                            line,
                            format!(
                                "call_float expects a symbol name string, got {}",
                                args[0].type_name()
                            ),
                        ));
                    };
                    let mut float_args = Vec::with_capacity(args.len() - 1);
                    for arg in &args[1..] {
                        match arg {
                            Value::Float(value) => float_args.push(*value),
                            Value::Int(value) => float_args.push(*value as f64),
                            other => {
                                return Err(RuntimeError::new(
                                    line,
                                    format!(
                                        "call_float accepts float arguments, got {}",
                                        other.type_name()
                                    ),
                                ));
                            }
                        }
                    }
                    let result = library
                        .borrow()
                        .call_float(name, &float_args)
                        .map_err(|message| RuntimeError::new(line, message))?;
                    Ok(Value::Float(result))
                }
                "call_text" => {
                    check_arity(method, &args, 1, 7, line)?;
                    let name = ffi_symbol_name(method, &args, line)?;
                    let mut text_args = Vec::with_capacity(args.len() - 1);
                    for arg in &args[1..] {
                        let Value::Str(text) = arg else {
                            return Err(RuntimeError::new(
                                line,
                                format!(
                                    "call_text accepts string arguments, got {}",
                                    arg.type_name()
                                ),
                            ));
                        };
                        text_args.push(&**text);
                    }
                    let result = library
                        .borrow()
                        .call_text(name, &text_args)
                        .map_err(|message| RuntimeError::new(line, message))?;
                    Ok(Value::Str(result.into()))
                }
                "close" => {
                    check_arity(method, &args, 0, 0, line)?;
                    library.borrow_mut().close();
                    Ok(Value::Null)
                }
                _ => Err(no_method(method, "library", line)),
            },
            Value::Process(child) => match method {
                "wait" => {
                    check_arity(method, &args, 0, 0, line)?;
                    let status = child
                        .borrow_mut()
                        .wait()
                        .map_err(|e| RuntimeError::new(line, format!("wait failed: {e}")))?;
                    Ok(Value::Int(status.code().unwrap_or(-1) as i64))
                }
                "try_wait" => {
                    check_arity(method, &args, 0, 0, line)?;
                    let status = child
                        .borrow_mut()
                        .try_wait()
                        .map_err(|e| RuntimeError::new(line, format!("try_wait failed: {e}")))?;
                    Ok(Value::Option(Rc::new(status.map(|status| {
                        Value::Int(status.code().unwrap_or(-1) as i64)
                    }))))
                }
                "kill" => {
                    check_arity(method, &args, 0, 0, line)?;
                    child
                        .borrow_mut()
                        .kill()
                        .map_err(|e| RuntimeError::new(line, format!("kill failed: {e}")))?;
                    Ok(Value::Null)
                }
                "pid" | "id" => {
                    check_arity(method, &args, 0, 0, line)?;
                    Ok(Value::Int(child.borrow().id() as i64))
                }
                _ => Err(no_method(method, "process", line)),
            },
            other => Err(no_method(method, other.type_name(), line)),
        }
    }
}

fn ffi_symbol_name<'a>(
    method: &str,
    args: &'a [Value],
    line: usize,
) -> Result<&'a str, RuntimeError> {
    match &args[0] {
        Value::Str(name) => Ok(&**name),
        other => Err(RuntimeError::new(
            line,
            format!(
                "{method} expects a symbol name string, got {}",
                other.type_name()
            ),
        )),
    }
}

fn ffi_int_args(method: &str, args: &[Value], line: usize) -> Result<Vec<i64>, RuntimeError> {
    let mut out = Vec::with_capacity(args.len().saturating_sub(1));
    for arg in &args[1..] {
        match arg {
            Value::Int(value) => out.push(*value),
            Value::TypedInt(value, _) => out.push(*value as i64),
            other => {
                return Err(RuntimeError::new(
                    line,
                    format!(
                        "{method} accepts int arguments, got {} (use call_float, call_f32 or call_text)",
                        other.type_name()
                    ),
                ));
            }
        }
    }
    Ok(out)
}
