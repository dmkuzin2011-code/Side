use super::CONSOLE;
use crate::args::AliasAction;
use crate::config::CONFIG;
use rich_rust::markup::escape;

/// Manage remembered aliases (alias add / list / remove)
pub fn cmd_alias(action: &AliasAction) -> Result<(), Box<dyn std::error::Error>> {
    match action {
        AliasAction::Add { name, target } => {
            let mut cfg = CONFIG.lock().unwrap();
            cfg.aliases.insert(name.clone(), target.clone());
            cfg.save()?;
            CONSOLE.print(&format!(
                "[green]Alias saved:[/] [cyan]{}[/] [green]->[/] [cyan]{}[/]",
                escape(name),
                escape(target)
            ));
        }

        AliasAction::List => {
            let aliases = &CONFIG.lock().unwrap().aliases;
            if aliases.is_empty() {
                CONSOLE.print(
                    "[yellow]No aliases found.[/] Example: [cyan]side alias add b build[/]",
                );
            } else {
                CONSOLE.print("[bold]Remembered aliases:[/]");
                for (name, target) in aliases {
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
