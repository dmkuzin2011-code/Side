use super::*;

static CWD_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn side_namespace_exposes_project_and_runs_tasks() {
    let _guard = CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("side-automation-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    std::fs::write(
        dir.join("scripts").join("main.toml"),
        "[settings]
write_on = false

[[script]]
name = \"greet\"
file = \"greet.side\"
args = [\"from-task\"]

[[script]]
name = \"tool\"
bin = \"cargo\"
args = [\"--version\"]
",
    )
    .unwrap();
    std::fs::write(
        dir.join("scripts").join("greet.side"),
        "print(\"greet:\", $args[0]);\n",
    )
    .unwrap();

    let previous = std::env::current_dir().unwrap();
    std::env::set_current_dir(&dir).unwrap();
    let result = run_program(
        "set tasks = side::tasks();
if [ tasks.contains(\"greet\") ] { echo has-greet; }
set greet = $tasks[\"greet\"];
set file = $greet[\"file\"];
echo $file;
set project = side::project();
set dir = $project[\"dir\"];
if [ $dir.contains(\"side-automation-test\") ] { echo dir-ok; }
set code = side::task(\"greet\");
echo \"code:\" $code;
",
    );
    let unknown = run_program("set code = side::task(\"missing\");\n");
    std::env::set_current_dir(previous).unwrap();

    let calls = result.unwrap();
    assert_eq!(
        calls,
        vec![
            "echo has-greet",
            "echo greet.side",
            "echo dir-ok",
            "echo code: 0"
        ]
    );
    let err = unknown.unwrap_err();
    assert!(err.contains("not found"), "{err}");

    let _ = std::fs::remove_dir_all(&dir);
}
