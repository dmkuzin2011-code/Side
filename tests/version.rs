use std::process::Command;

#[test]
fn version_output_is_plain_text() {
    let output = Command::new(env!("CARGO_BIN_EXE_side"))
        .arg("--version")
        .output()
        .expect("run side --version");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.trim().starts_with("side v"),
        "unexpected version output: {stdout:?}"
    );
    assert!(
        !stdout.contains('\u{1b}'),
        "version must not contain ANSI escape sequences: {stdout:?}"
    );
}
