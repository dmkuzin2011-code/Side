use super::super::stdlib::{http, native, net};
use super::*;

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
            "len" => {
                check_arity(name, &args, 1, 1, line)?;
                match &args[0] {
                    Value::Str(text) => Ok(Value::Int(text.chars().count() as i64)),
                    Value::Array(items) | Value::List(items) => {
                        Ok(Value::Int(items.borrow().len() as i64))
                    }
                    Value::Dict(map) => Ok(Value::Int(map.borrow().len() as i64)),
                    other => Err(RuntimeError {
                        line,
                        message: format!(
                            "`len` expects string, array, vec or dict, got {}",
                            other.type_name()
                        ),
                    }),
                }
            }
            "str" => {
                check_arity(name, &args, 1, 1, line)?;
                Ok(Value::Str(args[0].to_text()))
            }
            "int" => {
                check_arity(name, &args, 1, 1, line)?;
                match &args[0] {
                    Value::Int(n) => Ok(Value::Int(*n)),
                    Value::Float(f) => Ok(Value::Int(*f as i64)),
                    Value::Bool(b) => Ok(Value::Int(*b as i64)),
                    Value::Str(text) => {
                        text.trim()
                            .parse::<i64>()
                            .map(Value::Int)
                            .map_err(|_| RuntimeError {
                                line,
                                message: format!("cannot convert `{text}` to int"),
                            })
                    }
                    other => Err(RuntimeError {
                        line,
                        message: format!("cannot convert {} to int", other.type_name()),
                    }),
                }
            }
            "float" => {
                check_arity(name, &args, 1, 1, line)?;
                match &args[0] {
                    Value::Int(n) => Ok(Value::Float(*n as f64)),
                    Value::Float(f) => Ok(Value::Float(*f)),
                    Value::Bool(b) => Ok(Value::Float(if *b { 1.0 } else { 0.0 })),
                    Value::Str(text) => {
                        text.trim()
                            .parse::<f64>()
                            .map(Value::Float)
                            .map_err(|_| RuntimeError {
                                line,
                                message: format!("cannot convert `{text}` to float"),
                            })
                    }
                    other => Err(RuntimeError {
                        line,
                        message: format!("cannot convert {} to float", other.type_name()),
                    }),
                }
            }
            "bool" => {
                check_arity(name, &args, 1, 1, line)?;
                Ok(Value::Bool(args[0].truthy()))
            }
            "typeof" => {
                check_arity(name, &args, 1, 1, line)?;
                Ok(Value::Str(args[0].type_name().to_string()))
            }
            "Ok" => {
                check_arity(name, &args, 1, 1, line)?;
                Ok(Value::Result(Rc::new(StdResult::Ok(args[0].clone()))))
            }
            "Err" => {
                check_arity(name, &args, 1, 1, line)?;
                Ok(Value::Result(Rc::new(StdResult::Err(args[0].clone()))))
            }
            "Some" => {
                check_arity(name, &args, 1, 1, line)?;
                Ok(Value::Option(Rc::new(Some(args[0].clone()))))
            }
            "File" => {
                check_arity(name, &args, 1, 2, line)?;
                let Value::Str(path) = &args[0] else {
                    return Err(RuntimeError {
                        line,
                        message: format!(
                            "`File` expects a path string, got {}",
                            args[0].type_name()
                        ),
                    });
                };
                let mode = match args.get(1) {
                    None => FileMode::ReadWrite,
                    Some(Value::Str(mode)) => match mode.as_str() {
                        "r" => FileMode::Read,
                        "w" => FileMode::Write,
                        "a" => FileMode::Append,
                        "rw" | "r+" | "w+" => FileMode::ReadWrite,
                        other => {
                            return Err(RuntimeError {
                                line,
                                message: format!(
                                    "unknown file mode `{other}` (expected r, w, a or rw)"
                                ),
                            });
                        }
                    },
                    Some(other) => {
                        return Err(RuntimeError {
                            line,
                            message: format!(
                                "file mode must be a string, got {}",
                                other.type_name()
                            ),
                        });
                    }
                };
                Ok(Value::File(Rc::new(RefCell::new(FileHandle {
                    path: PathBuf::from(path),
                    mode,
                    closed: false,
                    started: false,
                }))))
            }
            "env" => {
                check_arity(name, &args, 1, 1, line)?;
                let Value::Str(key) = &args[0] else {
                    return Err(RuntimeError {
                        line,
                        message: format!(
                            "env expects a variable name, got {}",
                            args[0].type_name()
                        ),
                    });
                };
                Ok(Value::Option(Rc::new(
                    std::env::var(key).ok().map(Value::Str),
                )))
            }
            "env_or" => {
                check_arity(name, &args, 2, 2, line)?;
                let (Value::Str(key), Value::Str(default)) = (&args[0], &args[1]) else {
                    return Err(RuntimeError {
                        line,
                        message: "env_or expects two strings".into(),
                    });
                };
                Ok(Value::Str(
                    std::env::var(key).unwrap_or_else(|_| default.clone()),
                ))
            }
            "spawn" => {
                check_arity(name, &args, 1, 2, line)?;
                let Value::Str(program) = &args[0] else {
                    return Err(RuntimeError {
                        line,
                        message: format!(
                            "spawn expects a command name, got {}",
                            args[0].type_name()
                        ),
                    });
                };
                let mut command = Command::new(program);
                match args.get(1) {
                    None => {}
                    Some(Value::List(items)) | Some(Value::Array(items)) => {
                        for item in items.borrow().iter() {
                            let Value::Str(arg) = item else {
                                return Err(RuntimeError {
                                    line,
                                    message: format!(
                                        "spawn arguments must be strings, got {}",
                                        item.type_name()
                                    ),
                                });
                            };
                            command.arg(arg);
                        }
                    }
                    Some(other) => {
                        return Err(RuntimeError {
                            line,
                            message: format!(
                                "spawn expects a vec of argument strings, got {}",
                                other.type_name()
                            ),
                        });
                    }
                }
                let child = command.spawn().map_err(|e| RuntimeError {
                    line,
                    message: format!("failed to spawn `{program}`: {e}"),
                })?;
                Ok(Value::Process(Rc::new(RefCell::new(child))))
            }
            "regex_match" | "regex_find" | "regex_find_all" | "regex_replace" => {
                let expected = if name == "regex_replace" { 3 } else { 2 };
                check_arity(name, &args, expected, expected, line)?;
                let (Some(Value::Str(pattern)), Some(Value::Str(text))) =
                    (args.first(), args.get(1))
                else {
                    return Err(RuntimeError {
                        line,
                        message: format!("{name} expects string arguments"),
                    });
                };
                let regex = Regex::new(pattern).map_err(|e| RuntimeError {
                    line,
                    message: format!("invalid regex `{pattern}`: {e}"),
                })?;
                match name {
                    "regex_match" => Ok(Value::Bool(regex.is_match(text))),
                    "regex_find" => Ok(Value::Option(Rc::new(
                        regex
                            .find(text)
                            .map(|matched| Value::Str(matched.as_str().to_string())),
                    ))),
                    "regex_find_all" => {
                        let found: Vec<Value> = regex
                            .find_iter(text)
                            .map(|matched| Value::Str(matched.as_str().to_string()))
                            .collect();
                        Ok(Value::List(Rc::new(RefCell::new(found))))
                    }
                    _ => {
                        let Some(Value::Str(replacement)) = args.get(2) else {
                            return Err(RuntimeError {
                                line,
                                message: "regex_replace expects a replacement string".into(),
                            });
                        };
                        Ok(Value::Str(
                            regex.replace_all(text, replacement.as_str()).into_owned(),
                        ))
                    }
                }
            }
            "net::listen" => {
                check_arity(name, &args, 1, 1, line)?;
                let Value::Str(addr) = &args[0] else {
                    return Err(RuntimeError {
                        line,
                        message: format!(
                            "net::listen expects an address string, got {}",
                            args[0].type_name()
                        ),
                    });
                };
                let handle = net::listen(addr).map_err(|message| RuntimeError { line, message })?;
                Ok(Value::Listener(Rc::new(RefCell::new(handle))))
            }
            "net::connect" => {
                check_arity(name, &args, 1, 1, line)?;
                let Value::Str(addr) = &args[0] else {
                    return Err(RuntimeError {
                        line,
                        message: format!(
                            "net::connect expects an address string, got {}",
                            args[0].type_name()
                        ),
                    });
                };
                let handle =
                    net::connect(addr).map_err(|message| RuntimeError { line, message })?;
                Ok(Value::Connection(Rc::new(RefCell::new(handle))))
            }
            "native::load" => {
                check_arity(name, &args, 1, 1, line)?;
                let Value::Str(path) = &args[0] else {
                    return Err(RuntimeError {
                        line,
                        message: format!(
                            "native::load expects a library path string, got {}",
                            args[0].type_name()
                        ),
                    });
                };
                let handle =
                    native::load(path).map_err(|message| RuntimeError { line, message })?;
                Ok(Value::Library(Rc::new(RefCell::new(handle))))
            }
            "http::parse_request" => {
                check_arity(name, &args, 1, 1, line)?;
                let Value::Str(text) = &args[0] else {
                    return Err(RuntimeError {
                        line,
                        message: format!(
                            "http::parse_request expects raw request text, got {}",
                            args[0].type_name()
                        ),
                    });
                };
                let parsed =
                    http::parse_request(text).map_err(|message| RuntimeError { line, message })?;
                let mut map = BTreeMap::new();
                map.insert("method".to_string(), Value::Str(parsed.method));
                map.insert("path".to_string(), Value::Str(parsed.path));
                map.insert("version".to_string(), Value::Str(parsed.version));
                map.insert("headers".to_string(), headers_dict(parsed.headers));
                map.insert("body".to_string(), Value::Str(parsed.body));
                Ok(Value::Dict(Rc::new(RefCell::new(map))))
            }
            "http::response" => {
                check_arity(name, &args, 2, 3, line)?;
                let Value::Int(status) = args[0] else {
                    return Err(RuntimeError {
                        line,
                        message: format!(
                            "http::response expects an int status, got {}",
                            args[0].type_name()
                        ),
                    });
                };
                if !(100..=599).contains(&status) {
                    return Err(RuntimeError {
                        line,
                        message: format!("invalid HTTP status code {status}"),
                    });
                }
                let Value::Str(body) = &args[1] else {
                    return Err(RuntimeError {
                        line,
                        message: format!(
                            "http::response expects a string body, got {}",
                            args[1].type_name()
                        ),
                    });
                };
                let content_type = match args.get(2) {
                    None | Some(Value::Null) => String::new(),
                    Some(Value::Str(text)) => text.clone(),
                    Some(other) => {
                        return Err(RuntimeError {
                            line,
                            message: format!(
                                "http::response content type must be a string, got {}",
                                other.type_name()
                            ),
                        });
                    }
                };
                Ok(Value::Str(http::build_response(
                    status as u16,
                    body,
                    &content_type,
                )))
            }
            "http::request" => {
                check_arity(name, &args, 2, 4, line)?;
                let Value::Str(method) = &args[0] else {
                    return Err(RuntimeError {
                        line,
                        message: format!(
                            "http::request expects a method string, got {}",
                            args[0].type_name()
                        ),
                    });
                };
                let Value::Str(url) = &args[1] else {
                    return Err(RuntimeError {
                        line,
                        message: format!(
                            "http::request expects a URL string, got {}",
                            args[1].type_name()
                        ),
                    });
                };
                let headers = match args.get(2) {
                    None | Some(Value::Null) => Vec::new(),
                    Some(Value::Dict(map)) => map
                        .borrow()
                        .iter()
                        .map(|(key, value)| (key.clone(), value.to_text()))
                        .collect(),
                    Some(other) => {
                        return Err(RuntimeError {
                            line,
                            message: format!(
                                "http::request headers must be a dict, got {}",
                                other.type_name()
                            ),
                        });
                    }
                };
                let body = match args.get(3) {
                    None | Some(Value::Null) => None,
                    Some(Value::Str(text)) => Some(text.clone()),
                    Some(other) => {
                        return Err(RuntimeError {
                            line,
                            message: format!(
                                "http::request body must be a string, got {}",
                                other.type_name()
                            ),
                        });
                    }
                };
                let result = match http::request(method, url, headers, body) {
                    Ok(response) => {
                        let mut map = BTreeMap::new();
                        map.insert("status".to_string(), Value::Int(response.status as i64));
                        map.insert("headers".to_string(), headers_dict(response.headers));
                        map.insert("body".to_string(), Value::Str(response.body));
                        StdResult::Ok(Value::Dict(Rc::new(RefCell::new(map))))
                    }
                    Err(message) => StdResult::Err(Value::Str(message)),
                };
                Ok(Value::Result(Rc::new(result)))
            }
            "async::fetch" => {
                check_arity(name, &args, 1, 1, line)?;
                let Value::Str(url) = &args[0] else {
                    return Err(RuntimeError {
                        line,
                        message: format!(
                            "async::fetch expects a URL string, got {}",
                            args[0].type_name()
                        ),
                    });
                };
                Ok(result_value(http::fetch(url)))
            }
            "async::fetch_all" => {
                check_arity(name, &args, 1, 1, line)?;
                let urls = match &args[0] {
                    Value::List(items) | Value::Array(items) => {
                        let mut urls = Vec::new();
                        for item in items.borrow().iter() {
                            let Value::Str(url) = item else {
                                return Err(RuntimeError {
                                    line,
                                    message: format!(
                                        "async::fetch_all expects URL strings, got {}",
                                        item.type_name()
                                    ),
                                });
                            };
                            urls.push(url.clone());
                        }
                        urls
                    }
                    other => {
                        return Err(RuntimeError {
                            line,
                            message: format!(
                                "async::fetch_all expects a vec of URLs, got {}",
                                other.type_name()
                            ),
                        });
                    }
                };
                let results: Vec<Value> = http::fetch_all(urls)
                    .into_iter()
                    .map(result_value)
                    .collect();
                Ok(Value::List(Rc::new(RefCell::new(results))))
            }
            _ => Err(RuntimeError {
                line,
                message: format!("unknown function `{name}`"),
            }),
        }
    }
}

fn headers_dict(headers: Vec<(String, String)>) -> Value {
    let map: BTreeMap<String, Value> = headers
        .into_iter()
        .map(|(name, value)| (name, Value::Str(value)))
        .collect();
    Value::Dict(Rc::new(RefCell::new(map)))
}
