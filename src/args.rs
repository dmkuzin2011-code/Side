use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::sync::LazyLock;

#[derive(Parser, Debug)]
#[command(about, long_about = None, disable_version_flag = true)]
pub struct Args {
    #[arg(short, long)]
    pub version: bool,

    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Run a script/alias by name or a path to a .side file
    Run {
        target: String,
        #[arg(long)]
        dry_run: bool,
        /// Run the static safety analyzer first and abort on warnings
        #[arg(long)]
        strict: bool,
        /// Extra arguments passed to the script (place them after `--`)
        #[arg(last = true, allow_hyphen_values = true)]
        extra_args: Vec<String>,
    },

    /// Initialize the tool: create scripts/ and bin/ in the current directory
    Init,

    /// Manage remembered aliases
    Alias {
        #[command(subcommand)]
        action: AliasAction,
    },

    /// Run a binary from the bin folder with its own functionality
    Bin {
        name: String,
        /// Arguments for the binary; leading `-`/`--` flags are passed through
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },

    /// Proxy traffic: use routes from config and work alongside nginx or run container-internal forwarding
    Proxy {
        /// Generate nginx config snippet instead of running the container proxy
        #[arg(long, conflicts_with = "container")]
        nginx: bool,
        /// Output path for generated nginx config (default: scripts/side-proxy.conf)
        #[arg(long, default_value = "scripts/side-proxy.conf")]
        output: PathBuf,
        /// Run container-internal TCP proxy (works alongside nginx for local container traffic)
        #[arg(long, conflicts_with = "nginx")]
        container: bool,
    },

    /// Check a script or task without running it (includes, syntax)
    Check { target: String },

    /// Analyze a script or task for unsafe patterns without running it
    Analyze { target: String },

    /// Format .side files (indent, spacing, `$` variables per scripts/main.toml)
    Fmt {
        /// Files or folders to format (default: every .side file in the project)
        paths: Vec<String>,
        /// Check formatting without writing files (exit code 1 when a file differs)
        #[arg(long)]
        check: bool,
        /// Show a diff instead of writing files
        #[arg(long)]
        diff: bool,
    },

    /// Manage modules installed into .venv (side.lock)
    Pkg {
        #[command(subcommand)]
        action: PkgAction,
    },

    /// Start processes from scripts/processes.toml and supervise them
    Up {
        /// Only start these processes (default: all)
        names: Vec<String>,
    },

    /// Show processes from scripts/processes.toml and whether they are running
    Ps,

    /// Show the tail of a process log
    Logs {
        name: String,
        /// Number of lines to show
        #[arg(long, default_value_t = 50)]
        lines: usize,
    },

    /// Stop running processes (default: all)
    Down { names: Vec<String> },

    /// Manage plugins: plugins/ in the project and the global plugins folder
    Plugin {
        #[command(subcommand)]
        action: PluginAction,
    },
}

#[derive(Subcommand, Debug)]
pub enum PluginAction {
    /// List available plugins
    List,
    /// Create a new plugin in plugins/<name>
    New { name: String },
}

#[derive(Subcommand, Debug)]
pub enum PkgAction {
    /// Install one or more modules: side pkg add <name> <source> ... or name=source ...
    Add { packages: Vec<String> },
    /// Install dependencies from [dependencies] in side.toml (all, or the named ones)
    Install { names: Vec<String> },
    /// Show installed packages
    List,
    /// Remove one or more packages: side pkg remove <name> ...
    Remove { names: Vec<String> },
}

#[derive(Subcommand, Debug)]
pub enum AliasAction {
    /// Remember an alias: side alias add <name> <target>
    Add { name: String, target: String },
    /// Show all remembered aliases
    List,
    /// Remove an alias: side alias remove <name>
    Remove { name: String },
}

pub static ARGS: LazyLock<Args> = LazyLock::new(Args::parse);
