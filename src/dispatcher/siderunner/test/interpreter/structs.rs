use super::*;

#[test]
fn struct_constructor_initializes_fields_and_defaults() {
    let calls = run_program(
        "struct Point {\n\
           set x = 0\n\
           set y = 0\n\
         }\n\
         set p = Point(1, 2)\n\
         set q = Point()\n\
         set a = $p.x\n\
         set b = $p.y\n\
         set c = $q.x\n\
         set d = $q.y\n\
         echo $a $b $c $d\n\
         set kind = typeof($p)\n\
         set text = str($p)\n\
         echo $kind\n\
         echo $text\n",
    )
    .unwrap();
    assert_eq!(
        calls,
        vec!["echo 1 2 0 0", "echo Point", "echo Point { x: 1, y: 2 }"]
    );
}

#[test]
fn struct_methods_mutate_self_and_support_explicit_calls() {
    let calls = run_program(
        "struct Point {\n\
           set x = 0\n\
           set y = 0\n\
         }\n\
         fn Point::move [self; dx; dy] {\n\
           set self.x = self.x + $dx\n\
           set self.y = self.y + $dy\n\
           return self\n\
         }\n\
         fn Point::describe [self] {\n\
           return f\"Point({self.x}, {self.y})\"\n\
         }\n\
         set p = Point(1, 2)\n\
         set moved = p.move(3, 4)\n\
         set d1 = p.describe()\n\
         set d2 = $moved.describe()\n\
         set same = $p == $moved\n\
         Point::move($p, 1, 1)\n\
         set d3 = p.describe()\n\
         echo $d1\n\
         echo $d2\n\
         echo $same\n\
         echo $d3\n",
    )
    .unwrap();
    assert_eq!(
        calls,
        vec![
            "echo Point(4, 6)",
            "echo Point(4, 6)",
            "echo true",
            "echo Point(5, 7)",
        ]
    );
}

#[test]
fn structs_are_references_and_work_in_collections() {
    let calls = run_program(
        "struct Point {\n\
           set x = 0\n\
           set y = 0\n\
         }\n\
         struct Line {\n\
           set start = Point()\n\
           set end = Point()\n\
         }\n\
         set p = Point(1, 2)\n\
         set alias = $p\n\
         set alias.x = 10\n\
         set v = Vec[$p]\n\
         set v[0].y = 20\n\
         set line = Line(Point(1, 1), Point(2, 2))\n\
         set line.end.x = 9\n\
         set lx = $line.end.x\n\
         set px = $p.x\n\
         set py = $p.y\n\
         echo $px $py $lx\n",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo 10 20 9"]);
}

#[test]
fn struct_defaults_are_evaluated_per_instance() {
    let calls = run_program(
        "struct Bag {\n\
           set items = Vec[]\n\
         }\n\
         set a = Bag()\n\
         set b = Bag()\n\
         a.items.append(1)\n\
         set la = len($a.items)\n\
         set lb = len($b.items)\n\
         echo $la $lb\n",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo 1 0"]);
}

#[test]
fn struct_fields_without_defaults_start_as_null() {
    let calls = run_program(
        "struct Empty {\n\
           set value\n\
         }\n\
         set e = Empty()\n\
         set kind = typeof($e.value)\n\
         echo $kind\n",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo null"]);
}

#[test]
fn struct_errors_are_reported() {
    let missing_field = run_program(
        "struct P {\n\
           set x = 0\n\
         }\n\
         set p = P()\n\
         set y = $p.z\n",
    )
    .unwrap_err();
    assert!(missing_field.contains("has no field `z`"), "{missing_field}");

    let missing_write = run_program(
        "struct P {\n\
           set x = 0\n\
         }\n\
         set p = P()\n\
         set p.z = 1\n",
    )
    .unwrap_err();
    assert!(missing_write.contains("has no field `z`"), "{missing_write}");

    let too_many = run_program(
        "struct P {\n\
           set x = 0\n\
         }\n\
         set p = P(1, 2)\n",
    )
    .unwrap_err();
    assert!(too_many.contains("expects at most 1 field"), "{too_many}");

    let missing_method = run_program(
        "struct P {\n\
           set x = 0\n\
         }\n\
         set p = P()\n\
         p.fly()\n",
    )
    .unwrap_err();
    assert!(missing_method.contains("has no method `fly`"), "{missing_method}");
}

#[test]
fn struct_methods_require_self_to_be_registered() {
    let err = run_program(
        "struct P {\n\
           set x = 0\n\
         }\n\
         fn P::value [x] {\n\
           return $x\n\
         }\n\
         set p = P()\n\
         p.value()\n",
    )
    .unwrap_err();
    assert!(err.contains("has no method `value`"), "{err}");

    let calls = run_program(
        "struct P {\n\
           set x = 0\n\
         }\n\
         fn P::value [x] {\n\
           return $x\n\
         }\n\
         set value = P::value(7)\n\
         echo $value\n",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo 7"]);
}

#[test]
fn analyzer_checks_struct_defaults_and_methods() {
    let program = parse(
        "struct Bad {\n\
           set x = int(\"abc\")\n\
         }\n\
         fn Bad::read [self] {\n\
           return int(\"nope\")\n\
         }\n",
    )
    .unwrap();
    let warnings: Vec<_> = analyze(&program)
        .into_iter()
        .map(|warning| warning.rule)
        .collect();
    assert_eq!(warnings, vec!["conversion", "conversion"]);
}

#[test]
fn formatter_keeps_structs_and_methods_runnable() {
    let source = "struct Point {\nset x = 0\nset y = 0\n}\nfn Point::describe [self] {\nreturn f\"Point({self.x}, {self.y})\"\n}\nset p = Point(1, 2)\nprint(p.describe())\n";
    let formatted = format_source(source, &FormatOptions::default());
    assert!(formatted.contains("struct Point {"), "{formatted}");
    assert!(formatted.contains("fn Point::describe [self]"), "{formatted}");
    let program = parse(&formatted).unwrap_or_else(|e| panic!("{e}\n{formatted}"));
    let mut runner = MockRunner::default();
    execute(&program, &mut runner).unwrap();
}
