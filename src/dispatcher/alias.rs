use super::CONSOLE;
use crate::args::AliasAction;
use crate::config::{AppConfig, CONFIG};
use rich_rust::markup::escape;

/// Returns an error if following the alias chain starting at `name` would loop.
fn check_alias_cycle(cfg: &AppConfig, name: &str, target: &str) -> Result<(), String> {
    let mut current = target.to_string();
    let mut seen = std::collections::HashSet::new();
    seen.insert(name.to_string());
    while let Some(next) = cfg.resolve_alias(&current) {
        if !seen.insert(current.clone()) {
            return Err(format!(
                "Alias `{name}` would create a cycle via `{current}`"
            ));
        }
        current = next.clone();
    }
    Ok(())
}

/// Manage remembered aliases (alias add / list / remove)
pub fn cmd_alias(action: &AliasAction) -> Result<(), Box<dyn std::error::Error>> {
    match action {
        AliasAction::Add { name, target } => {
            if name.trim().is_empty() {
                return Err("Alias name must not be empty".into());
            }
            if name == target {
                return Err(format!("Alias `{name}` cannot point to itself").into());
            }
            {
                let mut cfg = CONFIG.lock().unwrap();
                check_alias_cycle(&cfg, name, target)?;
                cfg.aliases.insert(name.clone(), target.clone());
                cfg.save()?;
            }
            CONSOLE.print(&format!(
                "[green]Alias saved:[/] [cyan]{}[/] [green]->[/] [cyan]{}[/]",
                escape(name),
                escape(target)
            ));
        }

        AliasAction::List => {
            let cfg = CONFIG.lock().unwrap();
            if let Some(err) = &cfg.load_error {
                return Err(format!("Aliases config is invalid: {err}").into());
            }
            if cfg.aliases.is_empty() {
                CONSOLE
                    .print("[yellow]No aliases found.[/] Example: [cyan]side alias add b build[/]");
            } else {
                CONSOLE.print("[bold]Remembered aliases:[/]");
                for (name, target) in &cfg.aliases {
                    CONSOLE.print(&format!(
                        "  [cyan]{}[/] [green]->[/] [cyan]{}[/]",
                        escape(name),
                        escape(target)
                    ));
                }
            }
        }
        AliasAction::Remove { name } => {
            let mut cfg = CONFIG.lock().unwrap();
            if cfg.aliases.remove(name).is_some() {
                cfg.save()?;
                CONSOLE.print(&format!(
                    "[green]Alias removed:[/] [cyan]{}[/]",
                    escape(name)
                ));
            } else {
                CONSOLE.print(&format!(
                    "[yellow]Alias not found:[/] [cyan]{}[/]",
                    escape(name)
                ));
            }
        }
    }
    Ok(())
}
