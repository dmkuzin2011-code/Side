use std::process::Command;

use super::{CONSOLE, ensure_initialized};
use crate::config::AppConfig;
use rich_rust::markup::escape;

/// Run an external binary from the bin folder with its own functionality
pub fn run_external_bin(name: &str, args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    ensure_initialized()?;
    let path = AppConfig::resolve_bin_path(name);

    let args: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    let cmdline = if args.is_empty() {
        path.display().to_string()
    } else {
        format!("{} {}", path.display(), args.join(" "))
    };

    CONSOLE.print(&format!("[green]$ [/]{}", escape(&cmdline)));
    let status = Command::new(&path).args(&args).status()?;
    if !status.success() {
        return Err(format!("Binary `{cmdline}` exited with code {:?}", status.code()).into());
    }
    Ok(())
}
