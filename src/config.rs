/*
Global variables can be here
*/
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

const ALIASES_FILE: &str = "aliases.toml";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScriptEntry {
    pub name: String,
    #[serde(default)]
    pub bin: Option<String>,
    #[serde(default)]
    pub args: Option<Vec<String>>,
    #[serde(default)]
    pub file: Option<PathBuf>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub write_on: bool,
}

/// `[settings]` section of scripts/main.toml; unset fields fall back to the global settings
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectSettings {
    #[serde(default)]
    pub write_on: Option<bool>,
}

/// `[format]` section of scripts/main.toml; unset fields fall back to the defaults
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormatSettings {
    /// Write variables with `$` in expressions (`true`) or as plain identifiers (`false`)
    #[serde(default)]
    pub dollar: Option<bool>,
    /// Spaces per indentation level
    #[serde(default)]
    pub indent: Option<usize>,
}

/// Parsed scripts/main.toml: the tasks and the per-project settings
#[derive(Debug, Clone, Default)]
pub struct Project {
    pub scripts: HashMap<String, ScriptEntry>,
    pub settings: ProjectSettings,
    pub format: FormatSettings,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub aliases: BTreeMap<String, String>,
    /// Set when an existing aliases file could not be read or parsed.
    /// Saving is refused in this state so user data is never silently overwritten.
    #[serde(default)]
    pub settings: Settings,
    #[serde(skip)]
    pub load_error: Option<String>,
}

impl AppConfig {
    pub fn global_config_dir() -> PathBuf {
        if let Some(home) = env::var_os("SIDE_HOME") {
            return PathBuf::from(home);
        }
        dirs::config_dir()
            .unwrap_or_else(env::temp_dir)
            .join("side")
    }

    pub fn aliases_path() -> PathBuf {
        Self::global_config_dir().join(ALIASES_FILE)
    }

    pub fn parse(content: &str) -> Result<Self, String> {
        toml::from_str::<AppConfig>(content).map_err(|e| e.to_string())
    }

    pub fn load() -> Self {
        Self::load_from(&Self::aliases_path())
    }

    pub fn load_from(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(content) => match Self::parse(&content) {
                Ok(mut cfg) => {
                    cfg.load_error = None;
                    cfg
                }
                Err(e) => Self {
                    load_error: Some(format!("failed to parse {}: {e}", path.display())),
                    ..Self::default()
                },
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(e) => Self {
                load_error: Some(format!("failed to read {}: {e}", path.display())),
                ..Self::default()
            },
        }
    }

    pub fn save(&self) -> Result<(), Box<dyn std::error::Error>> {
        self.save_to(&Self::aliases_path())
    }

    pub fn save_to(&self, path: &Path) -> Result<(), Box<dyn std::error::Error>> {
        if let Some(err) = &self.load_error {
            return Err(format!(
                "Refusing to overwrite {}: {err}\nFix or remove the file, then try again.",
                path.display()
            )
            .into());
        }
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let content = toml::to_string_pretty(self)?;
        // Write to a temporary file in the same directory and atomically rename it,
        // so an interrupted write cannot leave a half-written config behind.
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&tmp, content)?;
        if let Err(e) = fs::rename(&tmp, path) {
            let _ = fs::remove_file(&tmp);
            return Err(format!("failed to write {}: {e}", path.display()).into());
        }
        Ok(())
    }

    pub fn resolve_alias(&self, name: &str) -> Option<&String> {
        self.aliases.get(name)
    }

    pub fn scripts_dir() -> PathBuf {
        env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join("scripts")
    }

    pub fn bin_dir() -> PathBuf {
        env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join("bin")
    }

    /// Side is initialized when scripts/ and bin/ exist in the current working directory
    pub fn is_initialized() -> bool {
        Self::scripts_dir().is_dir() && Self::bin_dir().is_dir()
    }

    pub fn parse_project(content: &str) -> Result<Project, String> {
        #[derive(Deserialize)]
        struct ScriptsToml {
            #[serde(default)]
            script: Vec<ScriptEntry>,
            #[serde(default)]
            settings: ProjectSettings,
            #[serde(default)]
            format: FormatSettings,
        }

        let parsed: ScriptsToml = toml::from_str(content).map_err(|e| e.to_string())?;
        let mut scripts = HashMap::new();
        for entry in parsed.script {
            if entry.name.trim().is_empty() {
                return Err("script entry with empty name".to_string());
            }
            if entry.bin.is_none() && entry.file.is_none() {
                return Err(format!(
                    "script `{}` has neither `bin` nor `file`",
                    entry.name
                ));
            }
            if scripts.contains_key(&entry.name) {
                return Err(format!("duplicate script name: {}", entry.name));
            }
            scripts.insert(entry.name.clone(), entry);
        }
        Ok(Project {
            scripts,
            settings: parsed.settings,
            format: parsed.format,
        })
    }

    #[cfg(test)]
    pub fn parse_scripts(content: &str) -> Result<HashMap<String, ScriptEntry>, String> {
        Self::parse_project(content).map(|project| project.scripts)
    }

    pub fn load_project_from(path: &Path) -> Result<Project, String> {
        let content = fs::read_to_string(path)
            .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
        Self::parse_project(&content)
            .map_err(|e| format!("failed to parse {}: {e}", path.display()))
    }

    pub fn load_project() -> Result<Project, String> {
        Self::load_project_from(&Self::scripts_dir().join("main.toml"))
    }

    pub fn resolve_bin_path(name: &str) -> PathBuf {
        let bin_dir = Self::bin_dir();
        let mut path = bin_dir.join(name);

        if !path.exists() && cfg!(target_os = "windows") && !name.ends_with(".exe") {
            path.set_extension("exe");
        }

        if path.exists() {
            path
        } else {
            PathBuf::from(name)
        }
    }
}

pub static CONFIG: LazyLock<Mutex<AppConfig>> = LazyLock::new(|| Mutex::new(AppConfig::load()));

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("side-config-test-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parse_scripts_reads_entries() {
        let scripts = AppConfig::parse_scripts(
            r#"
[[script]]
name = "build"
bin = "cargo"
args = ["build", "--release"]

[[script]]
name = "hello"
file = "hello.side"
"#,
        )
        .unwrap();

        assert_eq!(scripts.len(), 2);
        assert_eq!(scripts["build"].bin.as_deref(), Some("cargo"));
        assert_eq!(
            scripts["hello"].file.as_deref(),
            Some(Path::new("hello.side"))
        );
    }

    #[test]
    fn parse_scripts_rejects_duplicates() {
        let err = AppConfig::parse_scripts(
            r#"
[[script]]
name = "build"
bin = "cargo"

[[script]]
name = "build"
bin = "rustc"
"#,
        )
        .unwrap_err();
        assert!(err.contains("duplicate script name"));
    }

    #[test]
    fn parse_scripts_rejects_invalid_entry() {
        let err = AppConfig::parse_scripts(
            r#"
[[script]]
name = "empty"
"#,
        )
        .unwrap_err();
        assert!(err.contains("neither `bin` nor `file`"));

        let err = AppConfig::parse_scripts(
            r#"
[[script]]
name = "   "
bin = "cargo"
"#,
        )
        .unwrap_err();
        assert!(err.contains("empty name"));
    }

    #[test]
    fn parse_project_reads_settings_and_language_tasks() {
        let project = AppConfig::parse_project(
            r#"
[settings]
write_on = true

[[script]]
name = "hello"
file = "hello.side"
args = ["world"]
"#,
        )
        .unwrap();

        assert_eq!(project.settings.write_on, Some(true));
        let hello = &project.scripts["hello"];
        assert_eq!(hello.file.as_deref(), Some(Path::new("hello.side")));
        assert_eq!(hello.args, Some(vec!["world".to_string()]));
    }

    #[test]
    fn parse_project_without_settings_leaves_global_fallback() {
        let project = AppConfig::parse_project(
            r#"
[[script]]
name = "build"
bin = "cargo"
"#,
        )
        .unwrap();

        assert_eq!(project.settings.write_on, None);
        assert!(project.scripts.contains_key("build"));
    }

    #[test]
    fn parse_scripts_reports_syntax_error() {
        let err = AppConfig::parse_scripts("[[script]\nname = ").unwrap_err();
        assert!(!err.is_empty());
    }

    #[test]
    fn load_from_reports_corrupted_file_and_refuses_to_overwrite() {
        let dir = temp_dir("corrupted");
        let path = dir.join("aliases.toml");
        fs::write(&path, "this is [not valid toml").unwrap();

        let cfg = AppConfig::load_from(&path);
        assert!(cfg.load_error.is_some());
        assert!(cfg.save_to(&path).is_err());
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "this is [not valid toml"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_to_roundtrips_and_leaves_no_temp_files() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("aliases.toml");

        let mut cfg = AppConfig::default();
        cfg.aliases.insert("b".to_string(), "build".to_string());
        cfg.save_to(&path).unwrap();

        let loaded = AppConfig::load_from(&path);
        assert!(loaded.load_error.is_none());
        assert_eq!(loaded.aliases.get("b").map(String::as_str), Some("build"));

        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }
}
