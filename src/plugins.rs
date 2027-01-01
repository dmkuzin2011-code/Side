use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::config::AppConfig;
use crate::dispatcher::siderunner::interpreter::PluginSource;

/// Where a plugin was found
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginScope {
    Project,
    Global,
}

impl PluginScope {
    pub fn name(self) -> &'static str {
        match self {
            PluginScope::Project => "project",
            PluginScope::Global => "global",
        }
    }
}

/// A plugin discovered in `plugins/` of the project or in the global plugins folder
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plugin {
    pub name: String,
    pub version: Option<String>,
    pub description: Option<String>,
    /// Entry `.side` file loaded into every script
    pub entry: PathBuf,
    /// Plugin folder (or the folder containing a single-file plugin)
    pub dir: PathBuf,
    pub scope: PluginScope,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct PluginManifest {
    #[serde(default)]
    plugin: PluginInfo,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct PluginInfo {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    description: Option<String>,
}

/// Project plugins live in `plugins/` next to `scripts/`
pub fn project_plugins_dir() -> PathBuf {
    env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("plugins")
}

/// Global plugins live in the Side config folder (`~/.config/side/plugins`)
pub fn global_plugins_dir() -> PathBuf {
    AppConfig::global_config_dir().join("plugins")
}

/// Plugin names become folder and file names, so keep them simple
pub fn validate_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("plugin name must not be empty".into());
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(format!(
            "invalid plugin name `{name}`: use letters, digits, `_` or `-`"
        ));
    }
    Ok(())
}

/// Turns a plugin name into a valid `.side` identifier prefix (`my-plugin` -> `my_plugin`)
pub fn identifier(name: &str) -> String {
    let mut out = String::new();
    for (index, ch) in name.chars().enumerate() {
        let valid = ch.is_ascii_alphanumeric() || ch == '_';
        let ch = if valid { ch } else { '_' };
        if index == 0 && ch.is_ascii_digit() {
            out.push('_');
        }
        out.push(ch);
    }
    out
}

fn read_manifest(dir: &Path) -> PluginManifest {
    fs::read_to_string(dir.join("side.toml"))
        .ok()
        .and_then(|content| toml::from_str::<PluginManifest>(&content).ok())
        .unwrap_or_default()
}

/// Finds the entry `.side` file inside a plugin folder:
/// `<dir>/<dirname>.side`, `<dir>/mod.side` or `<dir>/plugin.side`
fn entry_in_dir(dir: &Path, name: &str) -> Option<PathBuf> {
    let candidates = [
        dir.join(format!("{name}.side")),
        dir.join("mod.side"),
        dir.join("plugin.side"),
    ];
    candidates.into_iter().find(|candidate| candidate.is_file())
}

/// Scans a plugins folder: `<name>/` folders with an entry file or `<name>.side` files
pub fn scan_dir(dir: &Path, scope: PluginScope) -> Vec<Plugin> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut plugins = Vec::new();
    let mut items: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .collect();
    items.sort();
    for path in items {
        let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if file_name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            let manifest = read_manifest(&path);
            let dir_name = file_name.to_string();
            let name = manifest
                .plugin
                .name
                .clone()
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| dir_name.clone());
            let Some(entry) = entry_in_dir(&path, &name).or_else(|| entry_in_dir(&path, &dir_name))
            else {
                continue;
            };
            plugins.push(Plugin {
                name,
                version: manifest.plugin.version.clone(),
                description: manifest.plugin.description.clone(),
                entry,
                dir: path.clone(),
                scope,
            });
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("side") {
            let name = file_name.trim_end_matches(".side").to_string();
            if name.is_empty() {
                continue;
            }
            plugins.push(Plugin {
                name,
                version: None,
                description: None,
                entry: path.clone(),
                dir: path.parent().map(Path::to_path_buf).unwrap_or_default(),
                scope,
            });
        }
    }
    plugins
}

/// All plugins: project plugins first, then global ones (project wins on name clashes)
pub fn discover() -> Vec<Plugin> {
    discover_in(&project_plugins_dir(), &global_plugins_dir())
}

pub fn discover_in(project_dir: &Path, global_dir: &Path) -> Vec<Plugin> {
    let mut plugins = scan_dir(project_dir, PluginScope::Project);
    for plugin in scan_dir(global_dir, PluginScope::Global) {
        if !plugins.iter().any(|existing| existing.name == plugin.name) {
            plugins.push(plugin);
        }
    }
    plugins
}

/// Reads the entry source of every plugin for the interpreter
pub fn load_sources() -> Vec<PluginSource> {
    sources_for(&discover())
}

pub fn sources_for(plugins: &[Plugin]) -> Vec<PluginSource> {
    let mut sources = Vec::new();
    for plugin in plugins {
        let Ok(source) = fs::read_to_string(&plugin.entry) else {
            continue;
        };
        sources.push(PluginSource {
            name: plugin.name.clone(),
            path: plugin.entry.to_string_lossy().into_owned(),
            source,
            base_dir: plugin.entry.parent().map(Path::to_path_buf),
        });
    }
    sources
}

/// Creates `plugins/<name>/side.toml` and `plugins/<name>/<name>.side`
pub fn create(name: &str) -> Result<Plugin, String> {
    validate_name(name)?;
    let root = project_plugins_dir();
    let dir = root.join(name);
    let entry = dir.join(format!("{name}.side"));
    if entry.exists() {
        return Err(format!(
            "plugin `{name}` already exists: {}",
            entry.display()
        ));
    }
    fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;

    let manifest = format!(
        "[plugin]\nname = \"{name}\"\nversion = \"0.1.0\"\ndescription = \"{name} plugin\"\n"
    );
    fs::write(dir.join("side.toml"), manifest)
        .map_err(|e| format!("write side.toml: {e}"))?;

    let prefix = identifier(name);
    let template = format!(
        r#"// {name} plugin: functions and hooks are loaded automatically by side
// Hooks: hook_before_run(ctx), hook_after_run(ctx), hook_on_error(ctx)
// ctx keys: event, command, target, args, project, status, error

fn {prefix}_hello [who] {{
    return "hello from {name}, " + $who;
}}

fn hook_before_run [ctx] {{
    set target = $ctx["target"];
    print("[{name}] running $target");
}}

fn hook_after_run [ctx] {{
    set status = $ctx["status"];
    print("[{name}] finished with status $status");
}}

fn hook_on_error [ctx] {{
    set error = $ctx["error"];
    if [ error.is_some() ] {{
        set message = error.unwrap();
        print("[{name}] error: $message");
    }}
}}
"#
    );
    fs::write(&entry, template).map_err(|e| format!("write {}: {e}", entry.display()))?;

    Ok(Plugin {
        name: name.to_string(),
        version: Some("0.1.0".into()),
        description: Some(format!("{name} plugin")),
        entry,
        dir,
        scope: PluginScope::Project,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = env::temp_dir().join(format!("side-plugin-test-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn scan_finds_folders_and_single_files() {
        let dir = temp_dir("scan");
        fs::create_dir_all(dir.join("docker")).unwrap();
        fs::write(
            dir.join("docker").join("side.toml"),
            "[plugin]\nname = \"docker\"\nversion = \"0.2.0\"\ndescription = \"docker helpers\"\n",
        )
        .unwrap();
        fs::write(dir.join("docker").join("docker.side"), "fn docker_ps [] {}\n").unwrap();
        fs::create_dir_all(dir.join("mods")).unwrap();
        fs::write(dir.join("mods").join("mod.side"), "fn mods_hi [] {}\n").unwrap();
        fs::write(dir.join("lint.side"), "fn lint_hello [] {}\n").unwrap();
        fs::write(dir.join("notes.md"), "not a plugin").unwrap();
        fs::create_dir_all(dir.join(".hidden")).unwrap();

        let plugins = scan_dir(&dir, PluginScope::Project);
        let names: Vec<&str> = plugins.iter().map(|plugin| plugin.name.as_str()).collect();
        assert_eq!(names, vec!["docker", "lint", "mods"]);
        let docker = &plugins[0];
        assert_eq!(docker.version.as_deref(), Some("0.2.0"));
        assert_eq!(docker.description.as_deref(), Some("docker helpers"));
        assert!(docker.entry.ends_with("docker.side"));
        assert_eq!(plugins[1].entry, dir.join("lint.side"));
        assert!(plugins[2].entry.ends_with("mod.side"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn project_plugins_shadow_global_ones() {
        let project = temp_dir("shadow-project");
        let global = temp_dir("shadow-global");
        fs::write(project.join("lint.side"), "fn lint_hello [] {}\n").unwrap();
        fs::write(global.join("lint.side"), "fn lint_hello [] {}\n").unwrap();
        fs::write(global.join("global.side"), "fn global_hello [] {}\n").unwrap();

        let plugins = discover_in(&project, &global);
        assert_eq!(plugins.len(), 2);
        assert_eq!(plugins[0].name, "lint");
        assert_eq!(plugins[0].scope, PluginScope::Project);
        assert_eq!(plugins[1].name, "global");
        assert_eq!(plugins[1].scope, PluginScope::Global);

        let sources = sources_for(&plugins);
        assert_eq!(sources.len(), 2);
        assert!(sources[0].source.contains("lint_hello"));
        assert!(sources[0].path.ends_with("lint.side"));

        let _ = fs::remove_dir_all(&project);
        let _ = fs::remove_dir_all(&global);
    }

    #[test]
    fn identifiers_replace_dashes() {
        assert_eq!(identifier("my-plugin"), "my_plugin");
        assert_eq!(identifier("2fast"), "_2fast");
        assert_eq!(identifier("json"), "json");
    }

    #[test]
    fn create_scaffolds_a_plugin() {
        let dir = temp_dir("create");
        let previous = env::current_dir().unwrap();
        env::set_current_dir(&dir).unwrap();
        let plugin = create("demo-plugin").unwrap();
        assert!(plugin.entry.is_file());
        assert!(plugin.dir.join("side.toml").is_file());
        let source = fs::read_to_string(&plugin.entry).unwrap();
        assert!(source.contains("fn demo_plugin_hello"));
        assert!(source.contains("fn hook_before_run"));
        assert!(source.contains("fn hook_after_run"));
        assert!(source.contains("fn hook_on_error"));
        assert!(create("demo-plugin").is_err());
        env::set_current_dir(previous).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }
}
