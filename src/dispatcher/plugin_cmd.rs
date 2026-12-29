use super::CONSOLE;
use crate::args::PluginAction;
use crate::plugins;
use rich_rust::markup::escape;
use rich_rust::renderables::{Column, Table};
use rich_rust::style::Style;

/// Manage plugins (`side plugin list/new`)
pub fn cmd_plugin(action: &PluginAction) -> Result<(), Box<dyn std::error::Error>> {
    match action {
        PluginAction::List => {
            let found = plugins::discover();
            if found.is_empty() {
                CONSOLE.print(
                    "[yellow]No plugins found.[/] Create one with [cyan]side plugin new <name>[/]",
                );
                return Ok(());
            }
            let mut table = Table::new().title("Plugins");
            table.add_column(Column::new("Name").style(Style::parse("cyan").unwrap_or_default()));
            table.add_column(Column::new("Version"));
            table.add_column(Column::new("Scope"));
            table.add_column(Column::new("Entry"));
            for plugin in found {
                table.add_row_cells([
                    plugin.name.as_str(),
                    plugin.version.as_deref().unwrap_or("-"),
                    plugin.scope.name(),
                    &plugin.entry.display().to_string(),
                ]);
            }
            CONSOLE.print_renderable(&table);
            CONSOLE.print(
                "  hooks: [cyan]hook_before_run[/], [cyan]hook_after_run[/], [cyan]hook_on_error[/]",
            );
        }

        PluginAction::New { name } => {
            let plugin = plugins::create(name)?;
            CONSOLE.print(&format!(
                "[green]Created plugin[/] [cyan]{}[/]",
                escape(&plugin.name)
            ));
            CONSOLE.print(&format!("  entry: {}", escape(&plugin.entry.display().to_string())));
            CONSOLE.print(&format!(
                "  functions are available in every script, e.g. [cyan]{}_hello(\"side\")[/]",
                escape(&plugins::identifier(&plugin.name))
            ));
            CONSOLE.print("  hooks: hook_before_run, hook_after_run, hook_on_error");
        }
    }
    Ok(())
}
