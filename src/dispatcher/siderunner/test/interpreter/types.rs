use super::*;

#[test]
fn typed_int_constructors_wrap_and_report_type() {
    let calls = run_program(
        "set a = int8(200);
set b = uint8(300);
set c = int16(70000);
set ta = typeof($a);
set tb = typeof($b);
set tc = typeof($c);
echo $a $b $c;
echo $ta $tb $tc;
",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo -56 44 4464", "echo int8 uint8 int16"]);
}

#[test]
fn typed_int_arithmetic_promotes_and_wraps() {
    let calls = run_program(
        "set a = int8(100) + int8(100);
set b = int8(100) + int16(100);
set c = uint8(250) + uint8(10);
set d = int8(5) + 10;
set ta = typeof($a);
set tb = typeof($b);
set tc = typeof($c);
set td = typeof($d);
echo $a $b $c $d;
echo $ta $tb $tc $td;
",
    )
    .unwrap();
    assert_eq!(
        calls,
        vec!["echo -56 200 4 15", "echo int8 int16 uint8 int64"]
    );
}

#[test]
fn typed_int_comparison_and_conversions() {
    let calls = run_program(
        "if [ int8(5) == 5 ] { echo eq; }
if [ uint8(200) > int8(100) ] { echo gt; }
set plain = int(uint16(65000));
set plain_type = typeof($plain);
set text = str(int64(42));
echo $plain $plain_type $text;
",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo eq", "echo gt", "echo 65000 int 42"]);
}

#[test]
fn float32_is_a_separate_type() {
    let calls = run_program(
        "set f = float32(0.5);
set g = $f + float32(0.25);
set h = $f + 0.25;
set tf = typeof($f);
set tg = typeof($g);
set th = typeof($h);
echo $tf $tg $th;
echo $g $h;
",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo float32 float32 float", "echo 0.75 0.75"]);
}

#[test]
fn typed_division_by_zero_is_a_runtime_error() {
    let err = run_program("set x = int32(10) / int32(0);\n").unwrap_err();
    assert!(err.contains("division by zero"), "{err}");
}
