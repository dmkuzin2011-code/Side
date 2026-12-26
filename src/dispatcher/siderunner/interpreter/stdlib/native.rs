use std::ffi::{CStr, CString};
use std::os::raw::c_char;

use libloading::Library;

/// Handle to a dynamically loaded native library (`.dll`, `.so`, `.dylib`)
#[derive(Debug)]
pub struct LibraryHandle {
    library: Option<Library>,
    pub path: String,
}

macro_rules! call_symbol {
    ($library:expr, $name:expr, $ty:ty $(, $arg:expr)*) => {{
        let symbol_name = format!("{}\0", $name);
        let symbol: libloading::Symbol<$ty> =
            unsafe { $library.get(symbol_name.as_bytes()) }
                .map_err(|e| format!("symbol `{}` not found: {e}", $name))?;
        let function = *symbol;
        unsafe { function($($arg),*) }
    }};
}

macro_rules! call_by_arity {
    ($library:expr, $name:expr, $args:expr, $ret:ty, $arg_ty:ty, $convert:expr) => {{
        match $args {
            [] => Ok(call_symbol!(
                $library,
                $name,
                unsafe extern "C" fn() -> $ret
            )),
            [a] => Ok(call_symbol!(
                $library,
                $name,
                unsafe extern "C" fn($arg_ty) -> $ret,
                $convert(a)
            )),
            [a, b] => Ok(call_symbol!(
                $library,
                $name,
                unsafe extern "C" fn($arg_ty, $arg_ty) -> $ret,
                $convert(a),
                $convert(b)
            )),
            [a, b, c] => Ok(call_symbol!(
                $library,
                $name,
                unsafe extern "C" fn($arg_ty, $arg_ty, $arg_ty) -> $ret,
                $convert(a),
                $convert(b),
                $convert(c)
            )),
            [a, b, c, d] => Ok(call_symbol!(
                $library,
                $name,
                unsafe extern "C" fn($arg_ty, $arg_ty, $arg_ty, $arg_ty) -> $ret,
                $convert(a),
                $convert(b),
                $convert(c),
                $convert(d)
            )),
            [a, b, c, d, e] => Ok(call_symbol!(
                $library,
                $name,
                unsafe extern "C" fn($arg_ty, $arg_ty, $arg_ty, $arg_ty, $arg_ty) -> $ret,
                $convert(a),
                $convert(b),
                $convert(c),
                $convert(d),
                $convert(e)
            )),
            [a, b, c, d, e, f] => Ok(call_symbol!(
                $library,
                $name,
                unsafe extern "C" fn($arg_ty, $arg_ty, $arg_ty, $arg_ty, $arg_ty, $arg_ty) -> $ret,
                $convert(a),
                $convert(b),
                $convert(c),
                $convert(d),
                $convert(e),
                $convert(f)
            )),
            other => Err(format!(
                "at most 6 arguments are supported, got {}",
                other.len()
            )),
        }
    }};
}

/// `native::load(path)` — loads a dynamic library into the process
pub fn load(path: &str) -> Result<LibraryHandle, String> {
    LibraryHandle::load(path)
}

impl LibraryHandle {
    /// Loads a native library by path (`user32.dll`, `./libexample.so`, …)
    pub fn load(path: &str) -> Result<Self, String> {
        let library = unsafe { Library::new(path) }
            .map_err(|e| format!("failed to load library `{path}`: {e}"))?;
        Ok(Self {
            library: Some(library),
            path: path.to_string(),
        })
    }

    fn library(&self) -> Result<&Library, String> {
        self.library
            .as_ref()
            .ok_or_else(|| "library is closed".to_string())
    }

    /// Whether the loaded library exports a symbol with this name
    pub fn has(&self, name: &str) -> bool {
        let Ok(library) = self.library() else {
            return false;
        };
        let symbol_name = format!("{name}\0");
        unsafe {
            library
                .get::<unsafe extern "C" fn()>(symbol_name.as_bytes())
                .is_ok()
        }
    }

    /// Calls a C function taking up to 6 `int64` arguments and returning `int64`
    pub fn call_int(&self, name: &str, args: &[i64]) -> Result<i64, String> {
        let library = self.library()?;
        call_by_arity!(library, name, args, i64, i64, |value: &i64| *value)
    }

    /// Calls a C function taking up to 6 `double` arguments and returning `double`
    pub fn call_float(&self, name: &str, args: &[f64]) -> Result<f64, String> {
        let library = self.library()?;
        call_by_arity!(library, name, args, f64, f64, |value: &f64| *value)
    }

    /// Calls a C function taking up to 6 C strings and returning a C string
    pub fn call_text(&self, name: &str, args: &[&str]) -> Result<String, String> {
        let library = self.library()?;
        let owned: Vec<CString> = args
            .iter()
            .map(|arg| {
                CString::new(*arg).map_err(|_| "string argument contains a NUL byte".to_string())
            })
            .collect::<Result<_, _>>()?;
        let pointers: Vec<*const c_char> = owned.iter().map(|arg| arg.as_ptr()).collect();
        let result: *const c_char = call_by_arity!(
            library,
            name,
            pointers.as_slice(),
            *const c_char,
            *const c_char,
            |value: &*const c_char| *value
        )?;
        if result.is_null() {
            return Ok(String::new());
        }
        Ok(unsafe { CStr::from_ptr(result) }
            .to_string_lossy()
            .into_owned())
    }

    pub fn close(&mut self) {
        self.library = None;
    }
}
