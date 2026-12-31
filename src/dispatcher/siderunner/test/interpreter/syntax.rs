use super::*;

#[test]
fn lex_handles_quotes_and_spaces() {
    let tokens = words(r#"echo "Hello, World!" 'a b'"#);
    assert_eq!(tokens.len(), 3);
    assert_eq!(
        tokens[1].parts,
        vec![Part::Text("Hello, World!".to_string())]
    );
    assert_eq!(tokens[2].parts, vec![Part::Text("a b".to_string())]);
}

#[test]
fn lex_handles_escaped_quote_and_dollar() {
    let tokens = words(r#"echo "say \"hi\" for \$5""#);
    assert_eq!(
        tokens[1].parts,
        vec![Part::Text("say \"hi\" for $5".to_string())]
    );
}

#[test]
fn lex_keeps_single_quotes_literal() {
    let tokens = words("echo '$x'");
    assert_eq!(tokens[1].parts, vec![Part::Text("$x".to_string())]);
}

#[test]
fn lex_interpolates_variables() {
    let tokens = words(r#"echo $name "hi ${name}""#);
    assert_eq!(tokens[1].parts, vec![Part::Var("name".to_string())]);
    assert_eq!(
        tokens[2].parts,
        vec![Part::Text("hi ".to_string()), Part::Var("name".to_string())]
    );
}

#[test]
fn lex_reports_unclosed_quote() {
    assert!(lex("echo \"oops").is_err());
    assert!(lex("echo 'oops").is_err());
}

#[test]
fn lex_splits_braces_and_brackets() {
    let kinds: Vec<_> = lex("if [ $x > 5 ] {\n}")
        .unwrap()
        .into_iter()
        .map(|t| t.kind)
        .collect();
    assert!(matches!(kinds[1], TokenKind::LBracket));
    assert!(matches!(kinds[5], TokenKind::RBracket));
    assert!(matches!(kinds[6], TokenKind::LBrace));
    assert!(matches!(kinds[8], TokenKind::RBrace));
    assert_eq!(words("cargo build --jobs=4")[2].plain(), Some("--jobs=4"));
    assert!(words("echo hi # trailing").len() == 2);
    assert!(words("   # only a comment\n\n").is_empty());
}

#[test]
fn if_with_brackets_and_braces_runs_matching_branch() {
    let calls = run_program(
        "set x = 5\n\
                 if [ $x > 3 && $x < 10 ] {\n\
                   echo a\n\
                 } else {\n\
                   echo b\n\
                 }\n",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo a"]);
}

#[test]
fn if_runs_else_branch() {
    let calls = run_program(
        "if [ 1 > 2 ] {\n\
                   echo a\n\
                 } else {\n\
                   echo b\n\
                 }\n",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo b"]);
}

#[test]
fn else_if_picks_first_true_branch() {
    let calls = run_program(
        "set x = 2\n\
                 if [ $x == 1 ] {\n\
                   echo one\n\
                 } else if [ $x == 2 ] {\n\
                   echo two\n\
                 } else {\n\
                   echo other\n\
                 }\n",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo two"]);
}

#[test]
fn else_on_a_new_line_is_accepted() {
    let calls = run_program(
        "if [ false ] {\n\
                   echo a\n\
                 }\n\
                 else {\n\
                   echo b\n\
                 }\n",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo b"]);
}

#[test]
fn nested_if_blocks_work() {
    let calls = run_program(
        "set a = 1\n\
                 if [ $a == 1 ] {\n\
                   set b = 2\n\
                   if [ $b == 2 ] {\n\
                     echo nested\n\
                   } else {\n\
                     echo inner-else\n\
                   }\n\
                 }\n",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo nested"]);
}

#[test]
fn while_loop_runs_until_condition_is_false() {
    let calls = run_program(
        "set i = 0\n\
                 while [ $i < 3 ] {\n\
                   echo step $i\n\
                   set i = $i + 1\n\
                 }\n",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo step 0", "echo step 1", "echo step 2"]);
}

#[test]
fn while_loop_skips_body_when_condition_is_false() {
    let calls = run_program("while [ false ] {\n  echo never\n}\n").unwrap();
    assert!(calls.is_empty());
}

#[test]
fn nested_while_loops_work() {
    let calls = run_program(
        "set i = 0\n\
                 while [ $i < 2 ] {\n\
                   set j = 0\n\
                   while [ $j < 2 ] {\n\
                     echo $i $j\n\
                     set j = $j + 1\n\
                   }\n\
                   set i = $i + 1\n\
                 }\n",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo 0 0", "echo 0 1", "echo 1 0", "echo 1 1"]);
}

#[test]
fn parse_reports_missing_brace() {
    let err = parse("if [ true ] {\n  echo hi\n").unwrap_err();
    assert!(err.to_string().contains("expected `}`"), "{err}");
    let err = parse("while [ true ] {\n  echo hi\n").unwrap_err();
    assert!(err.to_string().contains("expected `}`"), "{err}");
}

#[test]
fn parse_reports_missing_brackets_or_brace() {
    let err = parse("if true {\n  echo hi\n}\n").unwrap_err();
    assert!(err.to_string().contains("expected `[`"), "{err}");
    let err = parse("if [ true {\n  echo hi\n}\n").unwrap_err();
    assert!(err.to_string().contains("expected `]`"), "{err}");
    let err = parse("if [ true ]\n  echo hi\n}\n").unwrap_err();
    assert!(err.to_string().contains("expected `{`"), "{err}");
}

#[test]
fn parse_reports_stray_closing_brace() {
    let err = parse("}\n").unwrap_err();
    assert!(err.to_string().contains("unexpected `}`"), "{err}");
}

#[test]
fn break_rejects_trailing_arguments() {
    let err = parse("break now\n").unwrap_err();
    assert!(err.to_string().contains("end of line"), "{err}");
}

#[test]
fn command_substitution_requires_closing_paren() {
    let err = parse("set x = $(pgrep -c\n").unwrap_err();
    assert!(
        err.to_string().contains("expected `)` to close `$(`"),
        "{err}"
    );
}

#[test]
fn semicolons_separate_statements_on_one_line() {
    let calls = run_program("set x = 1; set y = 2; echo $x $y;\n").unwrap();
    assert_eq!(calls, vec!["echo 1 2"]);
}

#[test]
fn elif_and_else_if_are_interchangeable() {
    let calls = run_program(
        "set x = 2;
    if [ $x == 1 ] { echo one; } elif [ $x == 2 ] { echo two; } else { echo other; }
    set y = 9;
    if [ $y == 1 ] { echo one; } else if [ $y == 9 ] { echo nine; } else { echo other; }
    ",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo two", "echo nine"]);
}

#[test]
fn if_and_else_work_on_a_single_line() {
    let calls = run_program("if [ true ] { echo yes; } else { echo no; }; echo after;\n").unwrap();
    assert_eq!(calls, vec!["echo yes", "echo after"]);
}

#[test]
fn switch_reports_missing_brace() {
    let err = parse("switch [ 1 ] {\n  case 1 { echo one; }\n").unwrap_err();
    assert!(
        err.to_string().contains("expected `}` to close `switch`"),
        "{err}"
    );
}

#[test]
fn double_quotes_support_common_escapes() {
    let tokens = words("echo \"a\nb\t\\\"c\\\"\"");
    assert_eq!(tokens[1].parts, vec![Part::Text("a\nb\t\"c\"".to_string())]);
}

#[test]
fn lex_accepts_slash_comments() {
    let tokens = words("echo hi // trailing\n/* block\ncomment */ echo bye");
    let plain: Vec<_> = tokens.iter().filter_map(|w| w.plain()).collect();
    assert_eq!(plain, vec!["echo", "hi", "echo", "bye"]);
}

#[test]
fn lex_reports_unclosed_block_comment() {
    let err = lex("set x = 1;\n/* never closed\n").unwrap_err();
    assert_eq!(err.line, 2);
    assert!(err.message.contains("unclosed block comment"), "{err}");
}

#[test]
fn lex_keeps_line_numbers_after_block_comment() {
    let tokens = lex("/* one\ntwo\nthree */\nset x = 1;\n").unwrap();
    let set = tokens
        .iter()
        .find(|t| matches!(&t.kind, TokenKind::Word(w) if w.plain() == Some("set")))
        .unwrap();
    assert_eq!(set.line, 4);
}

#[test]
fn slash_comments_run_like_hash_comments() {
    let calls = run_program(
        "// line comment\nset x = 1; // trailing\n/* block\n   comment */\nset y = 2;\necho $x $y\n",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo 1 2"]);
}

#[test]
fn side_program_resolves_to_current_executable() {
    let exe = std::env::current_exe().unwrap().into_os_string();
    assert_eq!(resolve_program("side"), exe);
    assert_eq!(resolve_program("side.exe"), exe);
    assert_eq!(resolve_program("side.exe").to_string_lossy().to_lowercase(), resolve_program("side").to_string_lossy().to_lowercase());
    assert_eq!(resolve_program("echo"), std::ffi::OsString::from("echo"));
}
