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
mod fmt_cmd;
mod init;
mod pkg_cmd;
mod plugin_cmd;
mod process_cmd;
mod proxy_cmd;
pub mod siderunner;

/// The repr highlighter is disabled: it recolors numbers, paths and URLs inside
/// plain text, so only the styles we pass in markup show up.
pub(crate) static CONSOLE: LazyLock<Console> =
    LazyLock::new(|| Console::builder().highlight(false).build());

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
            strict,
            extra_args,
        }) => siderunner::etc::cmd_run(target, *dry_run, extra_args, *strict),
        Some(Commands::Check { target }) => siderunner::etc::cmd_check(target),
        Some(Commands::Analyze { target }) => siderunner::etc::cmd_analyze(target),
        Some(Commands::Fmt { paths, check, diff }) => fmt_cmd::cmd_fmt(paths, *check, *diff),
        Some(Commands::Pkg { action }) => pkg_cmd::cmd_pkg(action),
        Some(Commands::Up { names }) => process_cmd::cmd_up(names),
        Some(Commands::Ps) => process_cmd::cmd_ps(),
        Some(Commands::Logs { name, lines }) => process_cmd::cmd_logs(name, *lines),
        Some(Commands::Down { names }) => process_cmd::cmd_down(names),
        Some(Commands::Plugin { action }) => plugin_cmd::cmd_plugin(action),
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
        "check <target>",
        "check a script or task without running it",
    ]);
    table.add_row_cells([
        "pkg add <name> <source> [...]",
        "install modules, native libs or extensions into .venv",
    ]);
    table.add_row_cells([
        "pkg install [names...]",
        "install [dependencies] from side.toml",
    ]);
    table.add_row_cells(["pkg list", "show installed packages"]);
    table.add_row_cells(["pkg remove <name>...", "remove packages"]);
    table.add_row_cells([
        "up [names...]",
        "start and supervise processes from scripts/processes.toml",
    ]);
    table.add_row_cells(["ps", "show process status"]);
    table.add_row_cells(["logs <name> [--lines N]", "show the tail of a process log"]);
    table.add_row_cells(["down [names...]", "stop running processes"]);
    table.add_row_cells(["plugin list", "list plugins from plugins/ and the global folder"]);
    table.add_row_cells(["plugin new <name>", "create a plugin in plugins/<name>"]);
    table.add_row_cells([
        "fmt [paths...] [--check | --diff]",
        "format .side files (indent, spacing, $ variables)",
    ]);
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
