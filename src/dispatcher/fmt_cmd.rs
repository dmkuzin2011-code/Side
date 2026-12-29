use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use super::CONSOLE;
use crate::config::AppConfig;
use crate::dispatcher::siderunner::interpreter::{FormatOptions, format_source};
use rich_rust::markup::escape;

const SKIP_DIRS: &[&str] = &[".git", ".venv", ".side", "target", "node_modules", "dist"];

fn format_options() -> FormatOptions {
    let mut options = FormatOptions::default();
    if let Ok(project) = AppConfig::load_project() {
        if let Some(dollar) = project.format.dollar {
            options.dollar = dollar;
        }
        if let Some(indent) = project.format.indent {
            options.indent = indent.clamp(1, 16);
        }
    }
    options
}

fn collect_side_files(dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(|entry| entry.ok().map(|e| e.path())).collect();
    paths.sort();
    for path in paths {
        let name = path.file_name().and_then(|name| name.to_str()).unwrap_or("");
        if path.is_dir() {
            if !SKIP_DIRS.contains(&name) {
                collect_side_files(&path, files);
            }
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("side") {
            files.push(path);
        }
    }
}

fn collect_files(paths: &[String]) -> Result<Vec<PathBuf>, Box<dyn std::error::Error>> {
    let mut files = Vec::new();
    if paths.is_empty() {
        let cwd = env::current_dir()?;
        collect_side_files(&cwd, &mut files);
    } else {
        for raw in paths {
            let path = PathBuf::from(raw);
            if path.is_dir() {
                collect_side_files(&path, &mut files);
            } else if path.exists() {
                files.push(path);
            } else {
                return Err(format!("path not found: {raw}").into());
            }
        }
    }
    files.sort();
    files.dedup();
    Ok(files)
}

fn print_diff(old: &str, new: &str) {
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();
    let prefix = old_lines
        .iter()
        .zip(new_lines.iter())
        .take_while(|(a, b)| a == b)
        .count();
    let suffix = old_lines[prefix..]
        .iter()
        .rev()
        .zip(new_lines[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let old_end = old_lines.len() - suffix;
    let new_end = new_lines.len() - suffix;
    if prefix > 0 {
        CONSOLE.print(&format!("  {}", escape(old_lines[prefix - 1])));
    }
    for line in &old_lines[prefix..old_end] {
        CONSOLE.print(&format!("[red]- {}[/]", escape(line)));
    }
    for line in &new_lines[prefix..new_end] {
        CONSOLE.print(&format!("[green]+ {}[/]", escape(line)));
    }
    if suffix > 0 {
        CONSOLE.print(&format!("  {}", escape(old_lines[old_end])));
    }
}

pub fn cmd_fmt(
    paths: &[String],
    check: bool,
    diff: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let options = format_options();
    let files = collect_files(paths)?;
    if files.is_empty() {
        CONSOLE.print("[yellow]no .side files found[/]");
        return Ok(());
    }

    let mut changed = 0usize;
    for file in &files {
        let source = fs::read_to_string(file)
            .map_err(|e| format!("cannot read {}: {e}", file.display()))?;
        let formatted = format_source(&source, &options);
        if formatted == source {
            continue;
        }
        changed += 1;
        let display = escape(&file.display().to_string());
        if diff {
            CONSOLE.print(&format!("[yellow]--- {display}[/]"));
            print_diff(&source, &formatted);
        } else if check {
            CONSOLE.print(&format!("[yellow]would reformat[/] {display}"));
        } else {
            fs::write(file, formatted)
                .map_err(|e| format!("cannot write {}: {e}", file.display()))?;
            CONSOLE.print(&format!("[green]formatted[/] {display}"));
        }
    }

    if check || diff {
        if changed > 0 {
            return Err(format!("{changed} file(s) need formatting").into());
        }
        CONSOLE.print("[green]all files are formatted[/]");
    } else {
        CONSOLE.print(&format!(
            "[green]{changed} file(s) formatted[/], {} unchanged",
            files.len() - changed
        ));
    }
    Ok(())
}
