use std::{process::Command};
fn main(){
    let output = Command::new("git")
        .args(["describe", "--tags","--abbrev=0"])
        .output();
    if let Ok(output) = output {
        let mut version = String::from_utf8(output.stdout).unwrap().trim().to_string();
        if version.is_empty(){
            version = format!("dev(or you don`t have a git repository)");
        }
        println!("cargo:rustc-env=GIT_VERSION={version}")
    }
}