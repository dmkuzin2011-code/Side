use super::*;

#[test]
fn lexer_reads_fstring_parts() {
    let tokens = lex(r#"print f"hi {name}!""#).unwrap();
    let TokenKind::FString(parts) = &tokens[1].kind else {
        panic!("expected an f-string token");
    };
    assert_eq!(
        parts,
        &vec![
            FPart::Text("hi ".to_string()),
            FPart::Expr("name".to_string()),
            FPart::Text("!".to_string()),
        ]
    );
}

#[test]
fn lexer_handles_escaped_braces_and_quotes() {
    let tokens = lex(r#"f"{{literal}} \"{x}\"""#).unwrap();
    let TokenKind::FString(parts) = &tokens[0].kind else {
        panic!("expected an f-string token");
    };
    assert_eq!(
        parts,
        &vec![
            FPart::Text("{literal} \"".to_string()),
            FPart::Expr("x".to_string()),
            FPart::Text("\"".to_string()),
        ]
    );
}

#[test]
fn fstring_interpolates_expressions() {
    let calls = run_program(
        "set name = \"Side\"\n\
         set n = 3\n\
         echo f\"Hello, {name}! {n + 1} * 2 = {(n + 1) * 2}\"\n\
         echo f'{$name} and {n}'\n\
         echo f\"braces {{}} and {name.upper()}\"\n",
    )
    .unwrap();
    assert_eq!(
        calls,
        vec![
            "echo Hello, Side! 4 * 2 = 8",
            "echo Side and 3",
            "echo braces {} and SIDE",
        ]
    );
}

#[test]
fn fstring_is_a_separate_string_subtype() {
    let calls = run_program(
        "set s = f\"Hello, {1 + 2}\"\n\
         set a = typeof($s)\n\
         set b = typeof(str($s))\n\
         set c = len($s)\n\
         set d = $s.upper()\n\
         set e = $s + \"!\"\n\
         set f = $s.starts_with(\"Hello\")\n\
         set g = $s == \"Hello, 3\"\n\
         set h = $s[0]\n\
         echo $a $b $c $d $e $f $g $h\n",
    )
    .unwrap();
    assert_eq!(
        calls,
        vec!["echo fstring string 8 HELLO, 3 Hello, 3! true true H"]
    );
}

#[test]
fn fstring_iterates_like_a_string() {
    let calls = run_program(
        "for [set c in f\"ab\"] {\n\
           echo $c\n\
         }\n",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo a", "echo b"]);
}

#[test]
fn format_substitutes_positional_placeholders() {
    let calls = run_program(
        "set s = f\"Hello, {1 + 2}!\"\n\
         set a = $s.format()\n\
         set b = typeof($s.format())\n\
         set c = \"{} + {} = {}\".format(1, 2, 3)\n\
         set d = \"{1} {0}\".format(\"a\", \"b\")\n\
         set e = f\"Hello, {{}}!\".format(\"Side\")\n\
         echo $a\n\
         echo $b\n\
         echo $c\n\
         echo $d\n\
         echo $e\n",
    )
    .unwrap();
    assert_eq!(
        calls,
        vec![
            "echo Hello, 3!",
            "echo string",
            "echo 1 + 2 = 3",
            "echo b a",
            "echo Hello, Side!",
        ]
    );
}

#[test]
fn fstring_reports_syntax_errors() {
    assert!(parse("set s = f\"{}\"\n").is_err());
    assert!(parse("set s = f\"single }\"\n").is_err());
    assert!(parse("set s = f\"unclosed {1 + 2\"\n").is_err());
    assert!(parse("set s = f\"oops\n").is_err());
    assert!(parse("set s = f\"{1 +}\"\n").is_err());
}

#[test]
fn format_reports_missing_and_unknown_placeholders() {
    assert!(run_program("set a = \"{} {}\".format(1)\n").is_err());
    assert!(run_program("set a = \"{x}\".format(1)\n").is_err());
}

#[test]
fn formatter_preserves_fstrings() {
    let source = "set s = f\"Hello, {name}!\"\nprint(f\"{s.upper()}\")\n";
    let formatted = format_source(source, &FormatOptions::default());
    assert_eq!(formatted, source);
}

#[test]
fn analyzer_checks_expressions_inside_fstrings() {
    let program = parse(r#"set s = f"{int(input("n: "))}""#).unwrap();
    let warnings: Vec<_> = analyze(&program)
        .into_iter()
        .map(|warning| warning.rule)
        .collect();
    assert_eq!(warnings, vec!["conversion"]);
}
