#!/usr/bin/env python3
"""Compare the Side interpreter with CPython on the same microbenchmarks.

Build the release binary first, then run the comparison:

    cargo build --release
    python benches/compare.py
    uv run python benches/compare.py --iters 15
    python benches/compare.py --side target/release/side --python python3

Each workload runs inside one process `repeat` times; process startup is
measured separately (empty script) and subtracted, so the numbers are the
interpreter time per run.
"""

import argparse
import os
import statistics
import subprocess
import sys
import tempfile
import time

SIDE_WORKLOADS = {
    "arith_loop_50k": (
        """
set i = 0;
while [ $i < 50000 ] {
    set i = $i + 1;
}
""",
        30,
    ),
    "fib_20": (
        """
fn fib [n] {
    if [ $n < 2 ] { return $n; }
    return fib($n - 1) + fib($n - 2);
}
set result = fib(20);
""",
        20,
    ),
    "fn_call_10k": (
        """
fn bump [x] {
    return $x + 1;
}
set value = 0;
for [ set i in 10000 ] {
    set value = bump($value);
}
""",
        30,
    ),
    "vec_push_5k": (
        """
set items = Vec[];
for [ set i in 5000 ] {
    items.append($i);
}
""",
        100,
    ),
    "dict_set_2k": (
        """
set table = ();
for [ set i in 2000 ] {
    set key = "k$i";
    set table[$key] = $i;
}
""",
        50,
    ),
    "string_build_2k": (
        """
set text = "";
for [ set i in 2000 ] {
    set text = $text + "x";
}
""",
        50,
    ),
}

PYTHON_WORKLOADS = {
    "arith_loop_50k": """
i = 0
while i < 50000:
    i = i + 1
""",
    "fib_20": """
def fib(n):
    if n < 2:
        return n
    return fib(n - 1) + fib(n - 2)

result = fib(20)
""",
    "fn_call_10k": """
def bump(x):
    return x + 1

value = 0
for i in range(10000):
    value = bump(value)
""",
    "vec_push_5k": """
items = []
for i in range(5000):
    items.append(i)
""",
    "dict_set_2k": """
table = {}
for i in range(2000):
    table[f"k{i}"] = i
""",
    "string_build_2k": """
text = ""
for i in range(2000):
    text = text + "x"
""",
}


def default_side() -> str:
    exe = "side.exe" if os.name == "nt" else "side"
    candidate = os.path.join("target", "release", exe)
    if os.path.exists(candidate):
        return candidate
    return "side"


def run_once(command, cwd):
    start = time.perf_counter()
    try:
        subprocess.run(
            command,
            cwd=cwd,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            check=True,
        )
    except FileNotFoundError:
        print(f"error: command not found: {command[0]}", file=sys.stderr)
        print("build the release binary first: cargo build --release", file=sys.stderr)
        raise SystemExit(1)
    except subprocess.CalledProcessError as error:
        print(f"error: {command[0]} failed with exit code {error.returncode}", file=sys.stderr)
        raise SystemExit(1)
    return (time.perf_counter() - start) * 1000.0


def measure(command, cwd, iters):
    for _ in range(2):
        run_once(command, cwd)
    samples = [run_once(command, cwd) for _ in range(iters)]
    return statistics.median(samples)


def repeat_source(source, repeat):
    return "".join(source for _ in range(repeat))


def main():
    parser = argparse.ArgumentParser(description="Side vs CPython microbenchmarks")
    parser.add_argument("--side", default=default_side(), help="path to the side binary")
    parser.add_argument("--python", default=sys.executable, help="python interpreter to compare with")
    parser.add_argument("--iters", type=int, default=7, help="measured runs per workload")
    args = parser.parse_args()

    with tempfile.TemporaryDirectory(prefix="side-compare-") as workdir:
        side_empty = os.path.join(workdir, "empty.side")
        py_empty = os.path.join(workdir, "empty.py")
        with open(side_empty, "w", encoding="utf-8") as handle:
            handle.write("set x = 1;\n")
        with open(py_empty, "w", encoding="utf-8") as handle:
            handle.write("x = 1\n")

        side_startup = measure([args.side, "run", side_empty], workdir, args.iters)
        py_startup = measure([args.python, py_empty], workdir, args.iters)

        print(
            f"side: {args.side}  python: {args.python}  iters: {args.iters}"
        )
        print(f"startup: side {side_startup:.1f} ms, python {py_startup:.1f} ms")
        print()
        print(f"{'benchmark':<20} {'side ms':>10} {'python ms':>10} {'side/python':>12}")
        print("-" * 56)

        ratios = []
        for name, (side_source, repeat) in SIDE_WORKLOADS.items():
            side_file = os.path.join(workdir, f"{name}.side")
            py_file = os.path.join(workdir, f"{name}.py")
            with open(side_file, "w", encoding="utf-8") as handle:
                handle.write(repeat_source(side_source, repeat))
            with open(py_file, "w", encoding="utf-8") as handle:
                handle.write(repeat_source(PYTHON_WORKLOADS[name], repeat))

            side_total = measure([args.side, "run", side_file], workdir, args.iters)
            py_total = measure([args.python, py_file], workdir, args.iters)
            side_ms = max(0.0, side_total - side_startup) / repeat
            py_ms = max(0.0, py_total - py_startup) / repeat
            ratio = side_ms / py_ms if py_ms > 0 else float("inf")
            ratios.append(ratio)
            print(f"{name:<20} {side_ms:>10.2f} {py_ms:>10.2f} {ratio:>11.2f}x")

        if ratios:
            geometric = statistics.geometric_mean(ratios)
            print("-" * 56)
            print(f"{'geometric mean':<20} {'':>10} {'':>10} {geometric:>11.2f}x")


if __name__ == "__main__":
    main()
