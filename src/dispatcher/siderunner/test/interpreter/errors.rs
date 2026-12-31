use super::*;

#[test]
fn runtime_error_trace_reports_function_and_caller() {
    let source = "fn inner [x] {
    return $x / 0;
}
fn outer [] {
    return inner(5);
}
set r = outer();
";
    let program = parse(source).unwrap();
    let mut runner = MockRunner::default();
    let err = execute(&program, &mut runner).unwrap_err();

    assert_eq!(err.line, 2);
    let functions: Vec<&str> = err.trace.iter().map(|f| f.function.as_str()).collect();
    assert_eq!(functions, vec!["inner", "outer", "main"]);
    assert_eq!(err.trace[0].line, 2);
    assert_eq!(err.trace[1].line, 5);
    assert_eq!(err.trace[2].line, 7);

    let text = err.to_string();
    assert!(text.contains("at inner (line 2)"), "{text}");
    assert!(text.contains("at outer (line 5)"), "{text}");
    assert!(text.contains("at main (line 7)"), "{text}");
}

#[test]
fn error_in_module_reports_module_file_and_line() {
    let dir = std::env::temp_dir().join(format!("side-errors-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".venv")).unwrap();
    std::fs::write(
        dir.join(".venv").join("helpers.side"),
        "fn explode [n] {\n    return $n[5];\n}\n",
    )
    .unwrap();

    let source = "#include super::helpers\nset x = explode([1, 2]);\n";
    let mut expanded = expand_includes(source, Some(&dir)).unwrap();
    expanded.map.main_file = Some("main.side".to_string());
    let program = parse(&expanded.source).unwrap();
    let mut runner = MockRunner::default();
    let err = execute_with_source(&program, &mut runner, &[], &expanded.map).unwrap_err();

    assert_eq!(err.trace[0].function, "explode");
    assert_eq!(err.trace[0].line, 2);
    assert!(
        err.trace[0]
            .file
            .as_deref()
            .is_some_and(|file| file.ends_with("helpers.side")),
        "{:?}",
        err.trace
    );
    assert_eq!(err.trace[1].function, "main");
    assert_eq!(err.trace[1].line, 2);
    assert_eq!(err.trace[1].file.as_deref(), Some("main.side"));

    let text = err.to_string();
    assert!(text.contains("helpers.side:2"), "{text}");
    assert!(text.contains("main.side:2"), "{text}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn serve_logs_handler_error_and_keeps_serving() {
    use std::io::{Read, Write};

    let program = parse(
        "fn handle [client] {
    set request = client.read_until(\"\\r\\n\\r\\n\");
    if [ request.is_some() ] {
        set parsed = http::parse_request(request.unwrap());
        set path = $parsed[\"path\"];
        if [ $path == \"/boom\" ] {
            set crash = 1 / 0;
        }
        set response = http::response(200, \"ok:\" + $path);
        client.write($response);
    }
    client.close();
}
set server = net::listen(\"127.0.0.1:0\");
set addr = server.local_addr();
echo $addr;
server.serve(\"handle\", 2);
server.close();
",
    )
    .unwrap();

    let (tx, rx) = std::sync::mpsc::channel();
    let handle = std::thread::spawn(move || {
        let mut runner = ChannelRunner { tx };
        execute(&program, &mut runner).map_err(|e| e.to_string())
    });

    let addr = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();

    let mut first = std::net::TcpStream::connect(&addr).unwrap();
    first
        .write_all(b"GET /boom HTTP/1.1\r\nHost: x\r\n\r\n")
        .unwrap();
    let mut first_response = String::new();
    first.read_to_string(&mut first_response).unwrap();
    assert!(
        first_response.is_empty(),
        "handler error should close the connection: {first_response}"
    );

    let mut second = std::net::TcpStream::connect(&addr).unwrap();
    second
        .write_all(b"GET /ok HTTP/1.1\r\nHost: x\r\n\r\n")
        .unwrap();
    let mut second_response = String::new();
    second.read_to_string(&mut second_response).unwrap();
    assert!(second_response.ends_with("ok:/ok"), "{second_response}");

    handle.join().unwrap().unwrap();
}

#[test]
fn auto_called_main_error_reports_file_and_single_main_frame() {
    let source = "fn main [] {\n    set x = 1;\n    return $x / 0;\n}\n";
    let mut expanded = expand_includes(source, None).unwrap();
    expanded.map.main_file = Some("main.side".to_string());
    let program = parse(&expanded.source).unwrap();
    let mut runner = MockRunner::default();
    let err = execute_with_source(&program, &mut runner, &[], &expanded.map).unwrap_err();
    let text = err.to_string();
    assert_eq!(err.trace.len(), 1, "{text}");
    assert_eq!(err.trace[0].function, "main");
    assert!(text.starts_with("main.side:3: "), "{text}");
    assert_eq!(text.matches("at main").count(), 1, "{text}");
}

#[test]
fn file_write_rejects_non_string_second_argument_with_hint() {
    let err = run_program(
        "set f = File(\"never-created.txt\", \"w\");\nset b = Buffer.alloc(4);\nf.write(\"time\", $b);\n",
    )
    .unwrap_err();
    assert!(
        err.contains("encoding string (UTF-8)") && err.contains("str(x)"),
        "{err}"
    );
}
