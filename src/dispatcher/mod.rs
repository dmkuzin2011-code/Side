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

pub(crate) static CONSOLE: LazyLock<Console> = LazyLock::new(create_console);

/// Builds the shared console: automatic repr highlighting is disabled (it used to
/// color numbers inside plain messages such as the version string) and on Windows
/// ANSI is only emitted when virtual terminal processing could be enabled, so
/// legacy consoles never show raw escape sequences.
fn create_console() -> Console {
    let mut builder = Console::builder().highlight(false);
    #[cfg(windows)]
    if !enable_virtual_terminal() {
        builder = builder.force_terminal(false);
    }
    builder.build()
}

#[cfg(windows)]
fn enable_virtual_terminal() -> bool {
    use std::os::raw::c_void;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetStdHandle(which: u32) -> *mut c_void;
        fn GetConsoleMode(handle: *mut c_void, mode: *mut u32) -> i32;
        fn SetConsoleMode(handle: *mut c_void, mode: u32) -> i32;
    }

    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x0004;

    unsafe {
        let handle = GetStdHandle(STD_OUTPUT_HANDLE);
        if handle.is_null() || handle as isize == -1 {
            return false;
        }
        let mut mode = 0u32;
        if GetConsoleMode(handle, &mut mode) == 0 {
            return false;
        }
        if mode & ENABLE_VIRTUAL_TERMINAL_PROCESSING != 0 {
            return true;
        }
        SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING) != 0
    }
}

pub fn dispatcher() -> ExitCode {
    if ARGS.version {
        let ver: &str = option_env!("GIT_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"));
        println!("side {ver}");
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
        Some(Commands::Check { target }) => siderunner::etc::cmd_check(target),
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
        "pkg add <name> <source>",
        "install a module into .venv (git url or path)",
    ]);
    table.add_row_cells(["pkg list", "show installed packages"]);
    table.add_row_cells(["pkg remove <name>", "remove a package"]);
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
