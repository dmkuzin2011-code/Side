use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;
use std::process::ExitCode;

use crate::args::{AliasAction, ARGS, Commands};
use crate::config::{AppConfig, CONFIG};
use crate::proxy;
use rich_rust::markup::escape;
use rich_rust::renderables::{Column, Table};
use rich_rust::style::Style;
use rich_rust::{Console};

static CONSOLE: LazyLock<Console> = LazyLock::new(Console::new);

pub fn dispatcher() -> ExitCode {
    if ARGS.version {
        let ver: &str = option_env!("GIT_VERSION").unwrap_or("dev(or you don`t have a git)");
        CONSOLE.print(&format!("{ver}"));
        return ExitCode::from(0);
    }

    match &ARGS.command {
        Some(Commands::Init) => {
            if let Err(e) = cmd_init() {
                CONSOLE.print(&format!("[red]\\[ERROR][/] {}", escape(&e.to_string())));
                return ExitCode::from(1);
            }
        }
        Some(Commands::Alias { action }) => {
            if let Err(e) = cmd_alias(action) {
                CONSOLE.print(&format!("[red]\\[ERROR][/] {}", escape(&e.to_string())));
                return ExitCode::from(1);
            }
        }
        Some(Commands::Bin { name, args }) => {
            if let Err(e) = run_external_bin(name, args) {
                CONSOLE.print(&format!("[red]\\[ERROR][/] {}", escape(&e.to_string())));
                return ExitCode::from(1);
            }
        }
        Some(Commands::Proxy { nginx, output, container }) => {
            if let Err(e) = cmd_proxy(*nginx, output.clone(), *container) {
                CONSOLE.print(&format!("[red]\\[ERROR][/] {}", escape(&e.to_string())));
                return ExitCode::from(1);
            }
        }
        Some(Commands::Run { target, dry_run }) => {
            if let Err(e) = cmd_run(target, *dry_run) {
                CONSOLE.print(&format!("[red]\\[ERROR][/] {}", escape(&e.to_string())));
                return ExitCode::from(1);
            }
        }
        None => {
            CONSOLE.print("[bold]side[/] — automation tool");
            let cmd_style = Style::parse("cyan").unwrap_or_default();
            let mut table = Table::new().title("Commands");
            table.add_column(Column::new("Command").style(cmd_style));
            table.add_column(Column::new("Description"));
            table.add_row_cells([
                "init",
                "initialization (scripts/, bin/ in current directory)",
            ]);
            table.add_row_cells(["run <target> [--dry-run]", "run a script/alias or .side file"]);
            table.add_row_cells(["alias add <name> <target>", "remember an alias"]);
            table.add_row_cells(["alias list", "show all remembered aliases"]);
            table.add_row_cells(["alias remove <name>", "remove an alias"]);
            table.add_row_cells(["bin <name> [args...]", "run a binary from bin folder"]);
            table.add_row_cells([
                "proxy [--nginx | --container]",
                "route traffic with nginx or container TCP proxy",
            ]);
            CONSOLE.print_renderable(&table);
            return ExitCode::from(1);
            
        }
    };
    ExitCode::from(0)
}

/// Initialize the tool: create scripts/ and bin/ in the current working directory
fn cmd_init() -> Result<(), Box<dyn std::error::Error>> {
    let cwd = env::current_dir()?;
    let scripts_dir = AppConfig::scripts_dir();
    let bin_dir = AppConfig::bin_dir();
    let aliases_path = AppConfig::aliases_path();

    let was_initialized = AppConfig::is_initialized();

    fs::create_dir_all(&scripts_dir)?;
    fs::create_dir_all(&bin_dir)?;

    // Global aliases live in the system config dir (AppData on Windows)
    if let Some(parent) = aliases_path.parent() {
        fs::create_dir_all(parent)?;
    }
    if !aliases_path.exists() {
        fs::write(&aliases_path, "[aliases]\n")?;
    }

    let main_toml = scripts_dir.join("main.toml");
    if !main_toml.exists() {
        let example = r#"[[script]]
name = "build"
bin = "cargo"
args = ["build", "--release"]

[[script]]
name = "test"
bin = "cargo"
args = ["test"]
"#;
        fs::write(&main_toml, example)?;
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
    paths.add_row_cells(["aliases", &aliases_path.display().to_string()]);
    CONSOLE.print_renderable(&paths);

    CONSOLE.print("[yellow]Next steps:[/]");
    let mut next = Table::new();
    next.add_column(Column::new("Command").style(Style::parse("cyan").unwrap_or_default()));
    next.add_column(Column::new("Description"));
    next.add_row_cells(["side run build", "run script from scripts/main.toml"]);
    next.add_row_cells(["side alias add b build", "remember an alias"]);
    next.add_row_cells(["side proxy --nginx", "generate nginx config from scripts/proxy.toml"]);
    next.add_row_cells(["side proxy --container", "start internal TCP proxy in container"]);
    CONSOLE.print_renderable(&next);
    Ok(())
}

/// Check that side was initialized in the current working directory
fn ensure_initialized() -> Result<(), Box<dyn std::error::Error>> {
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


/// Manage remembered aliases (alias add / list / remove)
fn cmd_alias(action: &AliasAction) -> Result<(), Box<dyn std::error::Error>> {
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
                CONSOLE.print("[yellow]No aliases found.[/] Example: [cyan]side alias add b build[/]");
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
                CONSOLE.print(&format!("[green]Alias removed:[/] [cyan]{}[/]", escape(name)));
            } else {
                CONSOLE.print(&format!("[yellow]Alias not found:[/] [cyan]{}[/]", escape(name)));
            }
        }

    }
    Ok(())
}

/// Run a named script/alias or a .side file path
fn cmd_run(target: &str, dry_run: bool) -> Result<(), Box<dyn std::error::Error>> {
    // 1. alias from config (remembered between runs)
    let target = {
        let cfg = CONFIG.lock().unwrap();
        cfg.resolve_alias(target)
            .cloned()
            .unwrap_or_else(|| target.to_string())
    };

    // 2. if target is an existing file, run it directly (.side syntax)
    if Path::new(&target).exists() {
        return run_script_file(&target, dry_run);
    }

    // 3. look up script in scripts/main.toml next to the current directory
    ensure_initialized()?;
    let scripts = AppConfig::load_scripts();
    let entry = scripts
        .get(&target)
        .ok_or_else(|| format!("Script/alias not found: {target}"))?;


    match (&entry.bin, &entry.file) {
        (Some(bin), _) => {
            let args: Vec<&str> = entry
                .args
                .as_deref()
                .unwrap_or(&[])
                .iter()
                .map(|s| s.as_str())
                .collect();
            run_binary_cmd(bin, &args, dry_run)
        }
        (None, Some(file)) => {
            let path = file
                .to_str()
                .ok_or_else(|| format!("Invalid script path: {:?}", file))?;
            run_script_file(path, dry_run)
        }
        _ => Err(format!("Script {target} has neither bin nor file").into()),
    }
}

/// Execute a binary command (from scripts/main.toml [script] entries)
fn run_binary_cmd(bin: &str, args: &[&str], dry_run: bool) -> Result<(), Box<dyn std::error::Error>> {
    let cmdline = format!("{} {}", bin, args.join(" "));
    if dry_run {
        CONSOLE.print(&format!("[yellow]\\[DRY-RUN][/] {}", escape(&cmdline)));
        return Ok(());
    }
    CONSOLE.print(&format!("[green]$ [/]{}", escape(&cmdline)));
    let status = Command::new(bin).args(args).status()?;
    if !status.success() {
        return Err(format!("Command `{cmdline}` exited with code {:?}", status.code()).into());
    }
    Ok(())
}
fn split_args(line: &str) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut chars = line.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '\\' if in_double => {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            c if c.is_whitespace() && !in_single && !in_double => {
                if !current.is_empty() {
                    args.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }
    if in_single || in_double {
        return Err("Unclosed quote".into());
    }
    if !current.is_empty() {
        args.push(current);
    }
    Ok(args)
}
/// Run a .side script file line by line
fn run_script_file(path: &str, dry_run: bool) -> Result<(), Box<dyn std::error::Error>> {
    let content = fs::read_to_string(path)?;
    for (idx, line) in content.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        let tokens = split_args(line)
            .map_err(|e| format!("Line [{}]: {e}", idx + 1))?;

        if tokens.is_empty() {
            continue;
        }

        let command = &tokens[0];
        let args = &tokens[1..];
        let cmdline = tokens.join(" ");

        if dry_run {
            CONSOLE.print(&format!(
                "[yellow]\\[DRY-RUN][/] [{}] {}",
                idx + 1,
                escape(&cmdline)
            ));
            continue;
        }

        CONSOLE.print(&format!(
            "[blue]\\[{}][/] [green]$ [/]{}",
            idx + 1,
            escape(&cmdline)
        ));
        
        let status = Command::new(command)
            .args(args)
            .status()
            .map_err(|e| format!("Line [{}] failed to start `{command}`: {e}", idx + 1))?;

        if !status.success() {
            return Err(format!(
                "Line [{}] `{cmdline}` exited with code {:?}",
                idx + 1, status.code()
            ).into());
        }
    }
    Ok(())
}
/// Run an external binary from the bin folder with its own functionality
fn run_external_bin(name: &str, args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    ensure_initialized()?;
    let path = AppConfig::resolve_bin_path(name);

    let args: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    let cmdline = format!("{} {}", path.display(), args.join(" "));

    CONSOLE.print(&format!("[green]$ [/]{}", escape(&cmdline)));
    let status = Command::new(&path).args(&args).status()?;
    if !status.success() {
        return Err(format!("Binary `{cmdline}` exited with code {:?}", status.code()).into());
    }
    Ok(())
}

/// Handle the `side proxy` command: load routes from scripts/proxy.toml, generate nginx config, or run container proxy
fn cmd_proxy(
    nginx: bool,
    output: PathBuf,
    container: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let proxy_path = AppConfig::scripts_dir().join("proxy.toml");
    if !proxy_path.exists() {
        ensure_initialized()?;
        CONSOLE.print(&format!(
            "[yellow]No proxy config found:[/] {} does not exist. Run `side init` or create it manually.",
            escape(&proxy_path.display().to_string())
        ));
        return Ok(());
    }
    let routes = proxy::load_proxy_config(&proxy_path)?;

    if routes.is_empty() {
        CONSOLE.print_plain(&format!(
            "No proxy routes found in {}. Add [[proxy]] entries to it.",
            proxy_path.display()
        ));
        return Ok(());
    }


    if nginx {
        proxy::write_nginx_config(&routes, &output)?;
        CONSOLE.print(&format!(
            "[green]Nginx config written to {}[/]",
            escape(&output.display().to_string())
        ));
        CONSOLE.print("[bold]Docker + nginx setup:[/]");
        CONSOLE.print(&format!(
            "  1. Copy the config: [cyan]cp {} /etc/nginx/side-proxy.conf[/]",
            escape(&output.display().to_string())
        ));
        CONSOLE.print("  2. Add to nginx.conf http block: [cyan]include /etc/nginx/side-proxy.conf;[/]");
        CONSOLE.print("  3. Reload nginx: [cyan]nginx -s reload[/]");
        return Ok(());
    }

    if container {
        CONSOLE.print(&format!(
            "[green]Starting container-internal proxy for {} routes...[/]",
            routes.len()
        ));
        let rt = tokio::runtime::Runtime::new()?;
        rt.block_on(proxy::run_container_proxy(routes))?;
        return Ok(());
    }

    // Default: show parsed routes and generate nginx config
    CONSOLE.print(&format!(
        "[green]Parsed {} proxy route(s) from config[/]",
        routes.len()
    ));
    for route in &routes {
        let loc = route.location.as_deref().unwrap_or("/");
        CONSOLE.print(&format!(
            "  [cyan]{}[/] [green]->[/] [cyan]{}[/]  [yellow](location: {})[/]",
            escape(&route.listen),
            escape(&route.backend),
            escape(loc)
        ));
    }
    let nginx_out = if output.as_os_str().is_empty() {
        PathBuf::from("scripts/side-proxy.conf")
    } else {
        output
    };
    proxy::write_nginx_config(&routes, &nginx_out)?;
    CONSOLE.print(&format!(
        "[green]Nginx config written to {}[/]",
        escape(&nginx_out.display().to_string())
    ));
    CONSOLE.print("[bold]Docker + nginx setup:[/]");
    CONSOLE.print("  1. Copy the config: [cyan]cp scripts/side-proxy.conf /etc/nginx/side-proxy.conf[/]");
    CONSOLE.print("  2. Add to nginx.conf http block: [cyan]include /etc/nginx/side-proxy.conf;[/]");
    CONSOLE.print("  3. Reload nginx: [cyan]nginx -s reload[/]");
    CONSOLE.print("  4. For container-internal TCP proxy: [cyan]side proxy --container[/]");
    Ok(())
}