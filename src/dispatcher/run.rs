use std::fs;
use std::path::Path;
use std::process::Command;

use super::{ensure_initialized, CONSOLE};
use crate::config::{AppConfig, CONFIG};
use rich_rust::markup::escape;

/// Run a named script/alias or a .side file path
pub fn cmd_run(target: &str, dry_run: bool) -> Result<(), Box<dyn std::error::Error>> {
    // 1. alias from config (remembered between runs)
    let target = {
        let cfg = CONFIG.lock().unwrap();
        cfg.resolve_alias(target)
            .cloned()
            .unwrap_or_else(|| target.to_string())
    };

    // 2. if target is an existing file, run it directly (.side syntax)
    if Path::new(&target).exists() {
        return run_script_file(&target, dry_run);
    }

    // 3. look up script in scripts/main.toml next to the current directory
    ensure_initialized()?;
    let scripts = AppConfig::load_scripts();
    let entry = scripts
        .get(&target)
        .ok_or_else(|| format!("Script/alias not found: {target}"))?;

    match (&entry.bin, &entry.file) {
        (Some(bin), _) => {
            let args: Vec<&str> = entry
                .args
                .as_deref()
                .unwrap_or(&[])
                .iter()
                .map(|s| s.as_str())
                .collect();
            run_binary_cmd(bin, &args, dry_run)
        }
        (None, Some(file)) => {
            let path = file
                .to_str()
                .ok_or_else(|| format!("Invalid script path: {:?}", file))?;
            run_script_file(path, dry_run)
        }
        _ => Err(format!("Script {target} has neither bin nor file").into()),
    }
}

/// Execute a binary command (from scripts/main.toml [script] entries)
fn run_binary_cmd(
    bin: &str,
    args: &[&str],
    dry_run: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let cmdline = format!("{} {}", bin, args.join(" "));
    if dry_run {
        CONSOLE.print(&format!("[yellow]\\[DRY-RUN][/] {}", escape(&cmdline)));
        return Ok(());
    }
    CONSOLE.print(&format!("[green]$ [/]{}", escape(&cmdline)));
    let status = Command::new(bin).args(args).status()?;
    if !status.success() {
        return Err(format!("Command `{cmdline}` exited with code {:?}", status.code()).into());
    }
    Ok(())
}

fn split_args(line: &str) -> Result<Vec<String>, String> {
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

/// Run a .side script file line by line
fn run_script_file(path: &str, dry_run: bool) -> Result<(), Box<dyn std::error::Error>> {
    let content = fs::read_to_string(path)?;
    for (idx, line) in content.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        let tokens = split_args(line).map_err(|e| format!("Line [{}]: {e}", idx + 1))?;

        if tokens.is_empty() {
            continue;
        }

        let command = &tokens[0];
        let args = &tokens[1..];
        let cmdline = tokens.join(" ");

        if dry_run {
            CONSOLE.print(&format!(
                "[yellow]\\[DRY-RUN][/] [{}] {}",
                idx + 1,
                escape(&cmdline)
            ));
            continue;
        }

        CONSOLE.print(&format!(
            "[blue]\\[{}][/] [green]$ [/]{}",
            idx + 1,
            escape(&cmdline)
        ));

        let status = Command::new(command)
            .args(args)
            .status()
            .map_err(|e| format!("Line [{}] failed to start `{command}`: {e}", idx + 1))?;

        if !status.success() {
            return Err(format!(
                "Line [{}] `{cmdline}` exited with code {:?}",
                idx + 1,
                status.code()
            )
            .into());
        }
    }
    Ok(())
}
