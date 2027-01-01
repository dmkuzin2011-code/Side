use super::*;

fn format(source: &str) -> String {
    format_source(source, &FormatOptions::default())
}

fn format_plain(source: &str) -> String {
    format_source(
        source,
        &FormatOptions {
            dollar: false,
            indent: 4,
        },
    )
}

#[test]
fn formatter_indents_blocks_and_normalizes_spacing() {
    let source = "set  x = 1;\nif [ $x == 1 ] {\nset  y = 2;\n  if [ $y == 2 ] {\nprint \"two\";\n}\n}\n";
    let expected = "set x = 1;\nif [ $x == 1 ] {\n    set y = 2;\n    if [ $y == 2 ] {\n        print \"two\";\n    }\n}\n";
    assert_eq!(format(source), expected);
}

#[test]
fn formatter_expands_one_line_blocks() {
    let source = "if [ $x == 1 ] { print \"a\"; } else { print(\"b\", $x); }\n";
    let expected = "if [ $x == 1 ] {\n    print \"a\";\n} else {\n    print(\"b\", $x);\n}\n";
    assert_eq!(format(source), expected);
}

#[test]
fn formatter_handles_elif_and_nested_closing() {
    let source = "if [ $x == 1 ] {\nprint 1;\n} elif [ $x == 2 ] {\nprint 2;\n} else {\nprint 3;\n}\n";
    let expected = "if [ $x == 1 ] {\n    print 1;\n} elif [ $x == 2 ] {\n    print 2;\n} else {\n    print 3;\n}\n";
    assert_eq!(format(source), expected);
}

#[test]
fn formatter_adds_dollar_sigil_by_default() {
    let source = "set name = \"side\";\nset r = Ok(name);\nif [ r.is_ok() ] {\nprint(\"hi\", name);\nprint name;\n}\n";
    let expected = "set name = \"side\";\nset r = Ok($name);\nif [ $r.is_ok() ] {\n    print(\"hi\", $name);\n    print name;\n}\n";
    assert_eq!(format(source), expected);
}

#[test]
fn formatter_strips_dollar_sigil_in_expressions_only() {
    let source = "set name = \"side\";\nset r = Ok($name);\nif [ $r.is_ok() ] {\nprint(\"hi\", $name);\nprint $name;\n}\n";
    let expected = "set name = \"side\";\nset r = Ok(name);\nif [ r.is_ok() ] {\n    print(\"hi\", name);\n    print $name;\n}\n";
    assert_eq!(format_plain(source), expected);
}

#[test]
fn formatter_keeps_template_words_intact() {
    let source = "set a = 5;\nset t = -$a;\nset u = \"value: $a!\";\nprint($t, $u);\n";
    let expected = "set a = 5;\nset t = -$a;\nset u = \"value: $a!\";\nprint(t, u);\n";
    assert_eq!(format_plain(source), expected);
    let expected_sigil = "set a = 5;\nset t = -$a;\nset u = \"value: $a!\";\nprint($t, $u);\n";
    assert_eq!(format(source), expected_sigil);
}

#[test]
fn formatter_handles_functions_match_and_collections() {
    let source = "fn add [a:0;b:0;]{\nreturn $a + $b;\n}\nmatch [ Some( 7 ) ] {\ncase Some(value){ print $value; }\ncase None { print \"none\"; }\n}\nset d = (\"a\": 1, \"b\": 2);\nset arr = [0; 5];\nfor [ set i in 2 .. 5 ] { print $i; }\n";
    let expected = "fn add [a:0; b:0;] {\n    return $a + $b;\n}\nmatch [ Some(7) ] {\n    case Some(value) {\n        print $value;\n    }\n    case None {\n        print \"none\";\n    }\n}\nset d = (\"a\": 1, \"b\": 2);\nset arr = [0; 5];\nfor [ set i in 2 .. 5 ] {\n    print $i;\n}\n";
    assert_eq!(format(source), expected);
}

#[test]
fn formatter_keeps_extern_blocks() {
    let source = "extern \"mathlib\" {\nfn add( a: int64 , b: int64 )->int64;\nfn touch(a:int32);\n}\n";
    let expected = "extern \"mathlib\" {\n    fn add(a: int64, b: int64) -> int64;\n    fn touch(a:int32);\n}\n";
    assert_eq!(format(source), expected);
    let source = "extern \"libs/math.dll\" as math {\nfn add(a: int64, b: int64) -> int64;\n}\n";
    let expected = "extern \"libs/math.dll\" as math {\n    fn add(a: int64, b: int64) -> int64;\n}\n";
    assert_eq!(format(source), expected);
}

#[test]
fn formatter_keeps_hex_and_binary_literals() {
    let source = "set mask = 0x10CF0000;\nset flags = 0b1010;\nset big = 1_000_000;\nset f = 0x5f3759df;\n";
    assert_eq!(format(source), source);
}

#[test]
fn formatter_keeps_comments_includes_and_blank_lines() {
    let source = "#include   std::io\n\n\n// top comment\nset x = 1; // trailing\n\n\nset y = 2;\n// end\n\n";
    let expected = "#include std::io\n\n// top comment\nset x = 1; // trailing\n\nset y = 2;\n// end\n";
    assert_eq!(format(source), expected);
}

#[test]
fn formatter_chains_method_calls_and_indents_continuations() {
    let source = "set r = Err(\"boom\");\nset m = r.err().unwrap_or(\"none\");\nset items = Vec[\n1,\n2\n];\nprint(items[1]);\n";
    let expected = "set r = Err(\"boom\");\nset m = $r.err().unwrap_or(\"none\");\nset items = Vec[\n    1,\n    2\n];\nprint($items[1]);\n";
    assert_eq!(format(source), expected);
}

#[test]
fn formatter_is_idempotent() {
    let source = "set  name = \"World\" ;\nfn add [a:0;b:0;]{\nif [ $a > 0 ] {\nreturn $a + $b;\n} else {\nreturn - $b;\n}\n}\nif [ count == 3 ]{ print \"three\" ; } else{ print(\"other\", $count); }\nset d = (\"a\": 1, \"b\": 2);\n";
    let once = format(source);
    assert_eq!(format(&once), once);
    let plain_once = format_plain(&once);
    assert_eq!(format_plain(&plain_once), plain_once);
}

#[test]
fn formatter_preserves_crlf_and_trailing_newline() {
    let source = "set x = 1;\r\nif [ $x == 1 ] {\r\nprint $x;\r\n}\r\n";
    let expected = "set x = 1;\r\nif [ $x == 1 ] {\r\n    print $x;\r\n}\r\n";
    assert_eq!(format(source), expected);
    assert_eq!(format(""), "");
}

#[test]
fn formatter_keeps_script_executable() {
    let source = "set a = 1;\nset b = 2;\nfn add [x; y] {\nreturn $x + $y;\n}\nset sum = add(a, b);\nif [ $sum == 3 ] { echo ok; }\n";
    for options in [
        FormatOptions::default(),
        FormatOptions {
            dollar: false,
            indent: 4,
        },
    ] {
        let formatted = format_source(source, &options);
        let program = parse(&formatted).unwrap_or_else(|e| panic!("{e}\n{formatted}"));
        let mut runner = MockRunner::default();
        execute(&program, &mut runner).unwrap();
        assert_eq!(runner.calls, vec!["echo ok"]);
    }
}

#[test]
fn formatter_keeps_slash_comments() {
    let source = "// top comment\nset  x = 1 ; // trailing\n/* block\n   comment */\nset y = 2;\n";
    let expected = "// top comment\nset x = 1; // trailing\n/* block\n   comment */\nset y = 2;\n";
    assert_eq!(format(source), expected);
}

#[test]
fn formatter_keeps_try_catch() {
    let source = "try{\nset x = 1 / 0;\n}catch[e]{\nprint(\"err:\",$e);\n}\n";
    let expected = "try {\n    set x = 1 / 0;\n} catch [e] {\n    print(\"err:\", $e);\n}\n";
    assert_eq!(format(source), expected);
}
