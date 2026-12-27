//! Interpreter benchmarks: `cargo bench [-- <filter>]`.
//!
//! Uses a plain `harness = false` runner so the suite needs no extra crates.

use std::time::{Duration, Instant};

use side::dispatcher::siderunner::interpreter::{CommandRunner, execute, parse};

struct NoopRunner;

impl CommandRunner for NoopRunner {
    fn run(&mut self, _line: usize, _name: &str, _args: &[String]) -> Result<i32, String> {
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

struct Report {
    filter: Option<String>,
}

impl Report {
    fn selected(&self, name: &str) -> bool {
        match &self.filter {
            None => true,
            Some(filter) => name.contains(filter.as_str()),
        }
    }

    fn print_header(&self) {
        println!(
            "{:<24} {:>8} {:>12} {:>12}",
            "benchmark", "iters", "total ms", "us/iter"
        );
        println!("{}", "-".repeat(60));
    }

    fn row(&self, name: &str, iterations: u32, total: Duration) {
        let micros = total.as_secs_f64() * 1e6 / f64::from(iterations);
        println!(
            "{:<24} {:>8} {:>12.2} {:>12.2}",
            name,
            iterations,
            total.as_secs_f64() * 1e3,
            micros
        );
    }

    /// Runs a script `iterations` times on a fresh interpreter each time
    fn run_script(&self, name: &str, source: &str, iterations: u32) {
        if !self.selected(name) {
            return;
        }
        let program = parse(source).unwrap_or_else(|error| panic!("{name}: {error}"));
        let mut runner = NoopRunner;
        for _ in 0..2 {
            execute(&program, &mut runner).unwrap_or_else(|error| panic!("{name}: {error}"));
        }
        let start = Instant::now();
        for _ in 0..iterations {
            execute(&program, &mut runner).unwrap_or_else(|error| panic!("{name}: {error}"));
        }
        self.row(name, iterations, start.elapsed());
    }

    /// Measures only parsing of a source text
    fn run_parse(&self, name: &str, source: &str, iterations: u32) {
        if !self.selected(name) {
            return;
        }
        parse(source).unwrap_or_else(|error| panic!("{name}: {error}"));
        let start = Instant::now();
        for _ in 0..iterations {
            parse(source).unwrap_or_else(|error| panic!("{name}: {error}"));
        }
        self.row(name, iterations, start.elapsed());
    }
}

fn main() {
    let report = Report {
        filter: std::env::args().skip(1).find(|arg| !arg.starts_with('-')),
    };
    report.print_header();

    report.run_script(
        "arith_loop_50k",
        "set i = 0;
while [ $i < 50000 ] {
    set i = $i + 1;
}
",
        20,
    );

    report.run_script(
        "fib_20",
        "fn fib [n] {
    if [ $n < 2 ] { return $n; }
    return fib($n - 1) + fib($n - 2);
}
set result = fib(20);
",
        20,
    );

    report.run_script(
        "fn_call_10k",
        "fn bump [x] {
    return $x + 1;
}
set value = 0;
for [ set i in 10000 ] {
    set value = bump($value);
}
",
        10,
    );

    report.run_script(
        "vec_push_5k",
        "set items = Vec[];
for [ set i in 5000 ] {
    items.append($i);
}
",
        20,
    );

    report.run_script(
        "dict_set_2k",
        "set table = ();
for [ set i in 2000 ] {
    set key = \"k$i\";
    set table[$key] = $i;
}
",
        20,
    );

    report.run_script(
        "string_build_2k",
        "set text = \"\";
for [ set i in 2000 ] {
    set text = $text + \"x\";
}
",
        20,
    );

    report.run_script(
        "typed_int_arith_50k",
        "set total = int32(0);
set i = 0;
while [ $i < 50000 ] {
    set total = $total + int32(1);
    set i = $i + 1;
}
",
        10,
    );

    let mut parse_source = String::new();
    for index in 0..1000 {
        parse_source.push_str(&format!("set value{index} = {index} + 2 * 3;\n"));
    }
    report.run_parse("parse_1k_stmts", &parse_source, 2000);

    let mut big_source = String::new();
    for index in 0..10000 {
        big_source.push_str(&format!("set value{index} = {index} + 2 * 3;\n"));
    }
    report.run_parse("parse_10k_stmts", &big_source, 200);
}
