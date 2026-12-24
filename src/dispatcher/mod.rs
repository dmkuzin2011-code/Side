use std::env;
use std::process::ExitCode;
use std::sync::LazyLock;

use crate::args::{ARGS, Commands};
use crate::config::AppConfig;
use rich_rust::Console;
use rich_rust::markup::escape;
use rich_rust::renderables::{Column, Table};
use rich_rust::style::Style;

mod alias;
mod bin;
mod init;
mod proxy_cmd;
pub mod siderunner;

pub(crate) static CONSOLE: LazyLock<Console> = LazyLock::new(Console::new);

pub fn dispatcher() -> ExitCode {
    if ARGS.version {
        let ver: &str = option_env!("GIT_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"));
        CONSOLE.print(&format!("side {ver}"));
        return ExitCode::from(0);
    }

    let result = match &ARGS.command {
        Some(Commands::Init) => init::cmd_init(),
        Some(Commands::Alias { action }) => alias::cmd_alias(action),
        Some(Commands::Bin { name, args }) => bin::run_external_bin(name, args),
        Some(Commands::Proxy {
            nginx,
            output,
            container,
        }) => proxy_cmd::cmd_proxy(*nginx, output.clone(), *container),
        Some(Commands::Run {
            target,
            dry_run,
            extra_args,
        }) => siderunner::etc::cmd_run(target, *dry_run, extra_args),
        None => {
            print_help();
            return ExitCode::from(0);
        }
    };

    match result {
        Ok(()) => ExitCode::from(0),
        Err(e) => {
            CONSOLE.print(&format!("[red]\\[ERROR][/] {}", escape(&e.to_string())));
            ExitCode::from(1)
        }
    }
}

fn print_help() {
    CONSOLE.print("[bold]side[/] — automation tool");
    let cmd_style = Style::parse("cyan").unwrap_or_default();
    let mut table = Table::new().title("Commands");
    table.add_column(Column::new("Command").style(cmd_style));
    table.add_column(Column::new("Description"));
    table.add_row_cells([
        "init",
        "initialization (scripts/, bin/ in current directory)",
    ]);
    table.add_row_cells([
        "run <target> [--dry-run] [-- <args...>]",
        "run a script/alias or .side file",
    ]);
    table.add_row_cells(["alias add <name> <target>", "remember an alias"]);
    table.add_row_cells(["alias list", "show all remembered aliases"]);
    table.add_row_cells(["alias remove <name>", "remove an alias"]);
    table.add_row_cells(["bin <name> [args...]", "run a binary from bin folder"]);
    table.add_row_cells([
        "proxy [--nginx | --container]",
        "route traffic with nginx or container TCP proxy",
    ]);
    CONSOLE.print_renderable(&table);
}

/// Check that side was initialized in the current working directory
pub(crate) fn ensure_initialized() -> Result<(), Box<dyn std::error::Error>> {
    if AppConfig::is_initialized() {
        return Ok(());
    }
    let cwd = env::current_dir()?;
    Err(format!(
        "side is not initialized in {}.\nRun `side init` to create scripts/ and bin/ here.",
        cwd.display()
    )
    .into())
}
