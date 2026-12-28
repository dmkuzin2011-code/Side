use super::CONSOLE;
use crate::args::PkgAction;
use crate::pkg;
use rich_rust::markup::escape;
use rich_rust::renderables::{Column, Table};
use rich_rust::style::Style;

/// Manage modules installed into `.venv` (`side pkg add/list/remove`)
pub fn cmd_pkg(action: &PkgAction) -> Result<(), Box<dyn std::error::Error>> {
    let venv = pkg::venv_dir();
    let lock = pkg::lock_path();

    match action {
        PkgAction::Add { name, source } => {
            let entry = pkg::install(name, source, &venv, &lock)?;
            let mut details = format!("[green]Installed[/] [cyan]{}[/]", escape(&entry.name));
            if let Some(version) = &entry.version {
                details.push_str(&format!(" [yellow]{}[/]", escape(version)));
            }
            if let Some(commit) = &entry.commit {
                let short: String = commit.chars().take(8).collect();
                details.push_str(&format!(" [yellow]({})[/]", escape(&short)));
            }
            CONSOLE.print(&details);
            CONSOLE.print(&format!(
                "  use it with [cyan]#include super::{}[/]",
                escape(&entry.name)
            ));
        }

        PkgAction::List => {
            let packages = pkg::list(&lock)?;
            if packages.is_empty() {
                CONSOLE.print(
                    "[yellow]No packages installed.[/] Example: [cyan]side pkg add math ./math.side[/]",
                );
                return Ok(());
            }
            let mut table = Table::new().title("Installed packages");
            table.add_column(Column::new("Name").style(Style::parse("cyan").unwrap_or_default()));
            table.add_column(Column::new("Version"));
            table.add_column(Column::new("Source"));
            table.add_column(Column::new("Commit"));
            for package in packages {
                let commit = package
                    .commit
                    .as_deref()
                    .map(|commit| commit.chars().take(8).collect::<String>())
                    .unwrap_or_default();
                table.add_row_cells([
                    package.name.as_str(),
                    package.version.as_deref().unwrap_or("-"),
                    package.source.as_str(),
                    commit.as_str(),
                ]);
            }
            CONSOLE.print_renderable(&table);
        }

        PkgAction::Remove { name } => {
            if pkg::remove(name, &venv, &lock)? {
                CONSOLE.print(&format!(
                    "[green]Removed package:[/] [cyan]{}[/]",
                    escape(name)
                ));
            } else {
                CONSOLE.print(&format!(
                    "[yellow]Package not found:[/] [cyan]{}[/]",
                    escape(name)
                ));
            }
        }
    }
    Ok(())
}
