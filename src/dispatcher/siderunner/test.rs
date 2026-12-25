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
        status: i32,
        output: String,
    }

    impl CommandRunner for MockRunner {
        fn run(&mut self, _line: usize, name: &str, args: &[String]) -> Result<i32, String> {
            if args.is_empty() {
                self.calls.push(name.to_string());
            } else {
                self.calls.push(format!("{name} {}", args.join(" ")));
            }
            Ok(self.status)
        }

        fn capture(
            &mut self,
            _line: usize,
            name: &str,
            args: &[String],
        ) -> Result<(i32, String), String> {
            let cmdline = if args.is_empty() {
                name.to_string()
            } else {
                format!("{name} {}", args.join(" "))
            };
            self.calls.push(format!("$({cmdline})"));
            Ok((self.status, self.output.clone()))
        }
    }

    fn run_program(source: &str) -> Result<Vec<String>, String> {
        run_program_with(source, 0, "")
    }

    fn run_program_with(source: &str, status: i32, output: &str) -> Result<Vec<String>, String> {
        let program = parse(source).map_err(|e| e.to_string())?;
        let mut runner = MockRunner {
            status,
            output: output.to_string(),
            ..MockRunner::default()
        };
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
    fn break_exits_the_nearest_while_loop() {
        let calls = run_program(
            "set i = 0\n\
             while [ true ] {\n\
               set i = $i + 1\n\
               if [ $i == 3 ] {\n\
                 break\n\
               }\n\
             }\n\
             echo $i\n",
        )
        .unwrap();
        assert_eq!(calls, vec!["echo 3"]);
    }

    #[test]
    fn break_in_nested_loop_keeps_outer_loop_running() {
        let calls = run_program(
            "set i = 0\n\
             while [ $i < 2 ] {\n\
               set j = 0\n\
               while [ true ] {\n\
                 set j = $j + 1\n\
                 if [ $j == 2 ] {\n\
                   break\n\
                 }\n\
               }\n\
               echo $i $j\n\
               set i = $i + 1\n\
             }\n",
        )
        .unwrap();
        assert_eq!(calls, vec!["echo 0 2", "echo 1 2"]);
    }

    #[test]
    fn continue_skips_to_the_next_iteration() {
        let calls = run_program(
            "set i = 0\n\
             while [ $i < 5 ] {\n\
               set i = $i + 1\n\
               if [ $i % 2 == 0 ] {\n\
                 continue\n\
               }\n\
               echo odd $i\n\
             }\n",
        )
        .unwrap();
        assert_eq!(calls, vec!["echo odd 1", "echo odd 3", "echo odd 5"]);
    }

    #[test]
    fn exit_stops_the_whole_script() {
        let calls = run_program(
            "echo before\n\
             while [ true ] {\n\
               echo inside\n\
               exit\n\
             }\n\
             echo after\n",
        )
        .unwrap();
        assert_eq!(calls, vec!["echo before", "echo inside"]);
    }

    #[test]
    fn break_outside_a_loop_is_a_runtime_error() {
        let err = run_program("break\n").unwrap_err();
        assert!(err.contains("`break` outside of a loop"), "{err}");
        let err = run_program("if [ true ] {\n  continue\n}\n").unwrap_err();
        assert!(err.contains("`continue` outside of a loop"), "{err}");
    }

    #[test]
    fn break_rejects_trailing_arguments() {
        let err = parse("break now\n").unwrap_err();
        assert!(err.to_string().contains("end of line"), "{err}");
    }

    #[test]
    fn command_substitution_parses_integers() {
        let calls = run_program_with(
            "set alive = $(pgrep -c -f tail)
if [ $alive == 2 ] {
    echo two
}
if [ $alive < 3 ] {
    echo few
}
",
            0,
            "  2\n",
        )
        .unwrap();
        assert_eq!(calls, vec!["$(pgrep -c -f tail)", "echo two", "echo few"]);
    }

    #[test]
    fn command_substitution_returns_trimmed_text() {
        let calls =
            run_program_with("set user = $(whoami)\necho \"user: $user\"\n", 0, "root\n")
                .unwrap();
        assert_eq!(calls, vec!["$(whoami)", "echo user: root"]);
    }

    #[test]
    fn status_holds_the_exit_code_of_the_last_command() {
        let calls = run_program_with(
            "echo first
if [ $status == 7 ] {
    echo failed $status
}
",
            7,
            "",
        )
        .unwrap();
        assert_eq!(calls, vec!["echo first", "echo failed 7"]);
    }

    #[test]
    fn non_zero_exit_code_does_not_abort_the_script() {
        let calls = run_program_with("false\necho still running\n", 1, "").unwrap();
        assert_eq!(calls, vec!["false", "echo still running"]);
    }

    #[test]
    fn command_substitution_requires_closing_paren() {
        let err = parse("set x = $(pgrep -c\n").unwrap_err();
        assert!(err.to_string().contains("expected `)` to close `$(`"), "{err}");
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
    fn for_loops_over_a_count() {
        let calls = run_program("for [ set i in 3 ] { echo $i; }\n").unwrap();
        assert_eq!(calls, vec!["echo 0", "echo 1", "echo 2"]);
    }

    #[test]
    fn for_loops_over_a_range() {
        let calls = run_program("for [ set i in 2 .. 5 ] { echo $i; }\n").unwrap();
        assert_eq!(calls, vec!["echo 2", "echo 3", "echo 4"]);
        let calls = run_program("for [ set i in 5 .. 2 ] { echo $i; }\n").unwrap();
        assert!(calls.is_empty());
    }

    #[test]
    fn for_loops_over_arrays_vecs_dicts_and_strings() {
        let calls = run_program(
            "set a = [10, 20];
for [ set x in $a ] { echo $x; }
set v = Vec[1, 2];
for [ set x in $v ] { echo $x; }
set d = ();
set d[\"k\"] = 7;
for [ set x in $d ] { echo $x; }
for [ set c in \"ab\" ] { echo $c; }
",
        )
        .unwrap();
        assert_eq!(
            calls,
            vec!["echo 10", "echo 20", "echo 1", "echo 2", "echo k", "echo a", "echo b"]
        );
    }

    #[test]
    fn break_continue_and_exit_work_in_for_loops() {
        let calls = run_program(
            "for [ set i in 10 ] {
  if [ $i == 1 ] { continue; }
  if [ $i == 3 ] { break; }
  echo $i;
}
for [ set i in 5 ] {
  echo once;
  exit;
}
echo never;
",
        )
        .unwrap();
        assert_eq!(calls, vec!["echo 0", "echo 2", "echo once"]);
    }

    #[test]
    fn static_arrays_support_repeat_literal_and_indexing() {
        let calls = run_program(
            "set a = [0; 3];
set a[1] = 5;
echo $a;
set b = [0, 1, 2, 3];
set n = len($b);
echo $n;
set last = $b[-1];
echo $last;
",
        )
        .unwrap();
        assert_eq!(calls, vec!["echo [0, 5, 0]", "echo 4", "echo 3"]);
    }

    #[test]
    fn array_index_out_of_range_is_a_runtime_error() {
        let err = run_program("set a = [1, 2];\nset x = $a[5];\n").unwrap_err();
        assert!(err.contains("index 5 out of range"), "{err}");
    }

    #[test]
    fn vec_supports_python_style_methods() {
        let calls = run_program(
            "set v = Vec[];
v.append(1);
v.append(2);
v.insert(0, 0);
echo $v;
set popped = v.pop();
echo $popped;
v.remove(0);
echo $v;
set at = v.index(1);
echo $at;
v.clear();
set n = len($v);
echo $n;
",
        )
        .unwrap();
        assert_eq!(
            calls,
            vec!["echo [0, 1, 2]", "echo 2", "echo [1]", "echo 0", "echo 0"]
        );
    }

    #[test]
    fn dict_literal_and_methods() {
        let calls = run_program(
            "set d = (\"a\": 1, \"b\": 2);
set d[\"c\"] = 3;
set a = $d[\"a\"];
echo $a;
set n = len($d);
echo $n;
set has = d.contains(\"b\");
echo $has;
set missing = d.get(\"missing\", 0);
echo $missing;
d.pop(\"a\");
set m = len($d);
echo $m;
set keys = d.keys();
echo $keys;
",
        )
        .unwrap();
        assert_eq!(
            calls,
            vec!["echo 1", "echo 3", "echo true", "echo 0", "echo 2", "echo [b, c]"]
        );
    }

    #[test]
    fn string_supports_python_style_methods() {
        let calls = run_program(
            "set s = \"  Hello, World  \";
set t = s.strip();
set l = t.lower();
echo $l;
set abc = \"abc\";
set u = abc.upper();
echo $u;
set parts = $t.split(\", \");
set n = len($parts);
echo $n;
set first = $parts[0];
echo $first;
set replaced = $t.replace(\"World\", \"Side\");
echo $replaced;
set has = $t.contains(\"llo\");
echo $has;
set starts = $t.starts_with(\"He\");
echo $starts;
set at = $t.find(\"World\");
echo $at;
",
        )
        .unwrap();
        assert_eq!(
            calls,
            vec![
                "echo hello, world",
                "echo ABC",
                "echo 2",
                "echo Hello",
                "echo Hello, Side",
                "echo true",
                "echo true",
                "echo 7"
            ]
        );
    }

    #[test]
    fn functions_with_defaults_and_return_values() {
        let calls = run_program(
            "fn add [a:0; b:0;] {
  return $a + $b;
}
set r1 = add(1, 2);
set r2 = add(5);
echo $r1 $r2;
",
        )
        .unwrap();
        assert_eq!(calls, vec!["echo 3 5"]);
    }

    #[test]
    fn functions_have_local_scope_and_keep_globals_intact() {
        let calls = run_program(
            "set g = 10;
fn f [x] -> int {
  set g = 99;
  return $x * 2;
}
set r = f(4);
echo $g $r;
",
        )
        .unwrap();
        assert_eq!(calls, vec!["echo 10 8"]);
    }

    #[test]
    fn recursion_works() {
        let calls = run_program(
            "fn fact [n] {
  if [ $n <= 1 ] { return 1; }
  return $n * fact($n - 1);
}
set r = fact(5);
echo $r;
",
        )
        .unwrap();
        assert_eq!(calls, vec!["echo 120"]);
    }

    #[test]
    fn function_call_before_declaration_and_missing_argument_errors() {
        let calls = run_program("set r = twice(21);\necho $r;\nfn twice [n] { return $n * 2; }\n").unwrap();
        assert_eq!(calls, vec!["echo 42"]);
        let err = run_program("fn f [a] { return $a; }\nset x = f();\n").unwrap_err();
        assert!(err.contains("missing argument `a` for `f`"), "{err}");
    }

    #[test]
    fn result_and_option_methods() {
        let calls = run_program(
            "fn safe_div [a; b] {
  if [ $b == 0 ] { return Err(\"division by zero\"); }
  return Ok($a / $b);
}
set ok = safe_div(10, 2);
set bad = safe_div(1, 0);
if [ ok.is_ok() && bad.is_err() ] { echo statuses; }
set v = ok.unwrap();
echo $v;
set d = bad.unwrap_or(-1);
echo $d;
set o = ok.ok();
if [ o.is_some() ] { echo some; }
set n = None;
if [ n.is_none() ] { echo none; }
set fallback = n.unwrap_or(7);
echo $fallback;
",
        )
        .unwrap();
        assert_eq!(
            calls,
            vec!["echo statuses", "echo 5", "echo -1", "echo some", "echo none", "echo 7"]
        );
    }

    #[test]
    fn unwrap_on_err_is_a_runtime_error() {
        let err = run_program("set r = Err(\"boom\");\nset x = r.unwrap();\n").unwrap_err();
        assert!(err.contains("unwrap on Err(boom)"), "{err}");
    }

    #[test]
    fn switch_picks_the_first_matching_case() {
        let calls = run_program(
            "set x = 2;
switch [ $x ] {
  case 1 { echo one; }
  case 2 { echo two; }
  case 3, 4 { echo few; }
  else { echo other; }
}
",
        )
        .unwrap();
        assert_eq!(calls, vec!["echo two"]);
    }

    #[test]
    fn switch_supports_multiple_values_else_and_no_match() {
        let calls = run_program(
            "set x = 4;
switch [ $x ] {
  case 1 { echo one; }
  case 3, 4 { echo few; }
  else { echo other; }
}
set y = \"none\";
switch [ $y ] {
  case \"a\" { echo a; }
  else { echo fallback; }
}
switch [ 99 ] {
  case 1 { echo one; }
}
echo done;
",
        )
        .unwrap();
        assert_eq!(calls, vec!["echo few", "echo fallback", "echo done"]);
    }

    #[test]
    fn switch_works_on_strings_and_mixed_numeric_types() {
        let calls = run_program(
            "set op = \"add\";
switch [ $op ] {
  case \"sub\" { echo minus; }
  case \"add\" { echo plus; }
}
set f = 2.0;
switch [ $f ] {
  case 2 { echo numeric; }
  else { echo no; }
}
",
        )
        .unwrap();
        assert_eq!(calls, vec!["echo plus", "echo numeric"]);
    }

    #[test]
    fn switch_propagates_break_and_exit_from_loops() {
        let calls = run_program(
            "for [ set i in 5 ] {
  switch [ $i ] {
    case 1 { continue; }
    case 3 { break; }
    else { echo other $i; }
  }
}
switch [ 1 ] { case 1 { exit; } }
echo never;
",
        )
        .unwrap();
        assert_eq!(calls, vec!["echo other 0", "echo other 2"]);
    }

    #[test]
    fn switch_reports_missing_brace() {
        let err = parse("switch [ 1 ] {\n  case 1 { echo one; }\n").unwrap_err();
        assert!(err.to_string().contains("expected `}` to close `switch`"), "{err}");
    }

    #[test]
    fn builtin_conversions() {
        let calls = run_program(
            "set a = int(\"42\");
echo $a;
set b = float(\"1.5\");
echo $b;
set c = str(5);
echo $c;
set d = bool(\"\");
echo $d;
set e = typeof([1]);
echo $e;
",
        )
        .unwrap();
        assert_eq!(calls, vec!["echo 42", "echo 1.5", "echo 5", "echo false", "echo array"]);
    }

    #[test]
    fn std_includes_are_validated() {
        let expanded = expand_includes(
            "#include std::vector\n#include std::io::{File, Path}\n#include std::exception::{Result, Option}\necho hi;\n",
            None,
        )
        .unwrap();
        assert!(expanded.contains("echo hi"));
        let err = expand_includes("#include std::nope\n", None).unwrap_err();
        assert!(err.to_string().contains("unknown standard module"), "{err}");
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
        let program = parse(&expanded).unwrap();
        let mut runner = MockRunner::default();
        execute(&program, &mut runner).unwrap();
        assert_eq!(runner.calls, vec!["echo 42"]);

        let err = expand_includes("#include super::missing\n", Some(&dir)).unwrap_err();
        assert!(err.to_string().contains("cannot read module `missing`"), "{err}");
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
    fn match_destructures_result_and_option() {
        let calls = run_program(
            "fn check [n] {
  if [ $n > 0 ] { return Ok($n * 10); }
  return Err(\"negative\");
}
set a = check(4);
match [ $a ] {
  case Ok(v) { echo ok $v; }
  case Err(e) { echo err $e; }
}
set b = check(-1);
match [ $b ] {
  case Ok(v) { echo ok $v; }
  case Err(e) { echo err $e; }
}
set o = Some(7);
match [ $o ] {
  case Some(v) { echo some $v; }
  case None { echo none; }
}
set n = None;
match [ $n ] {
  case Some(v) { echo some $v; }
  case None { echo none; }
}
match [ 3 ] {
  case 1 { echo one; }
  case 3 { echo three; }
  else { echo other; }
}
match [ 99 ] {
  case 1 { echo one; }
  else { echo fallback; }
}
",
        )
        .unwrap();
        assert_eq!(
            calls,
            vec![
                "echo ok 40",
                "echo err negative",
                "echo some 7",
                "echo none",
                "echo three",
                "echo fallback"
            ]
        );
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
            vec!["echo true", "echo false", "echo 12", "echo [12, 34]", "echo a#b#c"]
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
}
