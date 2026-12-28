use super::*;

#[test]
fn main_function_runs_when_script_defines_it() {
    let calls = run_program(
        "fn main [] -> Result<> {
    echo \"inside-main\";
    return Ok(0);
}
",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo inside-main"]);
}

#[test]
fn main_returning_err_fails_the_script() {
    let err = run_program(
        "fn main [] -> Result<> {
    return Err(\"boom\");
}
",
    )
    .unwrap_err();
    assert!(err.contains("main returned Err(boom)"), "{err}");
    assert!(err.contains("at main"), "{err}");
}

#[test]
fn main_is_not_called_twice_when_invoked_explicitly() {
    let calls = run_program(
        "fn main [] -> Result<> {
    echo \"run\";
    return Ok(0);
}
set r = main();
",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo run"]);
}

#[test]
fn main_returning_plain_value_is_success() {
    let calls = run_program(
        "fn main [] {
    echo \"plain\";
}
",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo plain"]);
}

#[test]
fn script_without_main_keeps_top_level_behaviour() {
    let calls = run_program("echo top;\n").unwrap();
    assert_eq!(calls, vec!["echo top"]);
}

#[test]
fn main_receives_script_args() {
    let program = parse(
        "fn main [] -> Result<> {
    set first = $args[0];
    echo $first;
    return Ok(0);
}
",
    )
    .unwrap();
    let mut runner = MockRunner::default();
    execute_with_args(&program, &mut runner, &["hello".to_string()]).unwrap();
    assert_eq!(runner.calls, vec!["echo hello"]);
}
