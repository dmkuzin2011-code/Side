/*
Global variables can be here
*/
use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};
use serde::{Deserialize, Serialize};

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
pub struct AppConfig {
    #[serde(default)]
    pub aliases: HashMap<String, String>,
}


impl AppConfig {
    pub fn global_config_dir() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| env::temp_dir())
            .join("side")
    }

    pub fn aliases_path() -> PathBuf {
        Self::global_config_dir().join(ALIASES_FILE)
    }

    pub fn load() -> Self {
        let path = Self::aliases_path();
        if let Ok(content) = fs::read_to_string(&path) {
            if let Ok(cfg) = toml::from_str::<AppConfig>(&content) {
                return cfg;
            }
        }
        Self::default()
    }

    pub fn save(&self) -> Result<(), Box<dyn std::error::Error>> {
        let path = Self::aliases_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let content = toml::to_string_pretty(self)?;
        fs::write(path, content)?;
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


    pub fn load_scripts() -> HashMap<String, ScriptEntry> {
        let path = Self::scripts_dir().join("main.toml");
        let mut scripts = HashMap::new();
        
        if let Ok(content) = fs::read_to_string(&path) {
            #[derive(Deserialize)]
            struct ScriptsToml {
                #[serde(default)]
                script: Vec<ScriptEntry>,
            }
            if let Ok(parsed) = toml::from_str::<ScriptsToml>(&content) {
                for entry in parsed.script {
                    scripts.insert(entry.name.clone(), entry);
                }
            }
        }
        scripts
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