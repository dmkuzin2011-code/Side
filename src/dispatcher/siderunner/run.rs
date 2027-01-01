use std::fs;
use std::path::Path;

use super::interpreter::run_script;
use crate::config::CONFIG;

/// Run a .side script file through the interpreter
pub fn run_script_file(
    path: &str,
    dry_run: bool,
    write_on: Option<bool>,
    extra_args: &[String],
    strict: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let content = fs::read_to_string(path)?;
    let write_on = write_on.unwrap_or_else(|| CONFIG.lock().unwrap().settings.write_on);
    let base_dir = Path::new(path)
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    run_script(
        &content,
        base_dir,
        Some(path),
        dry_run,
        write_on,
        extra_args,
        strict,
    )
}
