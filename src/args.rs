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
