use super::*;

#[test]
fn worker_and_channel_roundtrip() {
    let calls = run_program(
        "fn worker [ch] {\n\
           set msg = $ch.receive()\n\
           if [ msg.is_some() ] {\n\
             $ch.send(\"pong: \" + msg.unwrap())\n\
           }\n\
         }\n\
         set ch = channel()\n\
         go worker($ch)\n\
         $ch.send(\"ping\")\n\
         set reply = $ch.receive()\n\
         set text = $reply.unwrap()\n\
         echo $text\n",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo pong: ping"]);
}

#[test]
fn buffered_channel_supports_try_send_try_receive_and_close() {
    let calls = run_program(
        "set ch = channel(2)\n\
         set a = $ch.try_send(1)\n\
         set b = $ch.try_send(2)\n\
         set c = $ch.try_send(3)\n\
         set size = $ch.len()\n\
         set first = $ch.try_receive().unwrap()\n\
         set second = $ch.receive().unwrap()\n\
         $ch.close()\n\
         set closed = $ch.is_closed()\n\
         set empty = $ch.receive().is_none()\n\
         echo $a $b $c $size $first $second $closed $empty\n",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo true true false 2 1 2 true true"]);
}

#[test]
fn send_on_closed_channel_fails() {
    let err = run_program(
        "set ch = channel(1)\n\
         $ch.close()\n\
         $ch.send(1)\n",
    )
    .unwrap_err();
    assert!(err.contains("send on closed channel"), "{err}");
}

#[test]
fn workers_can_send_structs_and_nested_values() {
    let calls = run_program(
        "struct Point {\n\
           set x = 0\n\
           set y = 0\n\
         }\n\
         fn compute [out; n] {\n\
           set p = Point($n, $n * 2)\n\
           out.send($p)\n\
         }\n\
         set results = channel(4)\n\
         go compute($results, 1)\n\
         go compute($results, 2)\n\
         go compute($results, 3)\n\
         set total = 0\n\
         for [ set i in 0 .. 3 ] {\n\
           set p = results.receive().unwrap()\n\
           set total = $total + $p.y\n\
         }\n\
         echo $total\n",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo 12"]);
}

#[test]
fn worker_close_ends_receive_loop() {
    let calls = run_program(
        "fn producer [ch] {\n\
           ch.send(1)\n\
           ch.send(2)\n\
           ch.close()\n\
         }\n\
         set ch = channel()\n\
         go producer($ch)\n\
         set sum = 0\n\
         while [ true ] {\n\
           set item = ch.receive()\n\
           if [ item.is_none() ] {\n\
             break\n\
           }\n\
           set sum = $sum + item.unwrap()\n\
         }\n\
         echo $sum\n",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo 3"]);
}

#[test]
fn worker_errors_surface_when_script_finishes() {
    let err = run_program(
        "fn bad [] {\n\
           set x = int(\"abc\")\n\
         }\n\
         go bad()\n",
    )
    .unwrap_err();
    assert!(err.contains("worker `bad` failed"), "{err}");
    assert!(err.contains("cannot convert `abc` to int"), "{err}");
}

#[test]
fn non_transferable_values_cannot_be_sent() {
    let err = run_program(
        "set ch = channel(1)\n\
         set f = File(\"x.txt\", \"w\")\n\
         $ch.send($f)\n",
    )
    .unwrap_err();
    assert!(err.contains("cannot send file"), "{err}");
}

#[test]
fn go_command_is_not_treated_as_worker() {
    let calls = run_program("go build\n").unwrap();
    assert_eq!(calls, vec!["go build"]);
}

#[test]
fn analyzer_checks_worker_arguments() {
    let program = parse("go worker(int(\"abc\"))\n").unwrap();
    let warnings: Vec<_> = analyze(&program)
        .into_iter()
        .map(|warning| warning.rule)
        .collect();
    assert_eq!(warnings, vec!["conversion"]);
}

#[test]
fn formatter_keeps_go_and_channels_runnable() {
    let source = "fn worker [ch] {\nset v = ch.receive()\n}\nset ch = channel()\ngo worker($ch)\n$ch.close()\n";
    let formatted = format_source(source, &FormatOptions::default());
    assert!(formatted.contains("go worker($ch)"), "{formatted}");
    let program = parse(&formatted).unwrap_or_else(|e| panic!("{e}\n{formatted}"));
    let mut runner = MockRunner::default();
    execute(&program, &mut runner).unwrap();
}
