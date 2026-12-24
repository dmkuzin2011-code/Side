<div align="center">
    <img src="assets/homunculus.png" width=300 height=300>
</div>

[![Rust](https://img.shields.io/badge/Rust-7A0D25?style=flat&logo=rust&logoColor=white)](https://rust-lang.org)
![CLI](https://img.shields.io/badge/CLI-tool-blue?logo=windowsterminal&logoColor=white)
[![License: MPL 2.0](https://img.shields.io/badge/License-MPL_2.0-brightgreen.svg)](https://opensource.org/licenses/MPL-2.0)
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
## Docker
Build an image with `side` (and `pack`) inside:
```bash
docker build -t side .
```
Run `side` in a container, mounting the current directory as `/workspace`:
```bash
docker run --rm -v "$(pwd):/workspace" -w /workspace side init
docker run --rm -v "$(pwd):/workspace" -w /workspace side run build
```
On Windows PowerShell use `-v "${PWD}:/workspace"`.

Aliases are stored in `/root/.config/side` inside the container. Mount a volume to keep them between runs:
```bash
docker run --rm -v "$(pwd):/workspace" -v side-config:/root/.config/side -w /workspace side alias add b build
```
Use `pack` inside the container to archive binaries and scripts into a zip, the same way CI does:
```bash
docker run --rm -v "$(pwd):/workspace" -w /workspace side pack target scripts side.zip
```
The image contains only `side` and `pack`. If your scripts need extra tools (e.g. `cargo`), extend this image in a custom Dockerfile:
```dockerfile
FROM side
RUN apt-get update && apt-get install -y --no-install-recommends <your-tools> && rm -rf /var/lib/apt/lists/*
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
