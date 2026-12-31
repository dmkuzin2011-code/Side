use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// What to do when a managed process exits
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RestartPolicy {
    #[default]
    Never,
    OnFailure,
    Always,
}

impl RestartPolicy {
    pub fn name(self) -> &'static str {
        match self {
            RestartPolicy::Never => "never",
            RestartPolicy::OnFailure => "on-failure",
            RestartPolicy::Always => "always",
        }
    }
}

/// One process from `scripts/processes.toml`
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessSpec {
    pub name: String,
    #[serde(default)]
    pub bin: Option<String>,
    #[serde(default)]
    pub file: Option<PathBuf>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub cwd: Option<PathBuf>,
    #[serde(default)]
    pub restart: RestartPolicy,
    /// Maximum restarts; `0` means unlimited
    #[serde(default)]
    pub restart_limit: u32,
}

impl ProcessSpec {
    /// Human-readable command line for `side ps`
    pub fn command_line(&self) -> String {
        let program = match (&self.bin, &self.file) {
            (Some(bin), _) => bin.clone(),
            (None, Some(file)) => format!("side run {}", file.display()),
            _ => "?".to_string(),
        };
        if self.args.is_empty() {
            program
        } else {
            format!("{program} {}", self.args.join(" "))
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ProcessManifest {
    #[serde(default)]
    pub process: Vec<ProcessSpec>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessStatus {
    pub name: String,
    pub pid: Option<u32>,
    pub running: bool,
    pub restart: RestartPolicy,
    pub command: String,
}

pub fn manifest_path() -> PathBuf {
    PathBuf::from("scripts").join("processes.toml")
}

pub fn state_dir() -> PathBuf {
    PathBuf::from(".side")
}

/// Marker file created by `side down` so a running supervisor stops restarting children
pub fn stop_file(state: &Path) -> PathBuf {
    state.join("stop")
}

pub fn supervisor_pid_path(state: &Path) -> PathBuf {
    state.join("supervisor.pid")
}

/// Pid of the running `side up` supervisor, when it is alive
pub fn supervisor_pid(state: &Path) -> Option<u32> {
    let pid = fs::read_to_string(supervisor_pid_path(state))
        .ok()
        .and_then(|text| text.trim().parse::<u32>().ok())?;
    if is_pid_alive(pid) { Some(pid) } else { None }
}

pub fn logs_dir(state: &Path) -> PathBuf {
    state.join("logs")
}

pub fn pids_dir(state: &Path) -> PathBuf {
    state.join("pids")
}

pub fn log_path(state: &Path, name: &str) -> PathBuf {
    logs_dir(state).join(format!("{name}.log"))
}

pub fn pid_path(state: &Path, name: &str) -> PathBuf {
    pids_dir(state).join(format!("{name}.pid"))
}

pub fn validate_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("process name must not be empty".into());
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(format!(
            "invalid process name `{name}`: use letters, digits, `_` or `-`"
        ));
    }
    Ok(())
}

pub fn validate(specs: &[ProcessSpec]) -> Result<(), String> {
    let mut seen = std::collections::HashSet::new();
    for spec in specs {
        validate_name(&spec.name)?;
        if spec.bin.is_none() && spec.file.is_none() {
            return Err(format!(
                "process `{}` has neither `bin` nor `file`",
                spec.name
            ));
        }
        if !seen.insert(spec.name.clone()) {
            return Err(format!("duplicate process name: {}", spec.name));
        }
    }
    Ok(())
}

pub fn parse_manifest(content: &str) -> Result<Vec<ProcessSpec>, String> {
    let manifest: ProcessManifest = toml::from_str(content).map_err(|e| e.to_string())?;
    validate(&manifest.process)?;
    Ok(manifest.process)
}

pub fn load_manifest(path: &Path) -> Result<Vec<ProcessSpec>, String> {
    let content =
        fs::read_to_string(path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    parse_manifest(&content).map_err(|e| format!("failed to parse {}: {e}", path.display()))
}

/// Resolves a `.side` process file: absolute or existing paths as-is, then `scripts/`
pub fn resolve_process_file(file: &Path) -> Result<PathBuf, String> {
    if file.is_absolute() || file.exists() {
        return Ok(file.to_path_buf());
    }
    let candidate = PathBuf::from("scripts").join(file);
    if candidate.exists() {
        return Ok(candidate);
    }
    Err(format!("process file not found: {}", file.display()))
}

pub fn write_pid(state: &Path, name: &str, pid: u32) -> Result<(), String> {
    let dir = pids_dir(state);
    fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    fs::write(pid_path(state, name), pid.to_string())
        .map_err(|e| format!("write pid file for `{name}`: {e}"))
}

pub fn read_pid(state: &Path, name: &str) -> Option<u32> {
    fs::read_to_string(pid_path(state, name))
        .ok()
        .and_then(|text| text.trim().parse::<u32>().ok())
}

pub fn remove_pid(state: &Path, name: &str) {
    let _ = fs::remove_file(pid_path(state, name));
}

/// Whether a process with this pid is currently alive
pub fn is_pid_alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        let filter = format!("PID eq {pid}");
        let output = Command::new("tasklist")
            .args(["/FI", &filter, "/NH"])
            .output();
        match output {
            Ok(output) => {
                let text = String::from_utf8_lossy(&output.stdout);
                text.split_whitespace()
                    .any(|token| token == pid.to_string())
            }
            Err(_) => false,
        }
    }
    #[cfg(not(windows))]
    {
        Command::new("kill")
            .arg("-0")
            .arg(pid.to_string())
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    }
}

fn kill_pid(pid: u32) -> Result<(), String> {
    #[cfg(windows)]
    {
        let status = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| format!("failed to run taskkill: {e}"))?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("taskkill failed for pid {pid}"))
        }
    }
    #[cfg(not(windows))]
    {
        let status = Command::new("kill")
            .arg(pid.to_string())
            .status()
            .map_err(|e| format!("failed to run kill: {e}"))?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("kill failed for pid {pid}"))
        }
    }
}

/// Status of every process in the manifest, based on pid files
pub fn status(state: &Path, specs: &[ProcessSpec]) -> Vec<ProcessStatus> {
    specs
        .iter()
        .map(|spec| {
            let pid = read_pid(state, &spec.name);
            let running = pid.map(is_pid_alive).unwrap_or(false);
            ProcessStatus {
                name: spec.name.clone(),
                pid: if running { pid } else { None },
                running,
                restart: spec.restart,
                command: spec.command_line(),
            }
        })
        .collect()
}

/// Stops processes by name (all manifest processes when `names` is empty).
/// Returns the names that were actually stopped.
pub fn stop(state: &Path, specs: &[ProcessSpec], names: &[String]) -> Result<Vec<String>, String> {
    let targets: Vec<String> = if names.is_empty() {
        specs.iter().map(|spec| spec.name.clone()).collect()
    } else {
        names.to_vec()
    };
    fs::create_dir_all(state).map_err(|e| format!("create {}: {e}", state.display()))?;
    fs::write(stop_file(state), "stop").map_err(|e| format!("write stop marker: {e}"))?;
    if let Some(supervisor) = supervisor_pid(state) {
        for _ in 0..40 {
            if !is_pid_alive(supervisor) {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    let mut stopped = Vec::new();
    for name in targets {
        let Some(pid) = read_pid(state, &name) else {
            continue;
        };
        if is_pid_alive(pid) {
            kill_pid(pid)?;
            stopped.push(name.clone());
        }
        remove_pid(state, &name);
    }
    Ok(stopped)
}

/// Last `lines` lines of a process log
pub fn tail_log(state: &Path, name: &str, lines: usize) -> Result<String, String> {
    let path = log_path(state, name);
    let mut file = File::open(&path).map_err(|e| format!("no log for `{name}`: {e}"))?;
    let length = file.metadata().map(|meta| meta.len()).unwrap_or(0);
    let window = 64 * 1024u64;
    let start = length.saturating_sub(window);
    file.seek(SeekFrom::Start(start))
        .map_err(|e| format!("seek {}: {e}", path.display()))?;
    let mut text = String::new();
    file.read_to_string(&mut text)
        .map_err(|e| format!("read {}: {e}", path.display()))?;
    let all: Vec<&str> = text.lines().collect();
    let skip = all.len().saturating_sub(lines);
    Ok(all[skip..].join("\n"))
}

fn spawn_process(spec: &ProcessSpec) -> Result<Child, String> {
    let mut command = if let Some(bin) = &spec.bin {
        let mut command = Command::new(crate::dispatcher::siderunner::interpreter::resolve_program(bin));
        command.args(&spec.args);
        command
    } else if let Some(file) = &spec.file {
        let path = resolve_process_file(file)?;
        let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
        let mut command = Command::new(exe);
        command.arg("run").arg(&path);
        if !spec.args.is_empty() {
            command.arg("--");
            command.args(&spec.args);
        }
        command
    } else {
        return Err(format!("process `{}` has neither bin nor file", spec.name));
    };
    if let Some(cwd) = &spec.cwd {
        command.current_dir(cwd);
    }
    for (key, value) in &spec.env {
        command.env(key, value);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
        .spawn()
        .map_err(|e| format!("failed to start `{}`: {e}", spec.name))
}

fn open_log(state: &Path, name: &str) -> Result<Arc<Mutex<File>>, String> {
    let dir = logs_dir(state);
    fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path(state, name))
        .map_err(|e| format!("open log for `{name}`: {e}"))?;
    Ok(Arc::new(Mutex::new(file)))
}

fn attach_logs(name: &str, child: &mut Child, log: Arc<Mutex<File>>, stop: Arc<AtomicBool>) {
    let mut readers: Vec<Box<dyn Read + Send>> = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        readers.push(Box::new(stdout));
    }
    if let Some(stderr) = child.stderr.take() {
        readers.push(Box::new(stderr));
    }
    for reader in readers {
        let name = name.to_string();
        let log = log.clone();
        let stop = stop.clone();
        std::thread::spawn(move || {
            let reader = BufReader::new(reader);
            for line in reader.lines() {
                let Ok(line) = line else { break };
                if let Ok(mut file) = log.lock() {
                    let _ = writeln!(file, "{line}");
                    let _ = file.flush();
                }
                if !stop.load(Ordering::SeqCst) {
                    println!("[{name}] {line}");
                }
            }
        });
    }
}

struct Managed {
    spec: ProcessSpec,
    child: Option<Child>,
    log: Arc<Mutex<File>>,
    restarts: u32,
    finished: bool,
}

/// Runs all processes in the foreground, restarting them according to their policy
/// until `stop` is set or every process has finished.
pub fn run_up(specs: &[ProcessSpec], state: &Path, stop: Arc<AtomicBool>) -> Result<(), String> {
    validate(specs)?;
    fs::create_dir_all(pids_dir(state))
        .map_err(|e| format!("create {}: {e}", pids_dir(state).display()))?;

    let mut managed: Vec<Managed> = Vec::with_capacity(specs.len());
    for spec in specs {
        let log = open_log(state, &spec.name)?;
        let mut entry = Managed {
            spec: spec.clone(),
            child: None,
            log,
            restarts: 0,
            finished: false,
        };
        match spawn_process(&entry.spec) {
            Ok(mut child) => {
                write_pid(state, &entry.spec.name, child.id())?;
                attach_logs(
                    &entry.spec.name,
                    &mut child,
                    entry.log.clone(),
                    stop.clone(),
                );
                entry.child = Some(child);
            }
            Err(error) => {
                eprintln!("[side] {error}");
                entry.finished = true;
            }
        }
        managed.push(entry);
    }

    let _ = fs::remove_file(stop_file(state));
    let _ = fs::write(supervisor_pid_path(state), std::process::id().to_string());
    while !stop.load(Ordering::SeqCst)
        && !stop_file(state).exists()
        && managed.iter().any(|entry| !entry.finished)
    {
        for entry in &mut managed {
            if entry.finished {
                continue;
            }
            let Some(child) = entry.child.as_mut() else {
                continue;
            };
            match child.try_wait() {
                Ok(Some(status)) => {
                    remove_pid(state, &entry.spec.name);
                    let code = status.code().unwrap_or(-1);
                    let policy_allows = match entry.spec.restart {
                        RestartPolicy::Never => false,
                        RestartPolicy::OnFailure => code != 0,
                        RestartPolicy::Always => true,
                    };
                    let limit_allows =
                        entry.spec.restart_limit == 0 || entry.restarts < entry.spec.restart_limit;
                    if policy_allows
                        && limit_allows
                        && !stop.load(Ordering::SeqCst)
                        && !stop_file(state).exists()
                    {
                        entry.restarts += 1;
                        std::thread::sleep(Duration::from_millis(200));
                        match spawn_process(&entry.spec) {
                            Ok(mut child) => {
                                write_pid(state, &entry.spec.name, child.id())?;
                                attach_logs(
                                    &entry.spec.name,
                                    &mut child,
                                    entry.log.clone(),
                                    stop.clone(),
                                );
                                entry.child = Some(child);
                            }
                            Err(error) => {
                                eprintln!("[side] {error}");
                                entry.finished = true;
                                entry.child = None;
                            }
                        }
                    } else {
                        entry.finished = true;
                        entry.child = None;
                    }
                }
                Ok(None) => {}
                Err(error) => {
                    eprintln!("[side] wait failed for `{}`: {error}", entry.spec.name);
                    entry.finished = true;
                    entry.child = None;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    for entry in &mut managed {
        if let Some(mut child) = entry.child.take() {
            let _ = child.kill();
            let _ = child.wait();
            remove_pid(state, &entry.spec.name);
        }
    }
    let _ = fs::remove_file(stop_file(state));
    let _ = fs::remove_file(supervisor_pid_path(state));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_state(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("side-proc-test-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn echo_spec(name: &str, text: &str) -> ProcessSpec {
        #[cfg(windows)]
        let (bin, args) = ("cmd", vec!["/C".to_string(), format!("echo {text}")]);
        #[cfg(not(windows))]
        let (bin, args) = ("sh", vec!["-c".to_string(), format!("echo {text}")]);
        ProcessSpec {
            name: name.to_string(),
            bin: Some(bin.to_string()),
            args,
            ..ProcessSpec::default()
        }
    }

    #[test]
    fn manifest_parses_and_validates() {
        let specs = parse_manifest(
            r#"
[[process]]
name = "api"
file = "api.side"
args = ["--port", "8080"]
restart = "on-failure"
restart_limit = 3

[[process]]
name = "worker"
bin = "cargo"
args = ["run"]
env = { RUST_LOG = "info" }
"#,
        )
        .unwrap();
        assert_eq!(specs.len(), 2);
        assert_eq!(specs[0].restart, RestartPolicy::OnFailure);
        assert_eq!(specs[0].restart_limit, 3);
        assert_eq!(
            specs[1].env.get("RUST_LOG").map(String::as_str),
            Some("info")
        );

        let err = parse_manifest("[[process]]\nname = \"x\"\n").unwrap_err();
        assert!(err.contains("neither `bin` nor `file`"), "{err}");

        let err = parse_manifest(
            "[[process]]\nname = \"x\"\nbin = \"a\"\n\n[[process]]\nname = \"x\"\nbin = \"b\"\n",
        )
        .unwrap_err();
        assert!(err.contains("duplicate process name"), "{err}");
    }

    #[test]
    fn pid_files_roundtrip_and_liveness() {
        let state = temp_state("pid");
        write_pid(&state, "api", std::process::id()).unwrap();
        assert_eq!(read_pid(&state, "api"), Some(std::process::id()));
        assert!(is_pid_alive(std::process::id()));
        assert!(!is_pid_alive(4_000_000_000));
        remove_pid(&state, "api");
        assert_eq!(read_pid(&state, "api"), None);
        let _ = fs::remove_dir_all(&state);
    }

    #[test]
    fn tail_log_returns_last_lines() {
        let state = temp_state("tail");
        fs::create_dir_all(logs_dir(&state)).unwrap();
        fs::write(log_path(&state, "api"), "one\ntwo\nthree\n").unwrap();
        assert_eq!(tail_log(&state, "api", 2).unwrap(), "two\nthree");
        assert!(tail_log(&state, "missing", 2).is_err());
        let _ = fs::remove_dir_all(&state);
    }

    #[test]
    fn run_up_runs_process_writes_log_and_pid_cleanup() {
        let state = temp_state("up");
        let specs = vec![echo_spec("greeter", "hello-up")];
        let stop = Arc::new(AtomicBool::new(false));
        run_up(&specs, &state, stop).unwrap();
        let log = fs::read_to_string(log_path(&state, "greeter")).unwrap();
        assert!(log.contains("hello-up"), "{log}");
        assert_eq!(read_pid(&state, "greeter"), None);
        let _ = fs::remove_dir_all(&state);
    }

    #[test]
    fn run_up_restarts_failing_process_up_to_limit() {
        let state = temp_state("restart");
        #[cfg(windows)]
        let (bin, args) = ("cmd", vec!["/C".to_string(), "exit 1".to_string()]);
        #[cfg(not(windows))]
        let (bin, args) = ("sh", vec!["-c".to_string(), "exit 1".to_string()]);
        let specs = vec![ProcessSpec {
            name: "flaky".to_string(),
            bin: Some(bin.to_string()),
            args,
            restart: RestartPolicy::OnFailure,
            restart_limit: 2,
            ..ProcessSpec::default()
        }];
        let stop = Arc::new(AtomicBool::new(false));
        run_up(&specs, &state, stop).unwrap();
        assert_eq!(read_pid(&state, "flaky"), None);
        let _ = fs::remove_dir_all(&state);
    }

    #[test]
    fn status_reports_running_and_stopped() {
        let state = temp_state("status");
        write_pid(&state, "alive", std::process::id()).unwrap();
        let specs = vec![
            ProcessSpec {
                name: "alive".to_string(),
                bin: Some("x".to_string()),
                ..ProcessSpec::default()
            },
            ProcessSpec {
                name: "dead".to_string(),
                bin: Some("y".to_string()),
                ..ProcessSpec::default()
            },
        ];
        let statuses = status(&state, &specs);
        assert!(statuses[0].running);
        assert_eq!(statuses[0].pid, Some(std::process::id()));
        assert!(!statuses[1].running);
        let _ = fs::remove_dir_all(&state);
    }
}

#[cfg(test)]
mod stop_tests {
    use super::*;

    #[test]
    fn stop_file_stops_supervisor_and_children() {
        let state = std::env::temp_dir().join(format!("side-proc-stop-{}", std::process::id()));
        let _ = fs::remove_dir_all(&state);
        fs::create_dir_all(&state).unwrap();
        #[cfg(windows)]
        let (bin, args) = (
            "cmd",
            vec!["/C".to_string(), "ping -n 5 127.0.0.1".to_string()],
        );
        #[cfg(not(windows))]
        let (bin, args) = ("sh", vec!["-c".to_string(), "sleep 5".to_string()]);
        let specs = vec![ProcessSpec {
            name: "long".to_string(),
            bin: Some(bin.to_string()),
            args,
            restart: RestartPolicy::Always,
            ..ProcessSpec::default()
        }];
        let stop = Arc::new(AtomicBool::new(false));
        let state_clone = state.clone();
        let handle = std::thread::spawn(move || run_up(&specs, &state_clone, stop));
        std::thread::sleep(Duration::from_millis(500));
        assert!(read_pid(&state, "long").is_some());
        fs::write(stop_file(&state), "stop").unwrap();
        handle.join().unwrap().unwrap();
        assert_eq!(read_pid(&state, "long"), None);
        assert!(!stop_file(&state).exists());
        let _ = fs::remove_dir_all(&state);
    }
}
