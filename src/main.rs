mod args;
mod config;
mod dispatcher;
mod proxy;
use dispatcher::dispatcher;
fn main() -> std::process::ExitCode {
    dispatcher()
}
