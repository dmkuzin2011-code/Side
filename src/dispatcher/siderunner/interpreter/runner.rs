use std::path::Path;
use std::process::Command;

use crate::dispatcher::CONSOLE;
use rich_rust::markup::escape;

use super::analyzer::analyze;
use super::eval::{CommandRunner, ErrorFrame, RunContext, RuntimeError, execute_with_context};
use super::modules::expand_with_plugins;
use super::parser::parse;
use crate::plugins;

struct ProcessRunner<'a> {
    dry_run: bool,
    write_on: bool,
    extra_args: &'a [String],
}

impl ProcessRunner<'_> {
    fn command_line(&self, name: &str, args: &[String]) -> (String, Vec<String>) {
        let mut args: Vec<String> = args.to_vec();
        args.extend(self.extra_args.iter().cloned());
        let cmdline = if args.is_empty() {
            name.to_string()
        } else {
            format!("{name} {}", args.join(" "))
        };
        (cmdline, args)
    }

    fn trace(&self, line: usize, markup: &str, cmdline: &str) {
        if self.write_on {
            CONSOLE.print(&format!(
                "[blue]\\[{}][/] [green]{markup}[/]{}",
                line,
                escape(cmdline)
            ));
        }
    }
}

impl CommandRunner for ProcessRunner<'_> {
    fn run(&mut self, line: usize, name: &str, args: &[String]) -> Result<i32, String> {
        let (cmdline, args) = self.command_line(name, args);

        if self.dry_run {
            CONSOLE.print(&format!(
                "[yellow]\\[DRY-RUN][/] [{}] {}",
                line,
                escape(&cmdline)
            ));
            return Ok(0);
        }

        self.trace(line, "$ ", &cmdline);

        let status = Command::new(super::stdlib::resolve_program(name))
            .args(&args)
            .status()
            .map_err(|e| format!("failed to start `{name}`: {e}"))?;
        Ok(status.code().unwrap_or(-1))
    }

    fn capture(
        &mut self,
        line: usize,
        name: &str,
        args: &[String],
    ) -> Result<(i32, String), String> {
        let (cmdline, args) = self.command_line(name, args);

        if self.dry_run {
            CONSOLE.print(&format!(
                "[yellow]\\[DRY-RUN][/] [{}] $({})",
                line,
                escape(&cmdline)
            ));
            return Ok((0, String::new()));
        }

        self.trace(line, "$(", &format!("{cmdline})"));

        let output = Command::new(super::stdlib::resolve_program(name))
            .args(&args)
            .output()
            .map_err(|e| format!("failed to start `{name}`: {e}"))?;
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        Ok((output.status.code().unwrap_or(-1), stdout))
    }
}

/// Parse and execute `.side` script source
pub fn run_script(
    source: &str,
    base_dir: Option<&Path>,
    script_name: Option<&str>,
    dry_run: bool,
    write_on: bool,
    extra_args: &[String],
    strict: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let plugin_sources = plugins::load_sources();
    let mut expanded = expand_with_plugins(source, base_dir, &plugin_sources)?;
    expanded.map.main_file = script_name.map(str::to_string);
    let program = parse(&expanded.source).map_err(|error| {
        let (file, line) = expanded.map.resolve(error.line);
        let mut scoped = RuntimeError::new(line, error.message);
        scoped.trace.push(ErrorFrame {
            function: "main".to_string(),
            line,
            file,
        });
        scoped
    })?;
    let warnings = analyze(&program);
    for warning in &warnings {
        let (file, line) = expanded.map.resolve(warning.line);
        let location = match file {
            Some(file) => format!("{file}:{line}"),
            None => format!("line {line}"),
        };
        CONSOLE.print(&format!(
            r"[yellow]\[WARN][/] {location}: {}",
            escape(&warning.to_string())
        ));
    }
    if strict && !warnings.is_empty() {
        return Err(format!(
            "analysis found {} safety warning(s); fix them or run without --strict",
            warnings.len()
        )
        .into());
    }
    let mut runner = ProcessRunner {
        dry_run,
        write_on,
        extra_args,
    };
    let context = RunContext {
        command: "run".to_string(),
        target: script_name.unwrap_or("").to_string(),
        project_dir: std::env::current_dir()
            .ok()
            .map(|dir| dir.display().to_string()),
    };
    execute_with_context(&program, &mut runner, extra_args, &expanded.map, Some(&context))?;
    Ok(())
}
