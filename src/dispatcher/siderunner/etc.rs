use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::run::run_script_file;
use super::super::{CONSOLE, ensure_initialized};
use crate::config::{AppConfig, CONFIG};
use rich_rust::markup::escape;

/// Run a named script/alias or a .side file path
pub fn cmd_run(
    target: &str,
    dry_run: bool,
    extra_args: &[String],
) -> Result<(), Box<dyn std::error::Error>> {
    // 1. resolve the alias chain from config (remembered between runs)
    let target = {
        let cfg = CONFIG.lock().unwrap();
        let mut current = target.to_string();
        let mut seen = HashSet::new();
        while let Some(next) = cfg.resolve_alias(&current) {
            if !seen.insert(current.clone()) {
                return Err(format!("Alias cycle detected: {current}").into());
            }
            current = next.clone();
        }
        current
    };

    // 2. if target is an existing file, run it directly (.side syntax)
    if Path::new(&target).exists() {
        return run_script_file(&target, dry_run, None, extra_args);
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
            run_script_file(&path.to_string_lossy(), dry_run, Some(write_on), &args)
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
    if write_on{
        CONSOLE.print(&format!("[green]$ [/]{}", escape(&cmdline)));
    }
    let status = Command::new(bin).args(args).status()?;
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
            let status = Command::new(bin)
                .args(&args)
                .status()
                .map_err(|e| format!("failed to start `{bin}`: {e}"))?;
            Ok(status.code().unwrap_or(-1))
        }
        (None, Some(file)) => {
            let path = resolve_script_path(file).map_err(|e| e.to_string())?;
            run_script_file(&path.to_string_lossy(), false, Some(write_on), &args)
                .map(|()| 0)
                .map_err(|e| e.to_string())
        }
        _ => Err(format!("task `{name}` has neither bin nor file")),
    }
}
