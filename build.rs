use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=.git/HEAD");
    println!("cargo:rerun-if-changed=.git/refs/tags");

    let mut version: Option<String> = None;

    match Command::new("git")
        .args(["describe", "--tags", "--abbrev=0"])
        .output()
    {
        Ok(output) if output.status.success() => {
            let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !text.is_empty() {
                version = Some(text);
            }
        }
        Ok(_) => {}
        Err(_) => {
            println!("cargo:warning=git not found, falling back to Cargo package version");
        }
    }

    let version = version.unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
    println!("cargo:rustc-env=GIT_VERSION={version}");
}
