use std::fs;

use super::interpreter::run_script;
use crate::config::CONFIG;

/// Run a .side script file through the interpreter
pub fn run_script_file(
    path: &str,
    dry_run: bool,
    extra_args: &[String],
) -> Result<(), Box<dyn std::error::Error>> {
    let content = fs::read_to_string(path)?;
    let write_on = CONFIG.lock().unwrap().settings.write_on;
    run_script(&content, dry_run, write_on, extra_args)
}
