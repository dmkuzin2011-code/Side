use super::etc::split_args;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_args_handles_quotes_and_spaces() {
        assert_eq!(
            split_args(r#"echo "Hello, World!" 'a b'"#).unwrap(),
            vec!["echo", "Hello, World!", "a b"]
        );
    }

    #[test]
    fn split_args_handles_escaped_quote() {
        assert_eq!(
            split_args(r#"echo "say \"hi\"""#).unwrap(),
            vec!["echo", "say \"hi\""]
        );
    }

    #[test]
    fn split_args_reports_unclosed_quote() {
        assert!(split_args("echo \"oops").is_err());
        assert!(split_args("echo 'oops").is_err());
    }

    #[test]
    fn split_args_empty_line() {
        assert!(split_args("   ").unwrap().is_empty());
    }
}

#[cfg(test)]
mod interpreter_tests {
    use super::super::interpreter::*;

    #[derive(Default)]
    struct MockRunner {
        calls: Vec<String>,
    }

    impl CommandRunner for MockRunner {
        fn run(&mut self, _line: usize, name: &str, args: &[String]) -> Result<(), String> {
            if args.is_empty() {
                self.calls.push(name.to_string());
            } else {
                self.calls.push(format!("{name} {}", args.join(" ")));
            }
            Ok(())
        }
    }

    fn run_program(source: &str) -> Result<Vec<String>, String> {
        let program = parse(source).map_err(|e| e.to_string())?;
        let mut runner = MockRunner::default();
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
    fn int_arithmetic_respects_precedence() {
        let calls = run_program(
            "set x = 2 + 3 * 4\n\
             echo $x\n\
             set y = (2 + 3) * 4\n\
             echo $y\n\
             set z = 10 - 4 / 2\n\
             echo $z\n\
             set w = - $x + 1\n\
             echo $w\n",
        )
        .unwrap();
        assert_eq!(calls, vec!["echo 14", "echo 20", "echo 8", "echo -13"]);
    }

    #[test]
    fn float_arithmetic_and_promotion() {
        let calls = run_program(
            "set half = 1.5\n\
             echo $half\n\
             set total = 1 + 2.5\n\
             echo $total\n\
             set div = 5.0 / 2\n\
             echo $div\n\
             set whole = 4 / 2\n\
             echo $whole\n\
             set neg = - $half\n\
             echo $neg\n",
        )
        .unwrap();
        assert_eq!(
            calls,
            vec!["echo 1.5", "echo 3.5", "echo 2.5", "echo 2", "echo -1.5"]
        );
    }

    #[test]
    fn float_and_int_compare_numerically() {
        let calls = run_program(
            "set price = 2.5\n\
             if [ $price > 2 && $price == 2.5 && 3 > 2.5 ] {\n\
               echo numeric\n\
             }\n\
             if [ 1 == 1.0 ] {\n\
               echo equal\n\
             }\n",
        )
        .unwrap();
        assert_eq!(calls, vec!["echo numeric", "echo equal"]);
    }

    #[test]
    fn bool_values_work_in_conditions() {
        let calls = run_program(
            "set ready = true\n\
             set done = false\n\
             if [ $ready && !$done ] {\n\
               echo go\n\
             }\n\
             if [ $done ] {\n\
               echo bad\n\
             } else {\n\
               echo stopped\n\
             }\n",
        )
        .unwrap();
        assert_eq!(calls, vec!["echo go", "echo stopped"]);
    }

    #[test]
    fn string_values_interpolate_and_concatenate() {
        let calls = run_program(
            "set name = \"World\"\n\
             echo \"Hello, $name!\"\n\
             set greet = \"Hello, \" + $name\n\
             echo $greet\n\
             if [ $name == \"World\" && \"abc\" < \"abd\" ] {\n\
               echo strings\n\
             }\n",
        )
        .unwrap();
        assert_eq!(
            calls,
            vec![
                "echo Hello, World!",
                "echo Hello, World",
                "echo strings"
            ]
        );
    }

    #[test]
    fn logical_operators_and_negation() {
        let calls = run_program(
            "if [ !false && (1 == 1 || 2 == 3) ] {\n\
               echo yes\n\
             }\n\
             if [ false || \"\" ] {\n\
               echo no\n\
             } else {\n\
               echo empty-is-false\n\
             }\n",
        )
        .unwrap();
        assert_eq!(calls, vec!["echo yes", "echo empty-is-false"]);
    }

    #[test]
    fn undefined_variable_is_a_runtime_error() {
        let err = run_program("echo $missing\n").unwrap_err();
        assert!(err.contains("undefined variable `missing`"), "{err}");
    }

    #[test]
    fn comparing_mismatched_types_is_a_runtime_error() {
        let err = run_program("if [ \"a\" < 1 ] {\n  echo hi\n}\n").unwrap_err();
        assert!(err.contains("cannot compare string and int"), "{err}");
        let err = run_program("set x = \"a\" + 1\n").unwrap_err();
        assert!(err.contains("cannot add string and int"), "{err}");
    }

    #[test]
    fn division_by_zero_is_a_runtime_error() {
        let err = run_program("set x = 1 / 0\n").unwrap_err();
        assert!(err.contains("division by zero"), "{err}");
        let err = run_program("set x = 1.0 / 0\n").unwrap_err();
        assert!(err.contains("division by zero"), "{err}");
    }
}
