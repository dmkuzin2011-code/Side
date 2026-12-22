use std::path::PathBuf;

use super::{CONSOLE, ensure_initialized};
use crate::config::AppConfig;
use crate::proxy;
use rich_rust::markup::escape;

/// Handle the `side proxy` command: load routes from scripts/proxy.toml, generate nginx config, or run container proxy
pub fn cmd_proxy(
    nginx: bool,
    output: PathBuf,
    container: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    if nginx && container {
        return Err("--nginx and --container cannot be used together".into());
    }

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
        print_nginx_instructions(&output);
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
    proxy::write_nginx_config(&routes, &output)?;
    print_nginx_instructions(&output);
    CONSOLE.print("  4. For container-internal TCP proxy: [cyan]side proxy --container[/]");
    Ok(())
}

fn print_nginx_instructions(output: &std::path::Path) {
    CONSOLE.print(&format!(
        "[green]Nginx config written to {}[/]",
        escape(&output.display().to_string())
    ));
    CONSOLE.print("[bold]Docker + nginx setup:[/]");
    CONSOLE.print(&format!(
        "  1. Copy [cyan]{}[/] to [cyan]/etc/nginx/side-proxy.conf[/]",
        escape(&output.display().to_string())
    ));
    CONSOLE
        .print("  2. Add to nginx.conf http block: [cyan]include /etc/nginx/side-proxy.conf;[/]");
    CONSOLE.print("  3. Reload nginx: [cyan]nginx -s reload[/]");
}
