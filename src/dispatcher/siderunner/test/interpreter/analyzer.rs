use super::*;

fn rules(source: &str) -> Vec<(&'static str, usize)> {
    let program = parse(source).unwrap();
    analyze(&program)
        .into_iter()
        .map(|warning| (warning.rule, warning.line))
        .collect()
}

#[test]
fn analyzer_flags_unchecked_unwrap() {
    let warnings = rules("set r = Ok(1);\nset v = r.unwrap();\n");
    assert_eq!(warnings, vec![("unwrap", 2)]);
}

#[test]
fn analyzer_accepts_guarded_unwrap() {
    assert!(rules("set r = Ok(1);\nif [ r.is_ok() ] {\n    set v = r.unwrap();\n}\n").is_empty());
    assert!(rules("fn f [] {\n    set r = Err(\"x\");\n    if [ r.is_err() ] {\n        return 0;\n    }\n    return r.unwrap();\n}\n").is_empty());
    assert!(rules("set r = Ok(1);\nmatch [ $r ] {\n    case Ok(value) { print($value); }\n    case Err(error) { print($error); }\n}\n").is_empty());
}

#[test]
fn analyzer_flags_unchecked_conversions() {
    assert_eq!(rules("set x = int(input(\"n: \"));\n"), vec![("conversion", 1)]);
    assert_eq!(rules("set text = \"abc\";\nset x = int($text);\n"), vec![("conversion", 2)]);
    assert_eq!(rules("set x = int(\"abc\");\n"), vec![("conversion", 1)]);
    assert!(rules("set x = int(\"42\");\nset y = float(3.5);\nset z = try_int(\"abc\");\n").is_empty());
}

#[test]
fn analyzer_flags_unchecked_division() {
    assert_eq!(rules("set x = 10 / 0;\n"), vec![("division", 1)]);
    assert_eq!(rules("set b = 2;\nset x = 10 / $b;\n"), vec![("division", 2)]);
    assert!(rules("fn f [a; b] {\n    if [ $b == 0 ] {\n        return Err(\"zero\");\n    }\n    return Ok($a / $b);\n}\n").is_empty());
    assert!(rules("set x = 10 / 2;\n").is_empty());
}

#[test]
fn analyzer_flags_file_read_without_exists() {
    assert_eq!(
        rules("set f = File(\"a.txt\", \"r\");\nset text = f.read();\n"),
        vec![("file", 2)]
    );
    assert!(
        rules("if [ exists(\"a.txt\") ] {\n    set f = File(\"a.txt\", \"r\");\n    set text = f.read();\n}\n")
            .is_empty()
    );
}

#[test]
fn analyzer_flags_unreachable_code() {
    assert_eq!(
        rules("fn f [] {\n    return 1;\n    print(\"never\");\n}\n"),
        vec![("unreachable", 3)]
    );
}

#[test]
fn try_catch_handles_runtime_errors() {
    let calls = run_program(
        "set x = 0;\n\
         try {\n\
             set y = 1 / $x;\n\
             echo never;\n\
         } catch [e] {\n\
             echo caught $e;\n\
         }\n\
         try {\n\
             set r = Err(\"boom\");\n\
             set u = $r.unwrap();\n\
             echo $u;\n\
         } catch [e] {\n\
             echo unwrap $e;\n\
         }\n\
         echo after\n",
    )
    .unwrap();
    assert_eq!(
        calls,
        vec![
            "echo caught division by zero",
            "echo unwrap unwrap on Err(boom)",
            "echo after"
        ]
    );
}

#[test]
fn try_catch_does_not_swallow_return_and_catches_callees() {
    let calls = run_program(
        "fn boom [] {\n\
             return 1 / 0;\n\
         }\n\
         fn early [] {\n\
             try {\n\
                 return 42;\n\
             } catch [e] {\n\
                 return 0;\n\
             }\n\
         }\n\
         try {\n\
             set b = boom();\n\
             echo $b;\n\
         } catch [e] {\n\
             echo outer $e;\n\
         }\n\
         set v = early();\n\
         echo $v\n",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo outer division by zero", "echo 42"]);
}

#[test]
fn try_int_and_try_float_return_options() {
    let calls = run_program(
        "set a = try_int(\"42\");\n\
         set b = try_int(\"abc\");\n\
         if [ a.is_some() ] {\n\
             set v = $a.unwrap();\n\
             echo $v;\n\
         }\n\
         if [ b.is_none() ] { echo none; }\n\
         set c = try_float(\"3.5\");\n\
         if [ c.is_some() ] {\n\
             set v = $c.unwrap();\n\
             echo $v;\n\
         }\n\
         set d = try_float(5);\n\
         if [ d.is_some() ] {\n\
             set w = $d.unwrap();\n\
             echo $w;\n\
         }\n",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo 42", "echo none", "echo 3.5", "echo 5.0"]);
}
