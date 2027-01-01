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
fn workers_share_structs_and_synchronize_with_mutex() {
    let calls = run_program(
        "struct Counter {\n\
           set value = 0\n\
         }\n\
         fn bump [counter; lock; times; done] {\n\
           set i = 0\n\
           while [ $i < $times ] {\n\
             lock.lock()\n\
             set counter.value = counter.value + 1\n\
             lock.unlock()\n\
             set i = $i + 1\n\
           }\n\
           done.send(true)\n\
         }\n\
         set counter = Counter(0)\n\
         set lock = mutex()\n\
         set done = channel(2)\n\
         go bump($counter, $lock, 500, $done)\n\
         go bump($counter, $lock, 500, $done)\n\
         done.receive()\n\
         done.receive()\n\
         set total = $counter.value\n\
         echo $total\n",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo 1000"]);
}

#[test]
fn channel_and_worker_share_lists_by_reference() {
    let calls = run_program(
        "fn collect [items; ch] {\n\
           items.append(1)\n\
           items.append(2)\n\
           ch.send($items)\n\
         }\n\
         set items = Vec[0]\n\
         set ch = channel(1)\n\
         go collect($items, $ch)\n\
         set received = ch.receive().unwrap()\n\
         received.append(3)\n\
         set left = len($items)\n\
         set right = len($received)\n\
         echo $left $right\n",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo 4 4"]);
}

#[test]
fn mutex_supports_try_lock_is_locked_and_unlock() {
    let calls = run_program(
        "set lock = mutex()\n\
         set first = lock.try_lock()\n\
         set second = lock.try_lock()\n\
         set locked = lock.is_locked()\n\
         lock.unlock()\n\
         set third = lock.try_lock()\n\
         lock.unlock()\n\
         set final = lock.is_locked()\n\
         echo $first $second $locked $third $final\n",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo true false true true false"]);
}

#[test]
fn mutex_and_shared_values_can_be_sent_over_channels() {
    let calls = run_program(
        "set ch = channel(1)\n\
         set lock = mutex()\n\
         ch.send($lock)\n\
         set received = ch.receive().unwrap()\n\
         set same = $received == $lock\n\
         set acquired = received.try_lock()\n\
         lock.unlock()\n\
         echo $same $acquired\n",
    )
    .unwrap();
    assert_eq!(calls, vec!["echo true true"]);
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
