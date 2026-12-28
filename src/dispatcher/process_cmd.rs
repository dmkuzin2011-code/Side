use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::CONSOLE;
use crate::processes;
use rich_rust::markup::escape;
use rich_rust::renderables::{Column, Table};
use rich_rust::style::Style;

fn load_specs(names: &[String]) -> Result<Vec<processes::ProcessSpec>, Box<dyn std::error::Error>> {
    let path = processes::manifest_path();
    if !path.exists() {
        return Err(format!(
            "no process manifest: {} does not exist. Add [[process]] entries to it.",
            path.display()
        )
        .into());
    }
    let specs = processes::load_manifest(&path)?;
    if specs.is_empty() {
        return Err(format!("no processes defined in {}", path.display()).into());
    }
    if names.is_empty() {
        return Ok(specs);
    }
    let mut selected = Vec::new();
    for name in names {
        let spec = specs
            .iter()
            .find(|spec| &spec.name == name)
            .ok_or_else(|| format!("process `{name}` not found in {}", path.display()))?;
        selected.push(spec.clone());
    }
    Ok(selected)
}

/// `side up [names...]` — run processes in the foreground and supervise them
pub fn cmd_up(names: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let specs = load_specs(names)?;
    let state = processes::state_dir();
    CONSOLE.print(&format!(
        "[green]Starting {} process(es)[/] [yellow](Ctrl+C to stop)[/]",
        specs.len()
    ));
    for spec in &specs {
        CONSOLE.print(&format!(
            "  [cyan]{}[/] [green]->[/] {}",
            escape(&spec.name),
            escape(&spec.command_line())
        ));
    }

    let stop = Arc::new(AtomicBool::new(false));
    {
        let stop = stop.clone();
        std::thread::spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(_) => return,
            };
            runtime.block_on(async {
                let _ = tokio::signal::ctrl_c().await;
                stop.store(true, Ordering::SeqCst);
            });
        });
    }

    processes::run_up(&specs, &state, stop)?;
    CONSOLE.print("[yellow]All processes stopped[/]");
    Ok(())
}

/// `side ps` — show processes from the manifest and whether they are running
pub fn cmd_ps() -> Result<(), Box<dyn std::error::Error>> {
    let specs = load_specs(&[])?;
    let state = processes::state_dir();
    let statuses = processes::status(&state, &specs);
    let mut table = Table::new().title("Processes");
    table.add_column(Column::new("Name").style(Style::parse("cyan").unwrap_or_default()));
    table.add_column(Column::new("Status"));
    table.add_column(Column::new("PID"));
    table.add_column(Column::new("Restart"));
    table.add_column(Column::new("Command"));
    for status in statuses {
        let state_label = if status.running {
            "running".to_string()
        } else {
            "stopped".to_string()
        };
        let pid = status
            .pid
            .map(|pid| pid.to_string())
            .unwrap_or_else(|| "-".to_string());
        table.add_row_cells([
            status.name.as_str(),
            state_label.as_str(),
            pid.as_str(),
            status.restart.name(),
            status.command.as_str(),
        ]);
    }
    CONSOLE.print_renderable(&table);
    match processes::supervisor_pid(&state) {
        Some(pid) => CONSOLE.print(&format!(
            "[green]supervisor:[/] running [yellow](pid {pid})[/]"
        )),
        None => CONSOLE.print("[yellow]supervisor: not running[/]"),
    }
    Ok(())
}

/// `side logs <name> [--lines N]` — show the tail of a process log
pub fn cmd_logs(name: &str, lines: usize) -> Result<(), Box<dyn std::error::Error>> {
    let state = processes::state_dir();
    let text = processes::tail_log(&state, name, lines)?;
    if text.is_empty() {
        CONSOLE.print(&format!("[yellow]Log for `{}` is empty[/]", escape(name)));
    } else {
        CONSOLE.print_plain(&text);
    }
    Ok(())
}

/// `side down [names...]` — stop running processes
pub fn cmd_down(names: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let specs = load_specs(&[])?;
    let state = processes::state_dir();
    let supervisor = processes::supervisor_pid(&state);
    let stopped = processes::stop(&state, &specs, names)?;
    if let Some(pid) = supervisor {
        CONSOLE.print(&format!(
            "[green]Stopped supervisor[/] [yellow](pid {pid})[/]"
        ));
    }
    if stopped.is_empty() && supervisor.is_none() {
        CONSOLE.print("[yellow]No running processes[/]");
    } else {
        for name in stopped {
            CONSOLE.print(&format!("[green]Stopped[/] [cyan]{}[/]", escape(&name)));
        }
    }
    Ok(())
}
