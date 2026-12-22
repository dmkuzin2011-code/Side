use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::{CONSOLE, ensure_initialized};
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
        return run_script_file(&target, dry_run, extra_args);
    }

    // 3. look up script in scripts/main.toml next to the current directory
    ensure_initialized()?;
    let scripts = AppConfig::load_scripts()?;
    let entry = scripts
        .get(&target)
        .ok_or_else(|| format!("Script/alias not found: {target}"))?;

    match (&entry.bin, &entry.file) {
        (Some(bin), _) => {
            let mut args: Vec<String> = entry.args.clone().unwrap_or_default();
            args.extend(extra_args.iter().cloned());
            run_binary_cmd(bin, &args, dry_run)
        }
        (None, Some(file)) => {
            let path = resolve_script_path(file)?;
            run_script_file(&path.to_string_lossy(), dry_run, extra_args)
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
fn run_script_file(
    path: &str,
    dry_run: bool,
    extra_args: &[String],
) -> Result<(), Box<dyn std::error::Error>> {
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
        let mut args: Vec<String> = tokens[1..].to_vec();
        args.extend(extra_args.iter().cloned());
        let cmdline = if args.is_empty() {
            command.clone()
        } else {
            format!("{command} {}", args.join(" "))
        };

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
            .args(&args)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_args_handles_quotes_and_spaces() {
        assert_eq!(
            split_args(r#"echo "Hello, World!" 'a b'"#).unwrap(),
            vec!["echo", "Hello, World!", "a b"]
        );
    }

    #[test]
    fn split_args_handles_escaped_quote() {
        assert_eq!(
            split_args(r#"echo "say \"hi\"""#).unwrap(),
            vec!["echo", "say \"hi\""]
        );
    }

    #[test]
    fn split_args_reports_unclosed_quote() {
        assert!(split_args("echo \"oops").is_err());
        assert!(split_args("echo 'oops").is_err());
    }

    #[test]
    fn split_args_empty_line() {
        assert!(split_args("   ").unwrap().is_empty());
    }
}
