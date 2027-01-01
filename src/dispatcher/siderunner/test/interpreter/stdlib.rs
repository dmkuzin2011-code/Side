use super::*;

#[test]
fn std_includes_are_validated() {
    let expanded = expand_includes(
                "#include std::vector\n#include std::io::{File, Path}\n#include std::exception::{Result, Option}\necho hi;\n",
                None,
            )
            .unwrap();
    assert!(expanded.source.contains("echo hi"));
    let err = expand_includes("#include std::nope\n", None).unwrap_err();
    assert!(err.to_string().contains("unknown standard module"), "{err}");
}

#[test]
fn lines_starting_with_include_prefix_are_not_directives() {
    let expanded = expand_includes("#includes\n#included too\nset x = 1;\n", None).unwrap();
    assert!(expanded.source.contains("#includes\n"));
    assert!(expanded.source.contains("#included too"));
    assert!(expanded.source.contains("set x = 1;"));
}

#[test]
fn user_module_is_loaded_from_venv_folder() {
    let dir = std::env::temp_dir().join(format!("side-module-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".venv")).unwrap();
    std::fs::write(
        dir.join(".venv").join("math.side"),
        "fn double [n] { return $n * 2; }\n",
    )
    .unwrap();

    let source = "#include super::math\nset x = double(21);\necho $x;\n";
    let expanded = expand_includes(source, Some(&dir)).unwrap();
    let program = parse(&expanded.source).unwrap();
    let mut runner = MockRunner::default();
    execute(&program, &mut runner).unwrap();
    assert_eq!(runner.calls, vec!["echo 42"]);

    let err = expand_includes("#include super::missing\n", Some(&dir)).unwrap_err();
    assert!(
        err.to_string().contains("cannot read module `missing`"),
        "{err}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn package_submodules_are_resolved_by_module_path() {
    let dir = std::env::temp_dir().join(format!("side-submodule-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let package = dir.join(".venv").join("rose");
    std::fs::create_dir_all(&package).unwrap();
    std::fs::write(
        package.join("rose.side"),
        "#include super::rose::routes\nfn entry [] { return routes_value(); }\n",
    )
    .unwrap();
    std::fs::write(
        package.join("routes.side"),
        "#include super::util\nfn routes_value [] { return util_value() + 1; }\n",
    )
    .unwrap();
    std::fs::write(
        package.join("util.side"),
        "fn util_value [] { return 41; }\n",
    )
    .unwrap();

    let source = "#include super::rose\nset x = entry();\necho $x;\n";
    let expanded = expand_includes(source, Some(&dir)).unwrap();
    let program = parse(&expanded.source).unwrap();
    let mut runner = MockRunner::default();
    execute(&program, &mut runner).unwrap();
    assert_eq!(runner.calls, vec!["echo 42"]);

    let err = expand_includes("#include super::rose::missing\n", Some(&dir)).unwrap_err();
    assert!(
        err.to_string().contains("cannot read module `rose::missing`"),
        "{err}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn file_write_and_read_roundtrip() {
    let dir = std::env::temp_dir().join(format!("side-file-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("out.txt");
    let path_text = path.display().to_string().replace('\\', "/");

    let script = format!(
        "set f = File(\"{path_text}\", \"w\");
    f.write(\"Hello World\", \"UTF-8\");
    f.close();
    set g = File(\"{path_text}\", \"r\");
    set text = g.read();
    g.close();
    echo $text;
    "
    );
    let calls = run_program(&script).unwrap();
    assert_eq!(calls, vec!["echo Hello World"]);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "Hello World");

    let err = run_program(&format!(
        "set f = File(\"{path_text}\", \"w\");\nf.write(\"x\", \"utf-16\");\n"
    ))
    .unwrap_err();
    assert!(err.contains("unsupported encoding"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn regex_builtins() {
    let calls = run_program(
        "set a = regex_match(\"^side-[0-9]+$\", \"side-42\");
    echo $a;
    set b = regex_match(\"^side-[0-9]+$\", \"xside-42\");
    echo $b;
    set c = regex_find(\"[0-9]+\", \"v12.34\");
    set cv = c.unwrap();
    echo $cv;
    set all = regex_find_all(\"[0-9]+\", \"v12.34\");
    echo $all;
    set r = regex_replace(\"[0-9]+\", \"a1b22c\", \"#\");
    echo $r;
    ",
    )
    .unwrap();
    assert_eq!(
        calls,
        vec![
            "echo true",
            "echo false",
            "echo 12",
            "echo [12, 34]",
            "echo a#b#c"
        ]
    );

    let err = run_program("set x = regex_match(\"[a\", \"b\");\n").unwrap_err();
    assert!(err.contains("invalid regex"), "{err}");
}

#[test]
fn env_and_args_builtins() {
    let calls = run_program(
        "set missing = env(\"SIDE_DEFINITELY_UNSET_VAR_42\");
    if [ missing.is_none() ] { echo no-env; }
    set fallback = env_or(\"SIDE_DEFINITELY_UNSET_VAR_42\", \"default\");
    echo $fallback;
    set path = env(\"PATH\");
    if [ path.is_some() ] { echo has-path; }
    ",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo no-env", "echo default", "echo has-path"]);

    let program =
        parse("set n = len($args);\necho $n;\nfor [ set a in $args ] { echo $a; }\n").unwrap();
    let mut runner = MockRunner::default();
    execute_with_args(&program, &mut runner, &["one".into(), "two".into()]).unwrap();
    assert_eq!(runner.calls, vec!["echo 2", "echo one", "echo two"]);
}

#[test]
fn spawn_starts_a_process_and_waits_for_exit_code() {
    let script = if cfg!(windows) {
        "set p = spawn(\"cmd\", Vec[\"/C\", \"exit 5\"]);
    set code = p.wait();
    echo $code;
    "
    } else {
        "set p = spawn(\"sh\", Vec[\"-c\", \"exit 5\"]);
    set code = p.wait();
    echo $code;
    "
    };
    let calls = run_program(script).unwrap();
    assert_eq!(calls, vec!["echo 5"]);
}

#[test]
fn spawned_process_can_be_killed() {
    let script = if cfg!(windows) {
        "set p = spawn(\"cmd\", Vec[\"/C\", \"ping -n 30 127.0.0.1 > nul\"]);
    set pid = p.pid();
    set before = p.try_wait();
    p.kill();
    set after = p.wait();
    if [ $pid > 0 && before.is_none() && $after != 0 ] { echo killed; }
    "
    } else {
        "set p = spawn(\"sleep\", Vec[\"30\"]);
    set pid = p.pid();
    set before = p.try_wait();
    p.kill();
    set after = p.wait();
    if [ $pid > 0 && before.is_none() && $after != 0 ] { echo killed; }
    "
    };
    let calls = run_program(script).unwrap();
    assert_eq!(calls, vec!["echo killed"]);
}

fn spawn_test_server() -> std::net::SocketAddr {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            std::thread::spawn(move || {
                let mut buf = [0u8; 2048];
                let n = std::io::Read::read(&mut stream, &mut buf).unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = request.split_whitespace().nth(1).unwrap_or("/").to_string();
                let (status, body) = match path.as_str() {
                    "/hello" => ("200 OK", "hello side"),
                    "/slow" => {
                        std::thread::sleep(std::time::Duration::from_millis(300));
                        ("200 OK", "slow done")
                    }
                    _ => ("404 Not Found", "missing"),
                };
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = std::io::Write::write_all(&mut stream, response.as_bytes());
            });
        }
    });
    addr
}

#[test]
fn async_fetch_returns_results() {
    let addr = spawn_test_server();
    let script = format!(
        "set r = async::fetch(\"http://{addr}/hello\");
    if [ r.is_ok() ] {{ set body = r.unwrap(); echo $body; }} else {{ echo unexpected-error; }}
    set bad = async::fetch(\"http://{addr}/missing\");
    if [ bad.is_err() ] {{ echo status-error; }}
    set nope = async::fetch(\"https://example.com\");
    if [ nope.is_err() ] {{ echo scheme-error; }}
    "
    );
    let calls = run_program(&script).unwrap();
    assert_eq!(
        calls,
        vec!["echo hello side", "echo status-error", "echo scheme-error"]
    );
}

#[test]
fn async_fetch_all_runs_requests_concurrently() {
    let addr = spawn_test_server();
    let script = format!(
                "set urls = Vec[\"http://{addr}/slow\", \"http://{addr}/hello\", \"http://{addr}/slow\"];
    set results = async::fetch_all($urls);
    set parts = Vec[];
    for [ set r in $results ] {{
      if [ r.is_ok() ] {{ set body = r.unwrap(); parts.append(body); }} else {{ parts.append(\"err\"); }}
    }}
    echo $parts;
    "
            );
    let started = std::time::Instant::now();
    let calls = run_program(&script).unwrap();
    let elapsed = started.elapsed();
    assert_eq!(calls, vec!["echo [slow done, hello side, slow done]"]);
    assert!(
        elapsed < std::time::Duration::from_millis(550),
        "requests look sequential: {elapsed:?}"
    );
}

#[test]
fn tcp_listener_accepts_connections() {
    use std::io::{Read, Write};

    let program = parse(
        "set server = net::listen(\"127.0.0.1:0\");
set addr = server.local_addr();
echo $addr;
set client = server.accept();
set request = client.read();
set reply = \"pong:\" + $request;
client.write($reply);
client.close();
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
    let mut stream = std::net::TcpStream::connect(&addr).unwrap();
    stream.write_all(b"ping").unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    assert_eq!(response, "pong:ping");

    handle.join().unwrap().unwrap();
}

#[test]
fn tcp_connection_reads_request_split_across_packets() {
    use std::io::{Read, Write};

    let program = parse(
        "set server = net::listen(\"127.0.0.1:0\");
set addr = server.local_addr();
echo $addr;
set client = server.accept();
client.set_timeout(5000);
set request = client.read_until(\"\r\n\r\n\");
if [ request.is_some() ] {
    set request_text = request.unwrap();
    echo $request_text;
}
set line = client.read_line();
if [ line.is_some() ] {
    set line_text = line.unwrap();
    echo \"line:\" $line_text;
}
client.write(\"done\");
client.close();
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
    let mut stream = std::net::TcpStream::connect(&addr).unwrap();
    stream.write_all(b"GET / HTTP/1.1\r\nHost: x\r\n").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(50));
    stream.write_all(b"\r\nbody\r\nsecond").unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    assert_eq!(response, "done");

    let request = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    assert_eq!(request, "GET / HTTP/1.1\r\nHost: x\r\n\r\n");
    let line = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    assert_eq!(line, "line: body");

    handle.join().unwrap().unwrap();
}

#[test]
fn tcp_listener_accept_timeout_returns_none_without_clients() {
    let calls = run_program(
        "set server = net::listen(\"127.0.0.1:0\");
set client = server.accept_timeout(50);
if [ client.is_none() ] { echo idle; }
server.close();
",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo idle"]);
}

#[test]
fn tcp_connection_read_times_out_when_client_is_silent() {
    let program = parse(
        "set server = net::listen(\"127.0.0.1:0\");
set addr = server.local_addr();
echo $addr;
set client = server.accept();
client.set_timeout(50);
set line = client.read_line();
",
    )
    .unwrap();

    let (tx, rx) = std::sync::mpsc::channel();
    let handle = std::thread::spawn(move || {
        let mut runner = ChannelRunner { tx };
        execute(&program, &mut runner).map_err(|e| e.to_string())
    });

    let addr = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    let stream = std::net::TcpStream::connect(&addr).unwrap();
    let error = handle.join().unwrap().unwrap_err();
    drop(stream);
    assert!(error.contains("timed out"), "unexpected error: {error}");
}

#[test]
fn net_connect_reads_response_until_eof() {
    use std::io::{Read, Write};

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0u8; 4];
        stream.read_exact(&mut request).unwrap();
        assert_eq!(&request, b"ping");
        stream.write_all(b"pong").unwrap();
    });

    let calls = run_program(&format!(
        "set conn = net::connect(\"{addr}\");
conn.write(\"ping\");
set reply = conn.read_to_end();
echo $reply;
conn.close();
"
    ))
    .unwrap();
    assert_eq!(calls, vec!["echo pong"]);

    server.join().unwrap();
}

/// Builds a tiny cdylib crate with cargo and returns the path to the library
fn build_native_fixture(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("side-native-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        r#"[package]
name = "side_fixture"
version = "0.1.0"
edition = "2021"

[lib]
crate-type = ["cdylib"]
"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("src").join("lib.rs"),
        r#"
#[no_mangle]
pub extern "C" fn add(a: i64, b: i64) -> i64 {
    a + b
}

#[no_mangle]
pub extern "C" fn half(x: f64) -> f64 {
    x / 2.0
}

#[no_mangle]
pub extern "C" fn greet(name: *const std::os::raw::c_char) -> *const std::os::raw::c_char {
    name
}

#[no_mangle]
pub extern "C" fn add32(a: i32, b: i32) -> i32 {
    a + b
}

#[no_mangle]
pub extern "C" fn sub_u8(a: u8, b: u8) -> u8 {
    a.wrapping_sub(b)
}

#[no_mangle]
pub extern "C" fn addf32(a: f32, b: f32) -> f32 {
    a + b
}

#[no_mangle]
pub extern "C" fn is_even(a: i32) -> bool {
    a % 2 == 0
}

#[no_mangle]
pub extern "C" fn touch(a: i32) {
    let _ = a;
}

#[no_mangle]
pub extern "C" fn scale(x: f64, factor: i64) -> f64 {
    x * factor as f64
}

#[no_mangle]
pub extern "C" fn mix(a: i32, b: f64, c: i32, d: f64) -> f64 {
    a as f64 + b + c as f64 + d
}

#[no_mangle]
pub extern "C" fn fill_buffer(buf: *mut i32, count: i32) -> i64 {
    let slice = unsafe { std::slice::from_raw_parts_mut(buf, count as usize) };
    let mut sum = 0i64;
    for (index, slot) in slice.iter_mut().enumerate() {
        *slot = (index as i32 + 1) * 10;
        sum += *slot as i64;
    }
    sum
}

#[no_mangle]
pub extern "C" fn sum_bytes(buf: *const u8, len: i32) -> i64 {
    let slice = unsafe { std::slice::from_raw_parts(buf, len as usize) };
    slice.iter().map(|byte| *byte as i64).sum()
}

#[no_mangle]
pub extern "C" fn c_string_len(buf: *const std::os::raw::c_char) -> i64 {
    if buf.is_null() {
        return -1;
    }
    let mut len = 0i64;
    unsafe {
        while *buf.offset(len as isize) != 0 {
            len += 1;
        }
    }
    len
}

#[no_mangle]
pub extern "C" fn sum10(
    a: i64,
    b: i64,
    c: i64,
    d: i64,
    e: i64,
    f: i64,
    g: i64,
    h: i64,
    i: i64,
    j: i64,
) -> i64 {
    a + b + c + d + e + f + g + h + i + j
}

#[no_mangle]
pub extern "C" fn counter_next(step: i32) -> i32 {
    use std::sync::atomic::{AtomicI32, Ordering};
    static COUNTER: AtomicI32 = AtomicI32::new(0);
    COUNTER.fetch_add(step, Ordering::SeqCst) + step
}
"#,
    )
    .unwrap();

    let status = std::process::Command::new("cargo")
        .arg("build")
        .arg("--offline")
        .arg("--quiet")
        .arg("--manifest-path")
        .arg(dir.join("Cargo.toml"))
        .status()
        .expect("failed to run cargo to build the native fixture");
    assert!(status.success(), "native fixture build failed");

    let name = if cfg!(target_os = "windows") {
        "side_fixture.dll"
    } else if cfg!(target_os = "macos") {
        "libside_fixture.dylib"
    } else {
        "libside_fixture.so"
    };
    dir.join("target").join("debug").join(name)
}

#[test]
fn native_library_calls_exported_functions() {
    let library_path = build_native_fixture("calls");
    let path = library_path.to_string_lossy().replace('\\', "/");

    let calls = run_program(&format!(
        "set lib = native::load(\"{path}\");
if [ lib.has(\"add\") ] {{ echo has-add; }}
if [ ! lib.has(\"missing\") ] {{ echo no-missing; }}
set sum = lib.call(\"add\", 2, 3);
echo $sum;
set half = lib.call_float(\"half\", 8.0);
echo $half;
set greeting = lib.call_text(\"greet\", \"hi side\");
echo $greeting;
lib.close();
"
    ))
    .unwrap();
    assert_eq!(
        calls,
        vec![
            "echo has-add",
            "echo no-missing",
            "echo 5",
            "echo 4.0",
            "echo hi side"
        ]
    );

    let _ = std::fs::remove_file(&library_path);
}

#[test]
fn native_library_reports_missing_file() {
    let err = run_program(
        "set lib = native::load(\"definitely/not/here.dll\");

",
    )
    .unwrap_err();
    assert!(err.contains("failed to load library"), "{err}");
}

#[test]
fn http_helpers_parse_request_and_build_response() {
    let calls = run_program(
        "set raw = \"POST /api/items?x=1 HTTP/1.1\r\nHost: example.com\r\nX-Test: abc\r\n\r\nbody\";
set req = http::parse_request($raw);
set method = $req[\"method\"];
set path = $req[\"path\"];
echo $method $path;
set headers = $req[\"headers\"];
set token = $headers[\"x-test\"];
echo $token;
set body = $req[\"body\"];
echo $body;
set resp = http::response(200, \"hi\");
echo $resp;
",
    )
    .unwrap();
    assert_eq!(calls[0], "echo POST /api/items?x=1");
    assert_eq!(calls[1], "echo abc");
    assert_eq!(calls[2], "echo body");
    assert!(calls[3].contains("HTTP/1.1 200 OK\r\n"));
    assert!(calls[3].contains("Content-Length: 2"));
    assert!(calls[3].ends_with("\r\n\r\nhi"));
}

#[test]
fn server_serve_dispatches_connections_to_handler() {
    use std::io::{Read, Write};

    let program = parse(
        "fn handle [client] {
    set request = client.read_until(\"\r\n\r\n\");
    if [ request.is_some() ] {
        set parsed = http::parse_request(request.unwrap());
        set path = $parsed[\"path\"];
        set response = http::response(200, \"path:\" + $path);
        client.write($response);
    }
    client.close();
}
set server = net::listen(\"127.0.0.1:0\");
set addr = server.local_addr();
echo $addr;
server.serve(\"handle\", 1);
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
    let mut stream = std::net::TcpStream::connect(&addr).unwrap();
    stream
        .write_all(b"GET /ping HTTP/1.1\r\nHost: x\r\n\r\n")
        .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
    assert!(response.ends_with("path:/ping"), "{response}");

    handle.join().unwrap().unwrap();
}

#[test]
fn http_request_round_trips_against_a_server() {
    use std::io::{Read, Write};

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = Vec::new();
        let mut chunk = [0u8; 512];
        loop {
            let read = stream.read(&mut chunk).unwrap();
            request.extend_from_slice(&chunk[..read]);
            if request.windows(4).any(|w| w == b"\r\n\r\n") || read == 0 {
                break;
            }
        }
        stream
            .write_all(b"HTTP/1.1 201 Created\r\nContent-Type: text/plain\r\nContent-Length: 7\r\nConnection: close\r\n\r\ncreated")
            .unwrap();
    });

    let calls = run_program(&format!(
        "set resp = http::request(\"POST\", \"http://{addr}/submit\", (\"X-Token\": \"abc\"), \"payload\");
if [ resp.is_ok() ] {{
    set r = resp.unwrap();
    set status = $r[\"status\"];
    set body = $r[\"body\"];
    echo $status $body;
    set headers = $r[\"headers\"];
    set content_type = $headers[\"content-type\"];
    echo $content_type;
}}
"
    ))
    .unwrap();
    assert_eq!(calls, vec!["echo 201 created", "echo text/plain"]);

    server.join().unwrap();
}

#[test]
fn native_library_calls_typed_symbols() {
    let library_path = build_native_fixture("typed");
    let path = library_path.to_string_lossy().replace('\\', "/");

    let calls = run_program(&format!(
        "set lib = native::load(\"{path}\");
set s32 = lib.call_i32(\"add32\", 2, 3);
set t32 = typeof($s32);
echo $s32 $t32;
set wrapped = lib.call_u8(\"sub_u8\", 1, 2);
echo $wrapped;
set ft = lib.call_f32(\"addf32\", 1.5, 0.25);
echo $ft;
set even = lib.call_bool(\"is_even\", 4);
echo $even;
lib.call_void(\"touch\", 7);
lib.close();
"
    ))
    .unwrap();
    assert_eq!(
        calls,
        vec!["echo 5 int32", "echo 255", "echo 1.75", "echo true"]
    );

    let _ = std::fs::remove_file(&library_path);
}

#[test]
fn typed_extern_calls_library_functions() {
    let library_path = build_native_fixture("extern");
    let path = library_path.to_string_lossy().replace('\\', "/");

    let calls = run_program(&format!(
        "extern \"{path}\" as fixture {{
    fn add(a: int64, b: int64) -> int64;
    fn half(x: float64) -> float64;
    fn addf32(a: float32, b: float32) -> float32;
    fn add32(a: int32, b: int32) -> int32;
    fn sub_u8(a: uint8, b: uint8) -> uint8;
    fn is_even(a: int32) -> bool;
    fn greet(name: string) -> string;
    fn touch(a: int32);
    fn scale(x: float64, factor: int64) -> float64;
    fn mix(a: int32, b: float64, c: int32, d: float64) -> float64;
}}
set sum = fixture::add(2, 3);
echo $sum;
set h = fixture::half(8.0);
echo $h;
set f = fixture::addf32(1.5, 0.25);
echo $f;
set s32 = fixture::add32(2, 3);
set t32 = typeof($s32);
echo $s32 $t32;
set wrapped = fixture::sub_u8(1, 2);
echo $wrapped;
set even = fixture::is_even(4);
echo $even;
set odd = fixture::is_even(3);
echo $odd;
set greeting = fixture::greet(\"hi side\");
echo $greeting;
fixture::touch(7);
set scaled = fixture::scale(2.5, 4);
echo $scaled;
set mixed = fixture::mix(1, 0.5, 2, 0.25);
echo $mixed;
"
    ))
    .unwrap();
    assert_eq!(
        calls,
        vec![
            "echo 5",
            "echo 4.0",
            "echo 1.75",
            "echo 5 int32",
            "echo 255",
            "echo true",
            "echo false",
            "echo hi side",
            "echo 10.0",
            "echo 3.75"
        ]
    );

    let _ = std::fs::remove_file(&library_path);
}

#[test]
fn typed_extern_uses_file_stem_as_default_namespace() {
    let library_path = build_native_fixture("namespace");
    let path = library_path.to_string_lossy().replace('\\', "/");
    let namespace = library_path
        .file_stem()
        .expect("fixture library has a file stem")
        .to_string_lossy()
        .to_string();

    let calls = run_program(&format!(
        "extern \"{path}\" {{
    fn add(a: int64, b: int64) -> int64;
}}
set sum = {namespace}::add(4, 5);
echo $sum;
"
    ))
    .unwrap();
    assert_eq!(calls, vec!["echo 9"]);

    let _ = std::fs::remove_file(&library_path);
}

#[test]
fn typed_extern_supports_wide_integer_calls() {
    let library_path = build_native_fixture("wide");
    let path = library_path.to_string_lossy().replace('\\', "/");

    let calls = run_program(&format!(
        "extern \"{path}\" as fixture {{
    fn sum10(a: int64, b: int64, c: int64, d: int64, e: int64, f: int64, g: int64, h: int64, i: int64, j: int64) -> int64;
}}
set sum = fixture::sum10(1, 2, 3, 4, 5, 6, 7, 8, 9, 10);
echo $sum;
"
    ))
    .unwrap();
    assert_eq!(calls, vec!["echo 55"]);

    let err = run_program(&format!(
        "extern \"{path}\" as fixture {{
    fn mix(a: int32, b: float64, c: int32, d: float64, e: int32, f: float64, g: int32, h: float64, i: int32) -> float64;
}}
set value = fixture::mix(1, 0.5, 2, 0.5, 3, 0.5, 4, 0.5, 5);
"
    ))
    .unwrap_err();
    assert!(
        err.contains("at most 8 arguments are supported, got 9"),
        "{err}"
    );

    let _ = std::fs::remove_file(&library_path);
}

#[test]
fn typed_extern_reports_bad_calls_and_missing_libraries() {
    let library_path = build_native_fixture("errors");
    let path = library_path.to_string_lossy().replace('\\', "/");

    let header = format!(
        "extern \"{path}\" as fixture {{
    fn add(a: int64, b: int64) -> int64;
    fn missing_symbol() -> int64;
}}
"
    );

    let err = run_program(&format!(
        "{header}set sum = fixture::add(1);\n"
    ))
    .unwrap_err();
    assert!(err.contains("`add` expects 2 argument(s), got 1"), "{err}");

    let err = run_program(&format!(
        "{header}set sum = fixture::add(\"x\", 2);\n"
    ))
    .unwrap_err();
    assert!(
        err.contains("argument 1 (`a`) expects int64, got string"),
        "{err}"
    );

    let err = run_program(&format!(
        "{header}set sum = fixture::missing_symbol();\n"
    ))
    .unwrap_err();
    assert!(err.contains("symbol `missing_symbol` not found"), "{err}");

    let err = run_program(
        "extern \"definitely_not_a_real_library\" {
    fn x() -> int64;
}
",
    )
    .unwrap_err();
    assert!(err.contains("failed to load library"), "{err}");

    let err = parse("extern \"x\" {\n    fn a(x: weird) -> int64;\n}\n").unwrap_err();
    assert!(err.to_string().contains("unknown extern type `weird`"), "{err}");

    let err = parse("extern \"x\" {\n    fn a(x: void);\n}\n").unwrap_err();
    assert!(
        err.to_string().contains("`void` is not a valid parameter type"),
        "{err}"
    );

    let err = parse("extern \"x\" {\n    fn a() -> Buffer;\n}\n").unwrap_err();
    assert!(
        err.to_string().contains("`Buffer` cannot be returned"),
        "{err}"
    );

    let _ = std::fs::remove_file(&library_path);
}

#[test]
fn buffer_reads_and_writes_memory() {
    let calls = run_program(
        "set buf = Buffer.alloc(40);
set size = buf.size();
set kind = typeof($buf);
echo $size $kind;
buf.write_i8(0, -5);
buf.write_u8(1, 250);
buf.write_i16(2, -1234);
buf.write_u16(4, 65000);
buf.write_i32(6, -100000);
buf.write_u32(10, 4000000000);
buf.write_i64(14, -9000000000);
buf.write_f32(22, 1.5);
buf.write_f64(26, 2.25);
set a = buf.read_i8(0);
set b = buf.read_u8(1);
set c = buf.read_i16(2);
set d = buf.read_u16(4);
set e = buf.read_i32(6);
set f = buf.read_u32(10);
set g = buf.read_i64(14);
set h = buf.read_f32(22);
set i = buf.read_f64(26);
echo $a $b $c $d;
echo $e $f $g;
echo $h $i;
set text_buf = Buffer.alloc(16);
set written = text_buf.write_str(0, \"side\");
set read = text_buf.read_str(0);
echo $written $read;
set bytes = text_buf.read_bytes(0, 5);
echo $bytes;
set copy = Buffer.alloc(8);
copy.write_bytes(0, [65, 66, 67]);
set cstr = copy.read_str(0);
echo $cstr;
set from_str = Buffer.from(\"abc\");
set fs = from_str.size();
echo $fs;
set from_list = Buffer.from([1, 2, 3, 4]);
set fl = from_list.read_u8(3);
echo $fl;
set full = Buffer.from(\"hi\");
set text = full.to_str();
echo $text;
set ptr = buf.ptr();
set positive = $ptr > 0;
echo $positive;
"
    )
    .unwrap();
    assert_eq!(
        calls,
        vec![
            "echo 40 buffer",
            "echo -5 250 -1234 65000",
            "echo -100000 4000000000 -9000000000",
            "echo 1.5 2.25",
            "echo 4 side",
            "echo [115, 105, 100, 101, 0]",
            "echo ABC",
            "echo 3",
            "echo 4",
            "echo hi",
            "echo true"
        ]
    );
}

#[test]
fn buffer_reports_bounds_and_freed_errors() {
    let err = run_program("set b = Buffer.alloc(4);\nset x = b.read_i32(2);\n").unwrap_err();
    assert!(err.contains("out of bounds for buffer of 4 bytes"), "{err}");

    let err = run_program("set b = Buffer.alloc(4);\nset x = b.read_i32(-1);\n").unwrap_err();
    assert!(err.contains("offset must not be negative"), "{err}");

    let err = run_program("set b = Buffer.alloc(4);\nb.write_i32(2, 1);\n").unwrap_err();
    assert!(err.contains("out of bounds for buffer of 4 bytes"), "{err}");

    let err = run_program("set b = Buffer.alloc(8);\nb.free();\nset x = b.size();\n").unwrap_err();
    assert!(err.contains("buffer is freed"), "{err}");

    let err = run_program("set b = Buffer.from([256]);\n").unwrap_err();
    assert!(err.contains("byte value 256 is out of range 0..255"), "{err}");

    let err = run_program("set b = Buffer.nope();\n").unwrap_err();
    assert!(err.contains("unknown Buffer method `nope`"), "{err}");
}

#[test]
fn buffer_is_passed_to_extern_functions() {
    let library_path = build_native_fixture("buffer");
    let path = library_path.to_string_lossy().replace('\\', "/");

    let calls = run_program(&format!(
        "extern \"{path}\" as fixture {{
    fn fill_buffer(buf: Buffer, count: int32) -> int64;
    fn sum_bytes(buf: ptr, len: int32) -> int64;
    fn c_string_len(buf: Buffer) -> int64;
    fn counter_next(step: int32) -> int32;
}}
set buf = Buffer.alloc(16);
set total = fixture::fill_buffer(buf, 4);
echo $total;
set first = buf.read_i32(0);
set fourth = buf.read_i32(12);
echo $first $fourth;
set text = Buffer.alloc(16);
text.write_str(0, \"hello\");
set len = fixture::c_string_len(text);
echo $len;
set raw = Buffer.from([1, 2, 3, 4]);
set sum = fixture::sum_bytes(raw.ptr(), 4);
echo $sum;
set n1 = fixture::counter_next(2);
set n2 = fixture::counter_next(3);
echo $n1 $n2;
buf.free();
set freed_ok = false;
"
    ))
    .unwrap();
    assert_eq!(
        calls,
        vec!["echo 100", "echo 10 40", "echo 5", "echo 10", "echo 2 5"]
    );

    let err = run_program(&format!(
        "extern \"{path}\" as fixture {{
    fn c_string_len(buf: Buffer) -> int64;
}}
set buf = Buffer.alloc(8);
buf.free();
set len = fixture::c_string_len(buf);
"
    ))
    .unwrap_err();
    assert!(err.contains("buffer is freed"), "{err}");

    let _ = std::fs::remove_file(&library_path);
}

#[test]
fn http_read_request_reads_body_by_content_length() {
    use std::io::{Read, Write};

    let program = parse(
        "fn handle [client] {
    set req = http::read_request($client);
    if [ req.is_some() ] {
        set r = req.unwrap();
        set body = $r[\"body\"];
        set method = $r[\"method\"];
        echo $method $body;
        client.write(http::response(200, \"got:\" + $body));
    }
    client.close();
}
set server = net::listen(\"127.0.0.1:0\");
set addr = server.local_addr();
echo $addr;
server.serve(\"handle\", 1);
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
    let mut stream = std::net::TcpStream::connect(&addr).unwrap();
    stream
        .write_all(b"POST /submit HTTP/1.1\r\nHost: x\r\nContent-Length: 11\r\n\r\n")
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(30));
    stream.write_all(b"hello world").unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    assert!(response.ends_with("got:hello world"), "{response}");

    let logged = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    assert_eq!(logged, "POST hello world");
    handle.join().unwrap().unwrap();
}

#[test]
fn connection_try_read_returns_none_until_data_arrives() {
    use std::io::Write;

    let program = parse(
        "set server = net::listen(\"127.0.0.1:0\");
set addr = server.local_addr();
echo $addr;
set client = server.accept();
set done = false;
set text = \"\";
while [ ! $done ] {
    set chunk = client.try_read();
    if [ chunk.is_some() ] {
        set part = chunk.unwrap();
        if [ len($part) > 0 ] {
            set text = $text + $part;
            set done = true;
        }
    }
}
echo $text;
client.close();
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
    let mut stream = std::net::TcpStream::connect(&addr).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(120));
    stream.write_all(b"late").unwrap();

    let received = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    assert_eq!(received, "late");
    drop(stream);
    handle.join().unwrap().unwrap();
}

#[test]
fn http_request_times_out_when_server_is_silent() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(600));
        drop(stream);
    });

    let started = std::time::Instant::now();
    let calls = run_program(&format!(
        "set r = http::request(\"GET\", \"http://{addr}/\", None, None, 100);
if [ r.is_err() ] {{ echo timed-out; }}
"
    ))
    .unwrap();
    assert_eq!(calls, vec!["echo timed-out"]);
    assert!(
        started.elapsed() < std::time::Duration::from_millis(500),
        "timeout did not fire: {:?}",
        started.elapsed()
    );

    server.join().unwrap();
}
