<div align="center">
    <img src="assets/homunculus.png" width=300 height=300>
</div>

[![Rust](https://img.shields.io/badge/Rust-7A0D25?style=flat&logo=rust&logoColor=white)](https://rust-lang.org)
![CLI](https://img.shields.io/badge/CLI-tool-blue?logo=windowsterminal&logoColor=white)
# Side
### This is an automation tool capable of interacting with the network and other binaries.
>How does it differ from a shell?
- Has its own TCP proxy.
- Possibility of global aliases.
- Multithreaded recursion.

## Run
```bash
side init
```
*(create scripts folder with main.toml and proxy.toml and empty bin folder)*
```bash
side run <name_of_the_file.side>
```
## How make .side files and main.toml?
Instead of cluttering your terminal with long commands, you can define them in `scripts/main.toml`. Each task is a `[[script]]` block.
```
[[script]]
name = "build"
bin = "cargo"
args = ["build", "--release"]
```
Shell-like syntax.
```
echo "Hello, World!"
```
Create global aliases that persist across different directories (saved in your system's config folder).
```bash
# Create an alias "b" for the "build" task
side alias add b build

# List all your aliases
side alias list

# Remove an alias when you no longer need it
side alias remove b
```
