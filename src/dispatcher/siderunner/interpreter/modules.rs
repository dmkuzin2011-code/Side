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
    "side",
];

/// Where an expanded line came from: `file == None` means the main script
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceLocation {
    pub file: Option<String>,
    pub line: usize,
}

/// Maps lines of the expanded script back to their original files
#[derive(Debug, Clone, Default)]
pub struct SourceMap {
    locations: Vec<SourceLocation>,
    /// Path of the main script, used for lines that belong to it
    pub main_file: Option<String>,
}

impl SourceMap {
    pub fn location(&self, line: usize) -> Option<&SourceLocation> {
        if line == 0 {
            return None;
        }
        self.locations.get(line - 1)
    }

    /// Resolves an expanded line into `(file, original line in that file)`
    pub fn resolve(&self, line: usize) -> (Option<String>, usize) {
        match self.location(line) {
            Some(location) => (
                location.file.clone().or_else(|| self.main_file.clone()),
                location.line,
            ),
            None => (self.main_file.clone(), line),
        }
    }
}

/// Source after `#include` expansion together with the line map
#[derive(Debug, Clone)]
pub struct ExpandedSource {
    pub source: String,
    pub map: SourceMap,
}

#[derive(Default)]
struct LineBuilder {
    text: String,
    locations: Vec<SourceLocation>,
}

impl LineBuilder {
    fn push_line(&mut self, file: Option<&str>, line: usize, text: &str) {
        self.text.push_str(text);
        self.text.push('\n');
        self.locations.push(SourceLocation {
            file: file.map(str::to_string),
            line,
        });
    }

    fn append(&mut self, mut other: LineBuilder) {
        self.text.push_str(&other.text);
        self.locations.append(&mut other.locations);
    }
}

/// A plugin source prepended to a script before parsing
#[derive(Debug, Clone)]
pub struct PluginSource {
    pub name: String,
    /// Entry file path, used to map errors back to the plugin
    pub path: String,
    pub source: String,
    pub base_dir: Option<PathBuf>,
}

/// Expands `#include` directives: `std::...` modules are built in and validated,
/// `super::<name>` modules are loaded from the `.venv` folder next to the script.
pub fn expand_includes(
    source: &str,
    base_dir: Option<&Path>,
) -> Result<ExpandedSource, ParseError> {
    expand_with_plugins(source, base_dir, &[])
}

/// Expands the script together with plugin sources; plugin lines are prepended
/// and mapped back to their own files, so errors in a plugin point at the plugin
pub fn expand_with_plugins(
    source: &str,
    base_dir: Option<&Path>,
    plugins: &[PluginSource],
) -> Result<ExpandedSource, ParseError> {
    let mut visited = HashSet::new();
    let mut included = LineBuilder::default();
    let mut own = LineBuilder::default();
    for plugin in plugins {
        let mut plugin_own = LineBuilder::default();
        expand_source(
            &plugin.source,
            plugin.base_dir.as_deref(),
            &mut visited,
            Some(&plugin.path),
            &mut included,
            &mut plugin_own,
        )?;
        included.append(plugin_own);
    }
    expand_source(
        source,
        base_dir,
        &mut visited,
        None,
        &mut included,
        &mut own,
    )?;
    included.append(own);
    Ok(ExpandedSource {
        source: included.text,
        map: SourceMap {
            locations: included.locations,
            main_file: None,
        },
    })
}

fn expand_source(
    source: &str,
    base_dir: Option<&Path>,
    visited: &mut HashSet<String>,
    file: Option<&str>,
    included: &mut LineBuilder,
    own: &mut LineBuilder,
) -> Result<(), ParseError> {
    for (idx, line) in source.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = line.trim();
        let Some(rest) = trimmed
            .strip_prefix("#include")
            .filter(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
        else {
            own.push_line(file, line_no, line);
            continue;
        };

        let target = rest.trim();

        if let Some(module) = target.strip_prefix("super::") {
            let segments: Vec<&str> = module.split("::").map(str::trim).collect();
            if segments.is_empty() || segments.iter().any(|segment| segment.is_empty()) {
                return Err(ParseError {
                    line: line_no,
                    message: "expected module name after `#include super::`".into(),
                });
            }
            let module_name = segments.join("::");
            let path = resolve_module(&segments, base_dir, file);
            let key = fs::canonicalize(&path)
                .unwrap_or_else(|_| path.clone())
                .to_string_lossy()
                .into_owned();
            if visited.insert(key) {
                let text = fs::read_to_string(&path).map_err(|e| ParseError {
                    line: line_no,
                    message: format!(
                        "cannot read module `{module_name}` from {}: {e}",
                        path.display()
                    ),
                })?;
                let module_file = path.to_string_lossy().into_owned();
                let mut module_own = LineBuilder::default();
                expand_source(
                    &text,
                    base_dir,
                    visited,
                    Some(&module_file),
                    included,
                    &mut module_own,
                )?;
                included.append(module_own);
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
        own.push_line(file, line_no, "");
    }

    Ok(())
}

/// Looks for a module in `.venv` next to the script, then in `.venv` of the
/// current directory. A module is `<name>.side`, a package directory with
/// `<name>/<name>.side`, or a package directory with `<name>/mod.side`.
/// `super::package::submodule` loads `<package>/<submodule>.side` (or the same
/// directory forms) from an installed package; inside a package file
/// `super::submodule` first checks siblings of the current file.
fn resolve_module(segments: &[&str], base_dir: Option<&Path>, current_file: Option<&str>) -> PathBuf {
    if segments.len() == 1 {
        let name = segments[0];
        if let Some(file) = current_file
            && let Some(dir) = Path::new(file).parent()
        {
            let candidates = [
                dir.join(format!("{name}.side")),
                dir.join(name).join(format!("{name}.side")),
                dir.join(name).join("mod.side"),
            ];
            if let Some(found) = candidates.into_iter().find(|candidate| candidate.exists()) {
                return found;
            }
        }
    }

    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(base) = base_dir {
        roots.push(base.join(".venv"));
    }
    roots.push(PathBuf::from(".venv"));

    for root in &roots {
        if segments.len() == 1 {
            let name = segments[0];
            let candidates = [
                root.join(format!("{name}.side")),
                root.join(name).join(format!("{name}.side")),
                root.join(name).join("mod.side"),
            ];
            if let Some(found) = candidates.into_iter().find(|candidate| candidate.exists()) {
                return found;
            }
        } else {
            let package = root.join(segments[0]);
            let relative: PathBuf = segments[1..].iter().collect();
            let last = segments[segments.len() - 1];
            let candidates = [
                package.join(format!("{}.side", relative.display())),
                package.join(&relative).join(format!("{last}.side")),
                package.join(&relative).join("mod.side"),
            ];
            if let Some(found) = candidates.into_iter().find(|candidate| candidate.exists()) {
                return found;
            }
        }
    }

    let fallback = PathBuf::from(".venv");
    if segments.len() == 1 {
        fallback.join(format!("{}.side", segments[0]))
    } else {
        let mut path = fallback.join(segments[0]);
        for segment in &segments[1..] {
            path = path.join(segment);
        }
        path.with_extension("side")
    }
}
