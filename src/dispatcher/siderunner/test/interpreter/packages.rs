use super::*;

use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

fn copy_dir(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn install_package(dir: &std::path::Path, name: &str) {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("packages")
        .join(name);
    let target = dir.join(".venv").join(name);
    copy_dir(&source, &target);
}

fn run_package_program(package: &str, script: &str) -> Vec<String> {
    let dir = std::env::temp_dir().join(format!(
        "side-package-{package}-test-{}-{}",
        std::process::id(),
        NEXT_DIR.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(dir.join(".venv")).unwrap();
    install_package(&dir, package);

    let source = format!("#include super::{package}\n{script}");
    let expanded = expand_includes(&source, Some(&dir)).unwrap();
    let program = parse(&expanded.source).unwrap();
    let mut runner = MockRunner::default();
    execute(&program, &mut runner).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    runner.calls
}

#[test]
fn json_package_parses_and_stringifies() {
    let script = r#"
set value = json_parse("{\"name\": \"side\", \"nested\": {\"ok\": false}, \"tags\": [1, 2.5, true, null]}");
if [ value.is_err() ] {
    set message = "parse error: " + value.err().unwrap_or("parse error");
    echo $message;
    exit;
}
set data = value.unwrap();
set name = $data["name"];
echo $name;
set tags = $data["tags"];
set second = $tags[1];
echo $second;
set third = $tags[2];
echo $third;
set nested = $data["nested"];
set ok = $nested["ok"];
echo $ok;
set text = json_stringify($data);
echo $text;
set again = json_parse($text);
set roundtrip = json_stringify(again.unwrap());
echo $roundtrip;
set bad = json_parse("{oops}");
set bad_err = $bad.is_err();
echo $bad_err;
set trailing = json_parse("1 2");
set trailing_err = $trailing.is_err();
echo $trailing_err;
"#;
    let calls = run_package_program("json", script);
    assert_eq!(
        calls,
        vec![
            "echo side",
            "echo 2.5",
            "echo true",
            "echo false",
            "echo {\"name\": \"side\", \"nested\": {\"ok\": false}, \"tags\": [1, 2.5, true, null]}",
            "echo {\"name\": \"side\", \"nested\": {\"ok\": false}, \"tags\": [1, 2.5, true, null]}",
            "echo true",
            "echo true",
        ]
    );
}

#[test]
fn json_package_handles_escapes_and_empty_containers() {
    let script = r#"
set value = json_parse("{\"text\": \"line\\nquote\\\"slash\\\\tab\\t\", \"empty_list\": [], \"empty_map\": {}, \"unicode\": \"\\u0041\"}");
if [ value.is_err() ] {
    set message = "parse error: " + value.err().unwrap_or("parse error");
    echo $message;
    exit;
}
set data = value.unwrap();
set text_value = $data["text"];
echo $text_value;
set unicode = $data["unicode"];
echo $unicode;
set list = $data["empty_list"];
set list_len = len($list);
echo $list_len;
set map = $data["empty_map"];
set map_len = len($map);
echo $map_len;
set encoded = json_stringify($data);
echo $encoded;
"#;
    let calls = run_package_program("json", script);
    assert_eq!(calls[0], "echo line\nquote\"slash\\tab\t");
    assert_eq!(calls[1], "echo A");
    assert_eq!(calls[2], "echo 0");
    assert_eq!(calls[3], "echo 0");
    assert_eq!(
        calls[4],
        "echo {\"empty_list\": [], \"empty_map\": {}, \"text\": \"line\\nquote\\\"slash\\\\tab\\t\", \"unicode\": \"A\"}"
    );
}

#[test]
fn url_package_parses_and_encodes() {
    let script = r#"
set parts = url_parse("https://user:pass@example.com:8080/a/b?x=1&y=hello+world#top");
if [ parts.is_err() ] {
    set message = parts.err().unwrap_or("parse error");
    echo $message;
    exit;
}
set data = parts.unwrap();
set scheme = $data["scheme"];
echo $scheme;
set host = $data["host"];
echo $host;
set port = $data["port"];
echo $port;
set path = $data["path"];
echo $path;
set fragment = $data["fragment"];
echo $fragment;
set query = $data["query"];
set x = $query["x"];
echo $x;
set y = $query["y"];
echo $y;
set encoded = url_encode("a b&c/привет");
echo $encoded;
set decoded = url_decode($encoded);
set text = decoded.unwrap();
echo $text;
set bad = url_decode("%ZZ");
set bad_err = bad.is_err();
echo $bad_err;
set bad_port = url_parse("http://example.com:abc/");
set bad_port_err = bad_port.is_err();
echo $bad_port_err;
"#;
    let calls = run_package_program("url", script);
    assert_eq!(
        calls,
        vec![
            "echo https",
            "echo example.com",
            "echo 8080",
            "echo /a/b",
            "echo top",
            "echo 1",
            "echo hello world",
            "echo a%20b%26c%2F%D0%BF%D1%80%D0%B8%D0%B2%D0%B5%D1%82",
            "echo a b&c/привет",
            "echo true",
            "echo true",
        ]
    );
}

#[test]
fn base64_package_roundtrips_text() {
    let script = r#"
set encoded = base64_encode("hello");
echo $encoded;
set decoded = base64_decode($encoded);
set text = decoded.unwrap();
echo $text;
set unicode = base64_encode("привет");
echo $unicode;
set back = base64_decode($unicode);
set back_text = back.unwrap();
echo $back_text;
set bad = base64_decode("abc");
set bad_err = bad.is_err();
echo $bad_err;
set bad2 = base64_decode("!!!!");
set bad2_err = bad2.is_err();
echo $bad2_err;
"#;
    let calls = run_package_program("base64", script);
    assert_eq!(
        calls,
        vec![
            "echo aGVsbG8=",
            "echo hello",
            "echo 0L/RgNC40LLQtdGC",
            "echo привет",
            "echo true",
            "echo true",
        ]
    );
}

#[test]
fn math_package_computes_trigonometry_roots_and_rounding() {
    let script = r#"
set s = math_sin(1.0);
set c = math_cos(1.0);
echo $s $c;
set sixth = math_sin(math_pi() / 6.0);
echo $sixth;
set t = math_tan(1.0);
set q = math_cot(1.0);
echo $t $q;
set r = math_sqrt(2.0);
set r9 = math_sqrt(9.0);
echo $r $r9;
set f = math_rsqrt(4.0);
echo $f;
set tr = math_trunc(-2.7);
set fl = math_floor(-2.7);
set ce = math_ceil(-2.7);
set ro = math_round(-2.5);
echo $tr $fl $ce $ro;
set fr = math_frac(-2.7);
echo $fr;
set hy = math_hypot(3.0, 4.0);
echo $hy;
set bad = math_sqrt(-1.0);
set isn = math_is_nan($bad);
echo $isn;
set pole = math_cot(0.0);
echo $pole;
"#;
    let calls = run_package_program("math", script);
    assert_eq!(
        calls,
        vec![
            "echo 0.8414709848078965 0.5403023058681397",
            "echo 0.49999999999999994",
            "echo 1.5574077246549025 0.6420926159343306",
            "echo 1.414213562373095 3.0",
            "echo 0.4999978542327881",
            "echo -2.0 -3.0 -2.0 -3.0",
            "echo -0.7000000000000002",
            "echo 5.0",
            "echo true",
            "echo inf",
        ]
    );
}
