use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use super::parser::ParseError;

const STD_MODULES: &[&str] = &[
    "vector",
    "string",
    "io",
    "exception",
    "math",
    "async",
    "http",
    "native",
    "net",
    "process",
    "regex",
    "env",
];

/// Expands `#include` directives: `std::...` modules are built in and validated,
/// `super::<name>` modules are loaded from the `.venv` folder next to the script.
pub fn expand_includes(source: &str, base_dir: Option<&Path>) -> Result<String, ParseError> {
    let mut visited = HashSet::new();
    expand(source, base_dir, &mut visited)
}

fn expand(
    source: &str,
    base_dir: Option<&Path>,
    visited: &mut HashSet<String>,
) -> Result<String, ParseError> {
    let mut included = String::new();
    let mut own = String::new();

    for (idx, line) in source.lines().enumerate() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("#include") else {
            own.push_str(line);
            own.push('\n');
            continue;
        };

        let line_no = idx + 1;
        let target = rest.trim();

        if let Some(module) = target.strip_prefix("super::") {
            let name = module.split("::").next().unwrap_or("").trim();
            if name.is_empty() {
                return Err(ParseError {
                    line: line_no,
                    message: "expected module name after `#include super::`".into(),
                });
            }
            if visited.insert(name.to_string()) {
                let path = resolve_module(name, base_dir);
                let text = fs::read_to_string(&path).map_err(|e| ParseError {
                    line: line_no,
                    message: format!(
                        "cannot read module `{name}` from {}: {e}",
                        path.display()
                    ),
                })?;
                let expanded = expand(&text, base_dir, visited)?;
                included.push_str(&expanded);
                included.push('\n');
            }
        } else if let Some(module) = target.strip_prefix("std::") {
            let name = module.split("::").next().unwrap_or("").trim();
            if !STD_MODULES.contains(&name) {
                return Err(ParseError {
                    line: line_no,
                    message: format!(
                        "unknown standard module `std::{name}` (available: {})",
                        STD_MODULES.join(", ")
                    ),
                });
            }
        } else {
            return Err(ParseError {
                line: line_no,
                message: format!(
                    "invalid include `{target}` (expected `std::...` or `super::...`)"
                ),
            });
        }

        // keep the line count so later error lines still match the source
        own.push('\n');
    }

    Ok(format!("{included}{own}"))
}

fn resolve_module(name: &str, base_dir: Option<&Path>) -> PathBuf {
    let file = format!("{name}.side");
    if let Some(base) = base_dir {
        let candidate = base.join(".venv").join(&file);
        if candidate.exists() {
            return candidate;
        }
    }
    PathBuf::from(".venv").join(file)
}
