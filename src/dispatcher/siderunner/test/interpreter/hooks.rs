use super::*;

fn run_context(target: &str) -> RunContext {
    RunContext {
        command: "run".into(),
        target: target.into(),
        project_dir: Some("/tmp/project".into()),
    }
}

#[test]
fn plugin_hooks_run_before_and_after() {
    let source = r#"
fn hook_before_run [ctx] {
    set target = $ctx["target"];
    set command = $ctx["command"];
    echo before: $command $target
}
fn hook_after_run [ctx] {
    set status = $ctx["status"];
    set error = $ctx["error"];
    if [ error.is_some() ] {
        echo after: $status error
    } else {
        echo after: $status ok
    }
}
echo body
"#;
    let program = parse(source).unwrap();
    let mut runner = MockRunner::default();
    let context = run_context("app.side");
    execute_with_context(
        &program,
        &mut runner,
        &[],
        &SourceMap::default(),
        Some(&context),
    )
    .unwrap();
    assert_eq!(
        runner.calls,
        vec!["echo before: run app.side", "echo body", "echo after: 0 ok"]
    );
}

#[test]
fn plugin_on_error_hook_runs_when_script_fails() {
    let source = r#"
fn hook_on_error [ctx] {
    set message = $ctx["error"];
    if [ message.is_some() ] {
        echo on_error: $message
    }
}
fn hook_after_run [ctx] {
    set status = $ctx["status"];
    echo after: $status
}
set x = explode();
"#;
    let program = parse(source).unwrap();
    let mut runner = MockRunner::default();
    let context = run_context("bad.side");
    let error = execute_with_context(
        &program,
        &mut runner,
        &[],
        &SourceMap::default(),
        Some(&context),
    )
    .unwrap_err();
    assert!(error.message.contains("unknown function `explode`"), "{error}");
    assert!(runner.calls[0].contains("on_error: Some("), "{:?}", runner.calls);
    assert_eq!(runner.calls[1], "echo after: 1");
}

#[test]
fn scripts_without_hooks_run_unchanged() {
    let program = parse("echo hi;\n").unwrap();
    let mut runner = MockRunner::default();
    let context = run_context("app.side");
    execute_with_context(
        &program,
        &mut runner,
        &[],
        &SourceMap::default(),
        Some(&context),
    )
    .unwrap();
    assert_eq!(runner.calls, vec!["echo hi"]);
}

#[test]
fn plugin_sources_are_prepended_and_mapped_to_their_file() {
    let plugin = PluginSource {
        name: "demo".into(),
        path: "plugins/demo/demo.side".into(),
        source: "fn demo_hello [who] {\n    return \"hi \" + $who;\n}\n".into(),
        base_dir: None,
    };
    let script = "set greeting = demo_hello(\"side\");\necho $greeting;\n";
    let expanded = expand_with_plugins(script, None, &[plugin]).unwrap();
    assert!(expanded.source.contains("fn demo_hello"));
    let (file, line) = expanded.map.resolve(1);
    assert_eq!(file.as_deref(), Some("plugins/demo/demo.side"));
    assert_eq!(line, 1);
    let (file, line) = expanded.map.resolve(4);
    assert_eq!(file, None);
    assert_eq!(line, 1);

    let program = parse(&expanded.source).unwrap();
    let mut runner = MockRunner::default();
    execute_with_context(
        &program,
        &mut runner,
        &[],
        &expanded.map,
        Some(&run_context("app.side")),
    )
    .unwrap();
    assert_eq!(runner.calls, vec!["echo hi side"]);
}
