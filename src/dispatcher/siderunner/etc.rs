use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::super::{CONSOLE, ensure_initialized};
use super::interpreter::{analyze, expand_with_plugins, parse};
use crate::plugins;
use super::run::run_script_file;
use crate::config::{AppConfig, CONFIG};
use rich_rust::markup::escape;

/// Follows the alias chain starting at `target` (remembered between runs)
fn resolve_alias_chain(target: &str) -> Result<String, Box<dyn std::error::Error>> {
    let cfg = CONFIG.lock().unwrap();
    let mut current = target.to_string();
    let mut seen = HashSet::new();
    while let Some(next) = cfg.resolve_alias(&current) {
        if !seen.insert(current.clone()) {
            return Err(format!("Alias cycle detected: {current}").into());
        }
        current = next.clone();
    }
    Ok(current)
}

/// Run a named script/alias or a .side file path
pub fn cmd_run(
    target: &str,
    dry_run: bool,
    extra_args: &[String],
    strict: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    // 1. resolve the alias chain from config (remembered between runs)
    let target = resolve_alias_chain(target)?;

    // 2. if target is an existing file, run it directly (.side syntax)
    if Path::new(&target).exists() {
        return run_script_file(&target, dry_run, None, extra_args, strict);
    }

    // 3. look up script in scripts/main.toml next to the current directory
    ensure_initialized()?;
    let project = AppConfig::load_project()?;
    let write_on = project
        .settings
        .write_on
        .unwrap_or_else(|| CONFIG.lock().unwrap().settings.write_on);
    let entry = project
        .scripts
        .get(&target)
        .ok_or_else(|| format!("Script/alias not found: {target}"))?;

    match (&entry.bin, &entry.file) {
        (Some(bin), _) => {
            let mut args: Vec<String> = entry.args.clone().unwrap_or_default();
            args.extend(extra_args.iter().cloned());
            run_binary_cmd(bin, &args, dry_run, write_on)
        }
        (None, Some(file)) => {
            let mut args: Vec<String> = entry.args.clone().unwrap_or_default();
            args.extend(extra_args.iter().cloned());
            let path = resolve_script_path(file)?;
            run_script_file(
                &path.to_string_lossy(),
                dry_run,
                Some(write_on),
                &args,
                strict,
            )
        }
        _ => Err(format!("Script {target} has neither bin nor file").into()),
    }
}

/// Resolve a script file: absolute paths and paths relative to the current
/// directory are used as-is, otherwise scripts/ is tried next.
fn resolve_script_path(file: &Path) -> Result<PathBuf, Box<dyn std::error::Error>> {
    if file.is_absolute() || file.exists() {
        return Ok(file.to_path_buf());
    }
    let candidate = AppConfig::scripts_dir().join(file);
    if candidate.exists() {
        return Ok(candidate);
    }
    Err(format!("Script file not found: {}", file.display()).into())
}

/// Execute a binary command (from scripts/main.toml [script] entries)
fn run_binary_cmd(
    bin: &str,
    args: &[String],
    dry_run: bool,
    write_on: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let cmdline = if args.is_empty() {
        bin.to_string()
    } else {
        format!("{bin} {}", args.join(" "))
    };
    if dry_run {
        CONSOLE.print(&format!("[yellow]\\[DRY-RUN][/] {}", escape(&cmdline)));
        return Ok(());
    }
    if write_on {
        CONSOLE.print(&format!("[green]$ [/]{}", escape(&cmdline)));
    }
    let status = Command::new(crate::dispatcher::siderunner::interpreter::resolve_program(bin)).args(args).status()?;
    if !status.success() {
        return Err(format!("Command `{cmdline}` exited with code {:?}", status.code()).into());
    }
    Ok(())
}

#[allow(dead_code)]
pub fn split_args(line: &str) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut chars = line.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '\\' if in_double => {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            c if c.is_whitespace() && !in_single && !in_double => {
                if !current.is_empty() {
                    args.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }
    if in_single || in_double {
        return Err("Unclosed quote".into());
    }
    if !current.is_empty() {
        args.push(current);
    }
    Ok(args)
}

/// Runs a task from scripts/main.toml and returns its exit code.
/// A `.side` task runs in a nested interpreter; a binary task is spawned directly.
pub fn run_named_task(name: &str, extra_args: &[String]) -> Result<i32, String> {
    let project = AppConfig::load_project()?;
    let write_on = project
        .settings
        .write_on
        .unwrap_or_else(|| CONFIG.lock().unwrap().settings.write_on);
    let entry = project
        .scripts
        .get(name)
        .ok_or_else(|| format!("task `{name}` not found in scripts/main.toml"))?;
    let mut args = entry.args.clone().unwrap_or_default();
    args.extend(extra_args.iter().cloned());
    match (&entry.bin, &entry.file) {
        (Some(bin), _) => {
            let status = Command::new(crate::dispatcher::siderunner::interpreter::resolve_program(bin))
                .args(&args)
                .status()
                .map_err(|e| format!("failed to start `{bin}`: {e}"))?;
            Ok(status.code().unwrap_or(-1))
        }
        (None, Some(file)) => {
            let path = resolve_script_path(file).map_err(|e| e.to_string())?;
            run_script_file(&path.to_string_lossy(), false, Some(write_on), &args, false)
                .map(|()| 0)
                .map_err(|e| e.to_string())
        }
        _ => Err(format!("task `{name}` has neither bin nor file")),
    }
}

/// Result of checking a `.side` file without executing it
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckReport {
    pub path: String,
    pub statements: usize,
}

/// Expands includes and parses a `.side` file; errors carry the original file and line
pub fn check_script_file(path: &str) -> Result<CheckReport, String> {
    let content = std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    let base_dir = Path::new(path)
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    let plugin_sources = plugins::load_sources();
    let mut expanded = expand_with_plugins(&content, base_dir, &plugin_sources)
        .map_err(|error| format!("{path}:{}: {}", error.line, error.message))?;
    expanded.map.main_file = Some(path.to_string());
    let program = parse(&expanded.source).map_err(|error| {
        let (file, line) = expanded.map.resolve(error.line);
        match file {
            Some(file) => format!("{file}:{line}: {}", error.message),
            None => format!("line {line}: {}", error.message),
        }
    })?;
    Ok(CheckReport {
        path: path.to_string(),
        statements: program.stmts.len(),
    })
}

/// Check a script or task without running it
pub fn cmd_check(target: &str) -> Result<(), Box<dyn std::error::Error>> {
    let target = resolve_alias_chain(target)?;

    if Path::new(&target).exists() {
        let report = check_script_file(&target)?;
        CONSOLE.print(&format!(
            "[green]ok[/] [cyan]{}[/] [yellow]({} statements)[/]",
            escape(&report.path),
            report.statements
        ));
        return Ok(());
    }

    ensure_initialized()?;
    let project = AppConfig::load_project()?;
    let entry = project
        .scripts
        .get(&target)
        .ok_or_else(|| format!("Script/alias not found: {target}"))?;
    match (&entry.bin, &entry.file) {
        (Some(bin), _) => {
            CONSOLE.print(&format!(
                "[yellow]task `{}` runs binary `{}` — nothing to check[/]",
                escape(&target),
                escape(bin)
            ));
            Ok(())
        }
        (None, Some(file)) => {
            let path = resolve_script_path(file)?;
            let report = check_script_file(&path.to_string_lossy())?;
            CONSOLE.print(&format!(
                "[green]ok[/] [cyan]{}[/] [yellow]({} statements)[/]",
                escape(&report.path),
                report.statements
            ));
            Ok(())
        }
        _ => Err(format!("Script {target} has neither bin nor file").into()),
    }
}

/// Runs the static safety analyzer on a `.side` file and prints its warnings
fn analyze_script_file(path: &str) -> Result<usize, String> {
    let content = std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    let base_dir = Path::new(path)
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    let plugin_sources = plugins::load_sources();
    let mut expanded = expand_with_plugins(&content, base_dir, &plugin_sources)
        .map_err(|error| format!("{path}:{}: {}", error.line, error.message))?;
    expanded.map.main_file = Some(path.to_string());
    let program = parse(&expanded.source).map_err(|error| {
        let (file, line) = expanded.map.resolve(error.line);
        match file {
            Some(file) => format!("{file}:{line}: {}", error.message),
            None => format!("line {line}: {}", error.message),
        }
    })?;
    let warnings = analyze(&program);
    for warning in &warnings {
        let (file, line) = expanded.map.resolve(warning.line);
        let location = match file {
            Some(file) => format!("{file}:{line}"),
            None => format!("line {line}"),
        };
        CONSOLE.print(&format!(
            r"[yellow]\[WARN][/] {location}: {}",
            escape(&warning.to_string())
        ));
    }
    Ok(warnings.len())
}

/// Analyze a script or task for unsafe patterns without running it
pub fn cmd_analyze(target: &str) -> Result<(), Box<dyn std::error::Error>> {
    let target = resolve_alias_chain(target)?;

    if Path::new(&target).exists() {
        let count = analyze_script_file(&target)?;
        if count > 0 {
            return Err(format!("{count} safety warning(s) in {target}").into());
        }
        CONSOLE.print(&format!(
            "[green]ok[/] [cyan]{}[/] [yellow](no safety warnings)[/]",
            escape(&target)
        ));
        return Ok(());
    }

    ensure_initialized()?;
    let project = AppConfig::load_project()?;
    let entry = project
        .scripts
        .get(&target)
        .ok_or_else(|| format!("Script/alias not found: {target}"))?;
    match (&entry.bin, &entry.file) {
        (Some(bin), _) => {
            CONSOLE.print(&format!(
                "[yellow]task `{}` runs binary `{}` — nothing to analyze[/]",
                escape(&target),
                escape(bin)
            ));
            Ok(())
        }
        (None, Some(file)) => {
            let path = resolve_script_path(file)?;
            let path = path.to_string_lossy().into_owned();
            let count = analyze_script_file(&path)?;
            if count > 0 {
                return Err(format!("{count} safety warning(s) in {path}").into());
            }
            CONSOLE.print(&format!(
                "[green]ok[/] [cyan]{}[/] [yellow](no safety warnings)[/]",
                escape(&path)
            ));
            Ok(())
        }
        _ => Err(format!("Script {target} has neither bin nor file").into()),
    }
}
