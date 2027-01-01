use super::*;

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
fn unary_minus_without_space_negates_values_and_calls() {
    let calls = run_program(
        "set x = 5\n\
         set a = -$x\n\
         echo $a\n\
         set f = 2.5\n\
         set b = -$f * 2.0\n\
         echo $b\n\
         set n = -5\n\
         echo $n\n\
         fn two [] {\n\
         return 2\n\
         }\n\
         set c = -two()\n\
         echo $c\n\
         set label = \"a-$x\"\n\
         echo $label\n",
    )
    .unwrap();
    assert_eq!(
        calls,
        vec!["echo -5", "echo -5.0", "echo -5", "echo -2", "echo a-5"]
    );
}

#[test]
fn integer_literals_accept_hex_binary_octal_and_underscores() {
    let calls = run_program(
        "set a = 0x10\n\
         set b = 0xFF\n\
         set c = 0b1010\n\
         set d = 0o17\n\
         set e = 1_000_000\n\
         set f = -0x10\n\
         set g = 0xFFFFFFFFFFFFFFFF\n\
         echo $a $b $c $d $e $f $g\n\
         set h = 1_000.5\n\
         echo $h\n\
         set mask = 0x10CF0000\n\
         set depth = 0x0B71\n\
         echo $mask $depth\n",
    )
    .unwrap();
    assert_eq!(
        calls,
        vec![
            "echo 16 255 10 15 1000000 -16 -1",
            "echo 1000.5",
            "echo 282001408 2929"
        ]
    );

    let err = parse("set x = 0xZZ;\n").unwrap_err();
    assert!(
        err.to_string().contains("invalid integer literal `0xZZ`"),
        "{err}"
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
        vec!["echo Hello, World!", "echo Hello, World", "echo strings"]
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
        run_program_with("set user = $(whoami)\necho \"user: $user\"\n", 0, "root\n").unwrap();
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
        vec![
            "echo 10", "echo 20", "echo 1", "echo 2", "echo k", "echo a", "echo b"
        ]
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
        vec![
            "echo 1",
            "echo 3",
            "echo true",
            "echo 0",
            "echo 2",
            "echo [b, c]"
        ]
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
    let calls =
        run_program("set r = twice(21);\necho $r;\nfn twice [n] { return $n * 2; }\n").unwrap();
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
        vec![
            "echo statuses",
            "echo 5",
            "echo -1",
            "echo some",
            "echo none",
            "echo 7"
        ]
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
    assert_eq!(
        calls,
        vec!["echo 42", "echo 1.5", "echo 5", "echo false", "echo array"]
    );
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
fn chr_and_ord_convert_code_points() {
    let calls = run_program(
        "set a = chr(65);
set b = ord(\"A\");
set c = chr(ord(\"z\"));
echo $a $b $c;
",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo A 65 z"]);
    let err = run_program("set x = chr(-1);\n").unwrap_err();
    assert!(err.contains("invalid Unicode code point"), "{err}");
}

#[test]
fn method_calls_chain_after_calls_and_indexing() {
    let calls = run_program(
        "set r = Err(\"boom\");
set fallback = r.err().unwrap_or(\"none\");
echo $fallback;
set text = \"  hi  \";
set upper = text.strip().upper();
echo $upper;
set second = \"a,b,c\".split(\",\")[1].upper();
echo $second;
set data = (\"list\": [10, 20]);
set item = data[\"list\"][1];
echo $item;
",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo boom", "echo HI", "echo B", "echo 20"]);
}

#[test]
fn exists_checks_paths() {
    let dir = std::env::temp_dir().join(format!("side-exists-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let present = dir.join("present.txt");
    std::fs::write(&present, "x").unwrap();
    let present = present.to_string_lossy().replace('\\', "/");
    let missing = dir.join("missing.txt").to_string_lossy().replace('\\', "/");
    let calls = run_program(&format!(
        "if [ exists(\"{present}\") ] {{ echo yes; }}\nif [ exists(\"{missing}\") ] {{ echo bad; }}\n"
    ))
    .unwrap();
    assert_eq!(calls, vec!["echo yes"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn call_invokes_functions_by_name() {
    let calls = run_program(
        "fn add [a; b] {\n\
           return $a + $b;\n\
         }\n\
         fn greet [name] {\n\
           return \"hi \" + $name;\n\
         }\n\
         set sum = call(\"add\", 2, 3);\n\
         set message = call(\"greet\", \"rose\");\n\
         echo $sum $message;\n",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo 5 hi rose"]);
}

#[test]
fn call_reports_unknown_functions_and_bad_names() {
    let err = run_program("call(\"missing\");\n").unwrap_err();
    assert!(err.contains("unknown function `missing`"), "{err}");
    let err = run_program("call(42);\n").unwrap_err();
    assert!(err.contains("call expects a function name string"), "{err}");
}
