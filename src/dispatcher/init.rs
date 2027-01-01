use std::env;
use std::fs;

use super::CONSOLE;
use crate::config::AppConfig;
use rich_rust::markup::escape;
use rich_rust::renderables::{Column, Table};
use rich_rust::style::Style;

/// Initialize the tool: create scripts/ and bin/ in the current working directory
pub fn cmd_init() -> Result<(), Box<dyn std::error::Error>> {
    let cwd = env::current_dir()?;
    let scripts_dir = AppConfig::scripts_dir();
    let bin_dir = AppConfig::bin_dir();
    let plugins_dir = crate::plugins::project_plugins_dir();
    let aliases_path = AppConfig::aliases_path();

    let was_initialized = AppConfig::is_initialized();

    fs::create_dir_all(&scripts_dir)?;
    fs::create_dir_all(&bin_dir)?;
    fs::create_dir_all(&plugins_dir)?;

    // Global aliases live in the system config dir (AppData on Windows)
    if let Some(parent) = aliases_path.parent() {
        fs::create_dir_all(parent)?;
    }
    if !aliases_path.exists() {
        fs::write(&aliases_path, "[aliases]\n")?;
    }

    let main_toml = scripts_dir.join("main.toml");
    if !main_toml.exists() {
        let example = r#"[settings]
write_on = false

[format]
dollar = true
indent = 4

[[script]]
name = "build"
bin = "cargo"
args = ["build", "--release"]

[[script]]
name = "test"
bin = "cargo"
args = ["test"]

[[script]]
name = "hello"
file = "hello.side"
"#;
        fs::write(&main_toml, example)?;
    }

    let hello_side = scripts_dir.join("hello.side");
    if !hello_side.exists() {
        let hello_example = r#"// Task defined in scripts/main.toml: `side run hello -- <name>`
set name = "world";
if [ len($args) > 0 ] {
    set name = $args[0];
}
print("Hello, $name!");
"#;
        fs::write(&hello_side, hello_example)?;
    }

    let proxy_toml = scripts_dir.join("proxy.toml");
    if !proxy_toml.exists() {
        let proxy_example = r#"[[proxy]]
listen = "0.0.0.0:8080"
backend = "127.0.0.1:3000"
location = "/api"

[[proxy]]
listen = "0.0.0.0:9090"
backend = "127.0.0.1:5000"
location = "/web"
"#;
        fs::write(&proxy_toml, proxy_example)?;
    }

    let title = if was_initialized {
        "side is already initialized"
    } else {
        "side initialized!"
    };
    CONSOLE.print(&format!(
        "[bold green]{}[/] [yellow]({})[/]",
        escape(title),
        escape(&cwd.display().to_string())
    ));

    let mut paths = Table::new();
    paths.add_column(Column::new("What").style(Style::parse("bold").unwrap_or_default()));
    paths.add_column(Column::new("Path").style(Style::parse("cyan").unwrap_or_default()));
    paths.add_row_cells(["scripts", &scripts_dir.display().to_string()]);
    paths.add_row_cells(["binaries", &bin_dir.display().to_string()]);
    paths.add_row_cells(["plugins", &plugins_dir.display().to_string()]);
    paths.add_row_cells(["aliases", &aliases_path.display().to_string()]);
    CONSOLE.print_renderable(&paths);

    CONSOLE.print("[yellow]Next steps:[/]");
    let mut next = Table::new();
    next.add_column(Column::new("Command").style(Style::parse("cyan").unwrap_or_default()));
    next.add_column(Column::new("Description"));
    next.add_row_cells(["side run build", "run script from scripts/main.toml"]);
    next.add_row_cells([
        "side run hello -- Alice",
        "run a .side script task with args",
    ]);
    next.add_row_cells(["side alias add b build", "remember an alias"]);
    next.add_row_cells(["side plugin new demo", "create a plugin in plugins/demo"]);
    next.add_row_cells([
        "side proxy --nginx",
        "generate nginx config from scripts/proxy.toml",
    ]);
    next.add_row_cells([
        "side proxy --container",
        "start internal TCP proxy in container",
    ]);
    CONSOLE.print_renderable(&next);
    Ok(())
}
