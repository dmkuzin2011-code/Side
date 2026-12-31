pub mod buffer;
pub mod http;
pub mod native;
pub mod net;
pub mod runtime;

use std::ffi::OsString;

/// Program to spawn for `name`: a bare `side` (or `side.exe`) resolves to the
/// running executable, so scripts keep working without `side` on `PATH` and
/// inside a packaged binary.
pub fn resolve_program(name: &str) -> OsString {
    if (name == "side" || name.eq_ignore_ascii_case("side.exe"))
        && let Ok(exe) = std::env::current_exe()
    {
        return exe.into_os_string();
    }
    OsString::from(name)
}
