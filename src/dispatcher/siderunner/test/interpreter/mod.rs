use super::super::interpreter::*;

mod analyzer;
mod automation;
mod entry;
mod errors;
mod eval;
mod format;
mod fstrings;
mod hooks;
mod packages;
mod stdlib;
mod structs;
mod syntax;
mod types;
mod workers;

#[derive(Default)]
struct MockRunner {
    calls: Vec<String>,
    status: i32,
    output: String,
}

impl CommandRunner for MockRunner {
    fn run(&mut self, _line: usize, name: &str, args: &[String]) -> Result<i32, String> {
        if args.is_empty() {
            self.calls.push(name.to_string());
        } else {
            self.calls.push(format!("{name} {}", args.join(" ")));
        }
        Ok(self.status)
    }

    fn capture(
        &mut self,
        _line: usize,
        name: &str,
        args: &[String],
    ) -> Result<(i32, String), String> {
        let cmdline = if args.is_empty() {
            name.to_string()
        } else {
            format!("{name} {}", args.join(" "))
        };
        self.calls.push(format!("$({cmdline})"));
        Ok((self.status, self.output.clone()))
    }
}

fn run_program(source: &str) -> Result<Vec<String>, String> {
    run_program_with(source, 0, "")
}

fn run_program_with(source: &str, status: i32, output: &str) -> Result<Vec<String>, String> {
    let program = parse(source).map_err(|e| e.to_string())?;
    let mut runner = MockRunner {
        status,
        output: output.to_string(),
        ..MockRunner::default()
    };
    execute(&program, &mut runner).map_err(|e| e.to_string())?;
    Ok(runner.calls)
}

fn words(source: &str) -> Vec<Word> {
    lex(source)
        .unwrap()
        .into_iter()
        .filter_map(|token| match token.kind {
            TokenKind::Word(word) => Some(word),
            _ => None,
        })
        .collect()
}

struct ChannelRunner {
    tx: std::sync::mpsc::Sender<String>,
}

impl CommandRunner for ChannelRunner {
    fn run(&mut self, _line: usize, name: &str, args: &[String]) -> Result<i32, String> {
        if name == "echo" {
            let _ = self.tx.send(args.join(" "));
        }
        Ok(0)
    }

    fn capture(
        &mut self,
        _line: usize,
        _name: &str,
        _args: &[String],
    ) -> Result<(i32, String), String> {
        Ok((0, String::new()))
    }
}
