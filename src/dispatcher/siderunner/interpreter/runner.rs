use std::process::Command;

use crate::dispatcher::CONSOLE;
use rich_rust::markup::escape;

use super::eval::{CommandRunner, execute};
use super::parser::parse;

struct ProcessRunner<'a> {
    dry_run: bool,
    write_on: bool,
    extra_args: &'a [String],
}

impl CommandRunner for ProcessRunner<'_> {
    fn run(&mut self, line: usize, name: &str, args: &[String]) -> Result<(), String> {
        let mut args: Vec<String> = args.to_vec();
        args.extend(self.extra_args.iter().cloned());
        let cmdline = if args.is_empty() {
            name.to_string()
        } else {
            format!("{name} {}", args.join(" "))
        };

        if self.dry_run {
            CONSOLE.print(&format!(
                "[yellow]\\[DRY-RUN][/] [{}] {}",
                line,
                escape(&cmdline)
            ));
            return Ok(());
        }

        if self.write_on {
            CONSOLE.print(&format!(
                "[blue]\\[{}][/] [green]$ [/]{}",
                line,
                escape(&cmdline)
            ));
        }

        let status = Command::new(name)
            .args(&args)
            .status()
            .map_err(|e| format!("failed to start `{name}`: {e}"))?;

        if !status.success() {
            return Err(format!(
                "command `{cmdline}` exited with code {:?}",
                status.code()
            ));
        }
        Ok(())
    }
}

/// Parse and execute `.side` script source
pub fn run_script(
    source: &str,
    dry_run: bool,
    write_on: bool,
    extra_args: &[String],
) -> Result<(), Box<dyn std::error::Error>> {
    let program = parse(source)?;
    let mut runner = ProcessRunner {
        dry_run,
        write_on,
        extra_args,
    };
    execute(&program, &mut runner)?;
    Ok(())
}
