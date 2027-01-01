use super::super::stdlib::{http, native, net};
use super::super::value::{ChannelHandle, IntKind, LockShared};
use super::*;
use crate::config::{AppConfig, ScriptEntry};
use crate::dispatcher::siderunner::etc;

impl Interpreter<'_> {
    pub(super) fn call_builtin(
        &mut self,
        line: usize,
        name: &str,
        args: Vec<Value>,
    ) -> Result<Value, RuntimeError> {
        match name {
            "print" => {
                let parts: Vec<String> = args.iter().map(Value::to_text).collect();
                println!("{}", parts.join(" "));
                Ok(Value::Null)
            }
            "input" => {
                check_arity(name, &args, 0, 1, line)?;
                if let Some(prompt) = args.first() {
                    print!("{}", prompt.to_text());
                    let _ = std::io::Write::flush(&mut std::io::stdout());
                }
                let mut buffer = String::new();
                std::io::stdin()
                    .read_line(&mut buffer)
                    .map_err(|e| RuntimeError::new(line, format!("input failed: {e}")))?;
                while buffer.ends_with('\n') || buffer.ends_with('\r') {
                    buffer.pop();
                }
                Ok(Value::Str(buffer.into()))
            }
            "len" => {
                check_arity(name, &args, 1, 1, line)?;
                match &args[0] {
                    Value::Str(text) | Value::FString(text) => {
                        Ok(Value::Int(text.chars().count() as i64))
                    }
                    Value::Array(items) | Value::List(items) => {
                        Ok(Value::Int(items.borrow().len() as i64))
                    }
                    Value::Dict(map) => Ok(Value::Int(map.borrow().len() as i64)),
                    other => Err(RuntimeError::new(
                        line,
                        format!(
                            "`len` expects string, array, vec or dict, got {}",
                            other.type_name()
                        ),
                    )),
                }
            }
            "str" => {
                check_arity(name, &args, 1, 1, line)?;
                Ok(Value::Str(args[0].to_text().into()))
            }
            "chr" => {
                check_arity(name, &args, 1, 1, line)?;
                let code = match &args[0] {
                    Value::Int(n) => *n,
                    Value::TypedInt(n, _) => *n as i64,
                    other => {
                        return Err(RuntimeError::new(
                            line,
                            format!("chr expects an int code point, got {}", other.type_name()),
                        ));
                    }
                };
                let Some(ch) = u32::try_from(code).ok().and_then(char::from_u32) else {
                    return Err(RuntimeError::new(
                        line,
                        format!("chr: invalid Unicode code point {code}"),
                    ));
                };
                Ok(Value::Str(ch.to_string().into()))
            }
            "ord" => {
                check_arity(name, &args, 1, 1, line)?;
                let (Value::Str(text) | Value::FString(text)) = &args[0] else {
                    return Err(RuntimeError::new(
                        line,
                        format!("ord expects a string, got {}", args[0].type_name()),
                    ));
                };
                let Some(ch) = text.chars().next() else {
                    return Err(RuntimeError::new(line, "ord expects a non-empty string"));
                };
                Ok(Value::Int(ch as i64))
            }
            "int" => {
                check_arity(name, &args, 1, 1, line)?;
                match &args[0] {
                    Value::Int(n) => Ok(Value::Int(*n)),
                    Value::TypedInt(n, _) => Ok(Value::Int(*n as i64)),
                    Value::Float(f) => Ok(Value::Int(*f as i64)),
                    Value::Float32(f) => Ok(Value::Int(*f as i64)),
                    Value::Bool(b) => Ok(Value::Int(*b as i64)),
                    Value::Str(text) | Value::FString(text) => {
                        text.trim().parse::<i64>().map(Value::Int).map_err(|_| {
                            RuntimeError::new(line, format!("cannot convert `{text}` to int"))
                        })
                    }
                    other => Err(RuntimeError::new(
                        line,
                        format!("cannot convert {} to int", other.type_name()),
                    )),
                }
            }
            "try_int" => {
                check_arity(name, &args, 1, 1, line)?;
                let value = match &args[0] {
                    Value::Int(n) => Some(*n),
                    Value::TypedInt(n, _) => Some(*n as i64),
                    Value::Float(f) => Some(*f as i64),
                    Value::Float32(f) => Some(*f as i64),
                    Value::Bool(b) => Some(*b as i64),
                    Value::Str(text) | Value::FString(text) => text.trim().parse::<i64>().ok(),
                    _ => None,
                };
                Ok(Value::Option(Arc::new(value.map(Value::Int))))
            }
            "try_float" => {
                check_arity(name, &args, 1, 1, line)?;
                let value = match &args[0] {
                    Value::Int(n) => Some(*n as f64),
                    Value::TypedInt(n, _) => Some(*n as f64),
                    Value::Float(f) => Some(*f),
                    Value::Float32(f) => Some(f64::from(*f)),
                    Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
                    Value::Str(text) | Value::FString(text) => text.trim().parse::<f64>().ok(),
                    _ => None,
                };
                Ok(Value::Option(Arc::new(value.map(Value::Float))))
            }
            "int8" | "int16" | "int32" | "int64" | "uint8" | "uint16" | "uint32" | "uint64" => {
                check_arity(name, &args, 1, 1, line)?;
                let kind = int_kind_by_name(name).expect("typed integer name is matched above");
                let raw =
                    value_to_i128(&args[0]).map_err(|message| RuntimeError::new(line, message))?;
                Ok(Value::TypedInt(kind.wrap(raw), kind))
            }
            "float" => {
                check_arity(name, &args, 1, 1, line)?;
                let value =
                    value_to_f64(&args[0]).map_err(|message| RuntimeError::new(line, message))?;
                Ok(Value::Float(value))
            }
            "float32" => {
                check_arity(name, &args, 1, 1, line)?;
                let value =
                    value_to_f64(&args[0]).map_err(|message| RuntimeError::new(line, message))?;
                Ok(Value::Float32(value as f32))
            }
            "bool" => {
                check_arity(name, &args, 1, 1, line)?;
                Ok(Value::Bool(args[0].truthy()))
            }
            "typeof" => {
                check_arity(name, &args, 1, 1, line)?;
                Ok(Value::Str(args[0].type_name().into()))
            }
            "Ok" => {
                check_arity(name, &args, 1, 1, line)?;
                Ok(Value::Result(Arc::new(StdResult::Ok(args[0].clone()))))
            }
            "Err" => {
                check_arity(name, &args, 1, 1, line)?;
                Ok(Value::Result(Arc::new(StdResult::Err(args[0].clone()))))
            }
            "Some" => {
                check_arity(name, &args, 1, 1, line)?;
                Ok(Value::Option(Arc::new(Some(args[0].clone()))))
            }
            "exists" => {
                check_arity(name, &args, 1, 1, line)?;
                let (Value::Str(path) | Value::FString(path)) = &args[0] else {
                    return Err(RuntimeError::new(
                        line,
                        format!("exists expects a path string, got {}", args[0].type_name()),
                    ));
                };
                Ok(Value::Bool(std::path::Path::new(&**path).exists()))
            }
            "File" => {
                check_arity(name, &args, 1, 2, line)?;
                let (Value::Str(path) | Value::FString(path)) = &args[0] else {
                    return Err(RuntimeError::new(
                        line,
                        format!("`File` expects a path string, got {}", args[0].type_name()),
                    ));
                };
                let mode = match args.get(1) {
                    None => FileMode::ReadWrite,
                    Some(Value::Str(mode) | Value::FString(mode)) => match &**mode {
                        "r" => FileMode::Read,
                        "w" => FileMode::Write,
                        "a" => FileMode::Append,
                        "rw" | "r+" | "w+" => FileMode::ReadWrite,
                        other => {
                            return Err(RuntimeError::new(
                                line,
                                format!("unknown file mode `{other}` (expected r, w, a or rw)"),
                            ));
                        }
                    },
                    Some(other) => {
                        return Err(RuntimeError::new(
                            line,
                            format!("file mode must be a string, got {}", other.type_name()),
                        ));
                    }
                };
                Ok(Value::File(Shared::new(FileHandle {
                    path: PathBuf::from(&**path),
                    mode,
                    closed: false,
                    started: false,
                })))
            }
            "env" => {
                check_arity(name, &args, 1, 1, line)?;
                let (Value::Str(key) | Value::FString(key)) = &args[0] else {
                    return Err(RuntimeError::new(
                        line,
                        format!("env expects a variable name, got {}", args[0].type_name()),
                    ));
                };
                Ok(Value::Option(Arc::new(
                    std::env::var(&**key).ok().map(|value| Value::Str(value.into())),
                )))
            }
            "env_or" => {
                check_arity(name, &args, 2, 2, line)?;
                let (Value::Str(key) | Value::FString(key), Value::Str(default) | Value::FString(default)) =
                    (&args[0], &args[1])
                else {
                    return Err(RuntimeError::new(line, "env_or expects two strings"));
                };
                Ok(Value::Str(
                    std::env::var(&**key)
                        .unwrap_or_else(|_| default.to_string())
                        .into(),
                ))
            }
            "channel" => {
                check_arity(name, &args, 0, 1, line)?;
                let capacity = match args.first() {
                    None => 0usize,
                    Some(Value::Int(value)) => {
                        if *value < 0 {
                            return Err(RuntimeError::new(
                                line,
                                "channel capacity must not be negative",
                            ));
                        }
                        *value as usize
                    }
                    Some(other) => {
                        return Err(RuntimeError::new(
                            line,
                            format!(
                                "channel capacity must be int, got {}",
                                other.type_name()
                            ),
                        ));
                    }
                };
                Ok(Value::Channel(Arc::new(ChannelHandle::new(capacity))))
            }
            "mutex" => {
                check_arity(name, &args, 0, 0, line)?;
                Ok(Value::Mutex(Arc::new(LockShared::new())))
            }
            "call" => {
                if args.is_empty() {
                    return Err(RuntimeError::new(
                        line,
                        "call expects a function name followed by arguments",
                    ));
                }
                let function_name = match &args[0] {
                    Value::Str(text) | Value::FString(text) => text.to_string(),
                    other => {
                        return Err(RuntimeError::new(
                            line,
                            format!(
                                "call expects a function name string, got {}",
                                other.type_name()
                            ),
                        ));
                    }
                };
                let Some(symbol) = self.interner.lookup(&function_name) else {
                    return Err(RuntimeError::new(
                        line,
                        format!("unknown function `{function_name}`"),
                    ));
                };
                if !self.functions.contains_key(&symbol) {
                    return Err(RuntimeError::new(
                        line,
                        format!("unknown function `{function_name}`"),
                    ));
                }
                self.call_function(line, symbol, args[1..].to_vec())
            }
            "spawn" => {
                check_arity(name, &args, 1, 2, line)?;
                let (Value::Str(program) | Value::FString(program)) = &args[0] else {
                    return Err(RuntimeError::new(
                        line,
                        format!("spawn expects a command name, got {}", args[0].type_name()),
                    ));
                };
                let mut command = Command::new(super::super::stdlib::resolve_program(program));
                match args.get(1) {
                    None => {}
                    Some(Value::List(items)) | Some(Value::Array(items)) => {
                        for item in items.borrow().iter() {
                            let (Value::Str(arg) | Value::FString(arg)) = item else {
                                return Err(RuntimeError::new(
                                    line,
                                    format!(
                                        "spawn arguments must be strings, got {}",
                                        item.type_name()
                                    ),
                                ));
                            };
                            command.arg(&**arg);
                        }
                    }
                    Some(other) => {
                        return Err(RuntimeError::new(
                            line,
                            format!(
                                "spawn expects a vec of argument strings, got {}",
                                other.type_name()
                            ),
                        ));
                    }
                }
                let child = command.spawn().map_err(|e| {
                    RuntimeError::new(line, format!("failed to spawn `{program}`: {e}"))
                })?;
                Ok(Value::Process(Shared::new(child)))
            }
            "regex_match" | "regex_find" | "regex_find_all" | "regex_replace" => {
                let expected = if name == "regex_replace" { 3 } else { 2 };
                check_arity(name, &args, expected, expected, line)?;
                let (
                    Some(Value::Str(pattern) | Value::FString(pattern)),
                    Some(Value::Str(text) | Value::FString(text)),
                ) = (args.first(), args.get(1))
                else {
                    return Err(RuntimeError::new(
                        line,
                        format!("{name} expects string arguments"),
                    ));
                };
                let regex = Regex::new(pattern).map_err(|e| {
                    RuntimeError::new(line, format!("invalid regex `{pattern}`: {e}"))
                })?;
                match name {
                    "regex_match" => Ok(Value::Bool(regex.is_match(text))),
                    "regex_find" => Ok(Value::Option(Arc::new(
                        regex
                            .find(text)
                            .map(|matched| Value::Str(matched.as_str().into())),
                    ))),
                    "regex_find_all" => {
                        let found: Vec<Value> = regex
                            .find_iter(text)
                            .map(|matched| Value::Str(matched.as_str().into()))
                            .collect();
                        Ok(Value::List(Shared::new(found)))
                    }
                    _ => {
                        let Some(Value::Str(replacement) | Value::FString(replacement)) =
                            args.get(2)
                        else {
                            return Err(RuntimeError::new(
                                line,
                                "regex_replace expects a replacement string",
                            ));
                        };
                        Ok(Value::Str(
                            regex
                                .replace_all(&**text, &**replacement)
                                .into_owned()
                                .into(),
                        ))
                    }
                }
            }
            "net::listen" => {
                check_arity(name, &args, 1, 1, line)?;
                let (Value::Str(addr) | Value::FString(addr)) = &args[0] else {
                    return Err(RuntimeError::new(
                        line,
                        format!(
                            "net::listen expects an address string, got {}",
                            args[0].type_name()
                        ),
                    ));
                };
                let handle =
                    net::listen(addr).map_err(|message| RuntimeError::new(line, message))?;
                Ok(Value::Listener(Shared::new(handle)))
            }
            "net::connect" => {
                check_arity(name, &args, 1, 1, line)?;
                let (Value::Str(addr) | Value::FString(addr)) = &args[0] else {
                    return Err(RuntimeError::new(
                        line,
                        format!(
                            "net::connect expects an address string, got {}",
                            args[0].type_name()
                        ),
                    ));
                };
                let handle =
                    net::connect(addr).map_err(|message| RuntimeError::new(line, message))?;
                Ok(Value::Connection(Shared::new(handle)))
            }
            "native::load" => {
                check_arity(name, &args, 1, 1, line)?;
                let (Value::Str(path) | Value::FString(path)) = &args[0] else {
                    return Err(RuntimeError::new(
                        line,
                        format!(
                            "native::load expects a library path string, got {}",
                            args[0].type_name()
                        ),
                    ));
                };
                let handle =
                    native::load(path).map_err(|message| RuntimeError::new(line, message))?;
                Ok(Value::Library(Shared::new(handle)))
            }
            "http::parse_request" => {
                check_arity(name, &args, 1, 1, line)?;
                let (Value::Str(text) | Value::FString(text)) = &args[0] else {
                    return Err(RuntimeError::new(
                        line,
                        format!(
                            "http::parse_request expects raw request text, got {}",
                            args[0].type_name()
                        ),
                    ));
                };
                let parsed = http::parse_request(text)
                    .map_err(|message| RuntimeError::new(line, message))?;
                let mut map = BTreeMap::new();
                map.insert("method".to_string(), Value::Str(parsed.method.into()));
                map.insert("path".to_string(), Value::Str(parsed.path.into()));
                map.insert("version".to_string(), Value::Str(parsed.version.into()));
                map.insert("headers".to_string(), headers_dict(parsed.headers));
                map.insert("body".to_string(), Value::Str(parsed.body.into()));
                Ok(Value::Dict(Shared::new(map)))
            }
            "http::response" => {
                check_arity(name, &args, 2, 3, line)?;
                let Value::Int(status) = args[0] else {
                    return Err(RuntimeError::new(
                        line,
                        format!(
                            "http::response expects an int status, got {}",
                            args[0].type_name()
                        ),
                    ));
                };
                if !(100..=599).contains(&status) {
                    return Err(RuntimeError::new(
                        line,
                        format!("invalid HTTP status code {status}"),
                    ));
                }
                let (Value::Str(body) | Value::FString(body)) = &args[1] else {
                    return Err(RuntimeError::new(
                        line,
                        format!(
                            "http::response expects a string body, got {}",
                            args[1].type_name()
                        ),
                    ));
                };
                let content_type = match args.get(2) {
                    None | Some(Value::Null) => String::new(),
                    Some(Value::Str(text) | Value::FString(text)) => text.to_string(),
                    Some(other) => {
                        return Err(RuntimeError::new(
                            line,
                            format!(
                                "http::response content type must be a string, got {}",
                                other.type_name()
                            ),
                        ));
                    }
                };
                Ok(Value::Str(
                    http::build_response(status as u16, body, &content_type).into(),
                ))
            }
            "http::read_request" => {
                check_arity(name, &args, 1, 1, line)?;
                let Value::Connection(connection) = &args[0] else {
                    return Err(RuntimeError::new(
                        line,
                        format!(
                            "http::read_request expects a connection, got {}",
                            args[0].type_name()
                        ),
                    ));
                };
                let request = http::read_request(&mut connection.borrow_mut())
                    .map_err(|message| RuntimeError::new(line, message))?;
                let value = request.map(|parsed| {
                    let mut map = BTreeMap::new();
                    map.insert("method".to_string(), Value::Str(parsed.method.into()));
                    map.insert("path".to_string(), Value::Str(parsed.path.into()));
                    map.insert("version".to_string(), Value::Str(parsed.version.into()));
                    map.insert("headers".to_string(), headers_dict(parsed.headers));
                    map.insert("body".to_string(), Value::Str(parsed.body.into()));
                    Value::Dict(Shared::new(map))
                });
                Ok(Value::Option(Arc::new(value)))
            }
            "http::request" => {
                check_arity(name, &args, 2, 5, line)?;
                let (Value::Str(method) | Value::FString(method)) = &args[0] else {
                    return Err(RuntimeError::new(
                        line,
                        format!(
                            "http::request expects a method string, got {}",
                            args[0].type_name()
                        ),
                    ));
                };
                let (Value::Str(url) | Value::FString(url)) = &args[1] else {
                    return Err(RuntimeError::new(
                        line,
                        format!(
                            "http::request expects a URL string, got {}",
                            args[1].type_name()
                        ),
                    ));
                };
                let headers = match args.get(2) {
                    None => Vec::new(),
                    Some(value) if is_absent(value) => Vec::new(),
                    Some(Value::Dict(map)) => map
                        .borrow()
                        .iter()
                        .map(|(key, value)| (key.clone(), value.to_text()))
                        .collect(),
                    Some(other) => {
                        return Err(RuntimeError::new(
                            line,
                            format!(
                                "http::request headers must be a dict, got {}",
                                other.type_name()
                            ),
                        ));
                    }
                };
                let body = match args.get(3) {
                    None => None,
                    Some(value) if is_absent(value) => None,
                    Some(Value::Str(text) | Value::FString(text)) => Some(text.to_string()),
                    Some(other) => {
                        return Err(RuntimeError::new(
                            line,
                            format!(
                                "http::request body must be a string, got {}",
                                other.type_name()
                            ),
                        ));
                    }
                };
                let timeout_ms = match args.get(4) {
                    None => None,
                    Some(value) if is_absent(value) => None,
                    Some(Value::Int(ms)) if *ms >= 0 => Some(*ms as u64),
                    Some(other) => {
                        return Err(RuntimeError::new(
                            line,
                            format!(
                                "http::request timeout must be a non-negative int, got {}",
                                other.type_name()
                            ),
                        ));
                    }
                };
                let result = match http::request(method, url, headers, body, timeout_ms) {
                    Ok(response) => {
                        let mut map = BTreeMap::new();
                        map.insert("status".to_string(), Value::Int(response.status as i64));
                        map.insert("headers".to_string(), headers_dict(response.headers));
                        map.insert("body".to_string(), Value::Str(response.body.into()));
                        StdResult::Ok(Value::Dict(Shared::new(map)))
                    }
                    Err(message) => StdResult::Err(Value::Str(message.into())),
                };
                Ok(Value::Result(Arc::new(result)))
            }
            "async::fetch" => {
                check_arity(name, &args, 1, 1, line)?;
                let (Value::Str(url) | Value::FString(url)) = &args[0] else {
                    return Err(RuntimeError::new(
                        line,
                        format!(
                            "async::fetch expects a URL string, got {}",
                            args[0].type_name()
                        ),
                    ));
                };
                Ok(result_value(http::fetch(url)))
            }
            "async::fetch_all" => {
                check_arity(name, &args, 1, 1, line)?;
                let urls = match &args[0] {
                    Value::List(items) | Value::Array(items) => {
                        let mut urls = Vec::new();
                        for item in items.borrow().iter() {
                            let (Value::Str(url) | Value::FString(url)) = item else {
                                return Err(RuntimeError::new(
                                    line,
                                    format!(
                                        "async::fetch_all expects URL strings, got {}",
                                        item.type_name()
                                    ),
                                ));
                            };
                            urls.push(url.to_string());
                        }
                        urls
                    }
                    other => {
                        return Err(RuntimeError::new(
                            line,
                            format!(
                                "async::fetch_all expects a vec of URLs, got {}",
                                other.type_name()
                            ),
                        ));
                    }
                };
                let results: Vec<Value> = http::fetch_all(urls)
                    .into_iter()
                    .map(result_value)
                    .collect();
                Ok(Value::List(Shared::new(results)))
            }
            "side::tasks" => {
                check_arity(name, &args, 0, 0, line)?;
                Ok(tasks_dict(line)?)
            }
            "side::project" => {
                check_arity(name, &args, 0, 0, line)?;
                let dir = std::env::current_dir()
                    .map_err(|e| RuntimeError::new(line, format!("current_dir: {e}")))?;
                let mut map = BTreeMap::new();
                map.insert("dir".to_string(), Value::Str(dir.display().to_string().into()));
                map.insert(
                    "scripts".to_string(),
                    Value::Str(AppConfig::scripts_dir().display().to_string().into()),
                );
                map.insert("tasks".to_string(), tasks_dict(line)?);
                Ok(Value::Dict(Shared::new(map)))
            }
            "side::task" => {
                check_arity(name, &args, 1, 2, line)?;
                let (Value::Str(task) | Value::FString(task)) = &args[0] else {
                    return Err(RuntimeError::new(
                        line,
                        format!(
                            "side::task expects a task name string, got {}",
                            args[0].type_name()
                        ),
                    ));
                };
                let extra = match args.get(1) {
                    None | Some(Value::Null) => Vec::new(),
                    Some(Value::List(items)) | Some(Value::Array(items)) => {
                        let mut values = Vec::new();
                        for item in items.borrow().iter() {
                            let (Value::Str(text) | Value::FString(text)) = item else {
                                return Err(RuntimeError::new(
                                    line,
                                    format!(
                                        "side::task arguments must be strings, got {}",
                                        item.type_name()
                                    ),
                                ));
                            };
                            values.push(text.to_string());
                        }
                        values
                    }
                    Some(other) => {
                        return Err(RuntimeError::new(
                            line,
                            format!(
                                "side::task extra arguments must be a vec of strings, got {}",
                                other.type_name()
                            ),
                        ));
                    }
                };
                let code = etc::run_named_task(&**task, &extra)
                    .map_err(|message| RuntimeError::new(line, message))?;
                Ok(Value::Int(code as i64))
            }
            _ => Err(RuntimeError::new(
                line,
                format!("unknown function `{name}`"),
            )),
        }
    }
}

fn headers_dict(headers: Vec<(String, String)>) -> Value {
    let map: BTreeMap<String, Value> = headers
        .into_iter()
        .map(|(name, value)| (name, Value::Str(value.into())))
        .collect();
    Value::Dict(Shared::new(map))
}

pub(super) fn int_kind_by_name(name: &str) -> Option<IntKind> {
    match name {
        "int8" => Some(IntKind::I8),
        "int16" => Some(IntKind::I16),
        "int32" => Some(IntKind::I32),
        "int64" => Some(IntKind::I64),
        "uint8" => Some(IntKind::U8),
        "uint16" => Some(IntKind::U16),
        "uint32" => Some(IntKind::U32),
        "uint64" => Some(IntKind::U64),
        _ => None,
    }
}

pub(super) fn value_to_i128(value: &Value) -> Result<i128, String> {
    match value {
        Value::Int(n) => Ok(*n as i128),
        Value::TypedInt(n, _) => Ok(*n),
        Value::Float(f) => Ok(*f as i128),
        Value::Float32(f) => Ok(*f as i128),
        Value::Bool(b) => Ok(*b as i128),
        Value::Str(text) | Value::FString(text) => text
            .trim()
            .parse::<i128>()
            .map_err(|_| format!("cannot convert `{text}` to integer")),
        other => Err(format!("cannot convert {} to integer", other.type_name())),
    }
}

pub(super) fn value_to_f64(value: &Value) -> Result<f64, String> {
    match value {
        Value::Int(n) => Ok(*n as f64),
        Value::TypedInt(n, _) => Ok(*n as f64),
        Value::Float(f) => Ok(*f),
        Value::Float32(f) => Ok(*f as f64),
        Value::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
        Value::Str(text) | Value::FString(text) => text
            .trim()
            .parse::<f64>()
            .map_err(|_| format!("cannot convert `{text}` to float")),
        other => Err(format!("cannot convert {} to float", other.type_name())),
    }
}

fn tasks_dict(line: usize) -> Result<Value, RuntimeError> {
    let main_toml = AppConfig::scripts_dir().join("main.toml");
    let tasks = if main_toml.exists() {
        AppConfig::load_project()
            .map_err(|message| RuntimeError::new(line, message))?
            .scripts
    } else {
        Default::default()
    };
    let map: BTreeMap<String, Value> = tasks
        .iter()
        .map(|(name, entry)| (name.clone(), task_dict(entry)))
        .collect();
    Ok(Value::Dict(Shared::new(map)))
}

fn task_dict(entry: &ScriptEntry) -> Value {
    let mut map = BTreeMap::new();
    if let Some(bin) = &entry.bin {
        map.insert("bin".to_string(), Value::Str(bin.clone().into()));
    }
    if let Some(file) = &entry.file {
        map.insert(
            "file".to_string(),
            Value::Str(file.to_string_lossy().into_owned().into()),
        );
    }
    if let Some(args) = &entry.args {
        let items: Vec<Value> = args.iter().map(|arg| Value::Str(arg.clone().into())).collect();
        map.insert(
            "args".to_string(),
            Value::List(Shared::new(items)),
        );
    }
    Value::Dict(Shared::new(map))
}

/// `None` (an empty Option) and `null` both mean "argument omitted"
fn is_absent(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Option(option) => option.is_none(),
        _ => false,
    }
}
