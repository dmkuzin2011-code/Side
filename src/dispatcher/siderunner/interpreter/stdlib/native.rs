use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::path::PathBuf;
use std::sync::Arc;

use libloading::Library;

use super::super::ast::ExternType;
use super::super::value::{IntKind, Value};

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

    /// Calls a C function taking up to 6 `float` arguments and returning `float`
    pub fn call_f32(&self, name: &str, args: &[f32]) -> Result<f32, String> {
        let library = self.library()?;
        call_by_arity!(library, name, args, f32, f32, |value: &f32| *value)
    }

    /// Calls a C function with `int64` argument slots and a typed integer result
    pub fn call_kind(&self, name: &str, args: &[i64], kind: IntKind) -> Result<i128, String> {
        let library = self.library()?;
        let value: i128 = match kind {
            IntKind::I8 => i128::from(call_by_arity!(
                library,
                name,
                args,
                i8,
                i64,
                |value: &i64| *value
            )?),
            IntKind::I16 => i128::from(call_by_arity!(
                library,
                name,
                args,
                i16,
                i64,
                |value: &i64| *value
            )?),
            IntKind::I32 => i128::from(call_by_arity!(
                library,
                name,
                args,
                i32,
                i64,
                |value: &i64| *value
            )?),
            IntKind::I64 => i128::from(call_by_arity!(
                library,
                name,
                args,
                i64,
                i64,
                |value: &i64| *value
            )?),
            IntKind::U8 => i128::from(call_by_arity!(
                library,
                name,
                args,
                u8,
                i64,
                |value: &i64| *value
            )?),
            IntKind::U16 => i128::from(call_by_arity!(
                library,
                name,
                args,
                u16,
                i64,
                |value: &i64| *value
            )?),
            IntKind::U32 => i128::from(call_by_arity!(
                library,
                name,
                args,
                u32,
                i64,
                |value: &i64| *value
            )?),
            IntKind::U64 => i128::from(call_by_arity!(
                library,
                name,
                args,
                u64,
                i64,
                |value: &i64| *value
            )?),
        };
        Ok(kind.wrap(value))
    }

    /// Calls a C function returning `_Bool`
    pub fn call_bool(&self, name: &str, args: &[i64]) -> Result<bool, String> {
        let library = self.library()?;
        call_by_arity!(library, name, args, bool, i64, |value: &i64| *value)
    }

    /// Calls a C function returning `void`
    pub fn call_void(&self, name: &str, args: &[i64]) -> Result<(), String> {
        let library = self.library()?;
        call_by_arity!(library, name, args, (), i64, |value: &i64| *value)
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

/// A library opened by an `extern` block: loaded once, stays loaded for the run
#[derive(Debug)]
pub struct ExternLibrary {
    library: Library,
    /// Symbol addresses resolved on first use, so hot loops skip `dlsym`
    symbols: RefCell<HashMap<String, usize>>,
}

impl ExternLibrary {
    pub fn load(spec: &str) -> Result<Self, String> {
        let candidates = library_candidates(spec);
        let mut errors = Vec::new();
        for candidate in &candidates {
            match unsafe { Library::new(candidate) } {
                Ok(library) => {
                    return Ok(Self {
                        library,
                        symbols: RefCell::new(HashMap::new()),
                    });
                }
                Err(error) => errors.push(format!("{candidate}: {error}")),
            }
        }
        Err(format!(
            "failed to load library `{spec}`: {}",
            errors.join("; ")
        ))
    }

    pub fn symbol(&self, name: &str) -> Result<usize, String> {
        if let Some(address) = self.symbols.borrow().get(name) {
            return Ok(*address);
        }
        let symbol_name = format!("{name}\0");
        let address = unsafe {
            let function: libloading::Symbol<unsafe extern "C" fn()> = self
                .library
                .get(symbol_name.as_bytes())
                .map_err(|e| format!("symbol `{name}` not found: {e}"))?;
            *function as usize
        };
        self.symbols.borrow_mut().insert(name.to_string(), address);
        Ok(address)
    }
}

fn library_extension() -> &'static str {
    if cfg!(target_os = "windows") {
        "dll"
    } else if cfg!(target_os = "macos") {
        "dylib"
    } else {
        "so"
    }
}

fn platform_dir_name() -> String {
    let os = if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    };
    let arch = if cfg!(target_arch = "x86_64") {
        "x64"
    } else if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        std::env::consts::ARCH
    };
    format!("{os}-{arch}")
}

fn library_candidates(spec: &str) -> Vec<String> {
    let has_extension = spec.ends_with(".dll") || spec.ends_with(".so") || spec.ends_with(".dylib");
    let has_separator = spec.contains('/') || spec.contains('\\');
    let mut candidates = Vec::new();
    if has_separator || has_extension {
        candidates.push(spec.to_string());
        if !has_extension {
            candidates.push(format!("{spec}.{}", library_extension()));
        }
        return candidates;
    }

    let mut file_names = vec![format!("{spec}.{}", library_extension())];
    if cfg!(target_os = "linux") {
        file_names.push(format!("lib{spec}.so"));
    } else if cfg!(target_os = "macos") {
        file_names.push(format!("lib{spec}.dylib"));
    }
    file_names.push(spec.to_string());

    let mut dirs: Vec<PathBuf> = vec![PathBuf::from(".")];
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        dirs.push(dir.to_path_buf());
        dirs.push(dir.join("bin"));
        dirs.push(dir.join("lib"));
    }
    let platform = platform_dir_name();
    dirs.push(PathBuf::from(".venv"));
    dirs.push(PathBuf::from(".venv").join("lib"));
    dirs.push(PathBuf::from(".venv").join("lib").join(&platform));
    dirs.push(PathBuf::from(".venv").join(&platform));
    if let Ok(entries) = std::fs::read_dir(".venv") {
        let mut subdirs: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect();
        subdirs.sort();
        for dir in subdirs {
            dirs.push(dir.clone());
            dirs.push(dir.join("lib"));
            dirs.push(dir.join("lib").join(&platform));
            dirs.push(dir.join(&platform));
        }
    }
    for dir in dirs {
        for name in &file_names {
            let candidate = dir.join(name).to_string_lossy().into_owned();
            if !candidates.contains(&candidate) {
                candidates.push(candidate);
            }
        }
    }
    candidates
}

#[derive(Debug, Clone, Copy)]
enum Slot {
    Int(i64),
    Float(f64),
}

/// Builds an `extern "C" fn(...)` pointer with the concrete Rust argument types
/// and calls it. Integer, pointer and bool arguments share the `i64` slot; floats
/// use the `f64` slot (an `f32` is passed as an `f64` whose low 32 bits hold its
/// bit pattern, which is where the callee reads it).
macro_rules! typed_call {
    ($raw:expr, $slots:expr, [$($ty:ty),*], [$($arg:expr),*], $ret:ty, []) => {{
        let function: unsafe extern "C" fn($($ty),*) -> $ret =
            unsafe { std::mem::transmute::<usize, unsafe extern "C" fn($($ty),*) -> $ret>($raw) };
        unsafe { function($($arg),*) }
    }};
    ($raw:expr, $slots:expr, [$($ty:ty),*], [$($arg:expr),*], $ret:ty, [$head:tt $($rest:tt)*]) => {{
        let slots: &[Slot] = $slots;
        match slots[0] {
            Slot::Int(value) => typed_call!(
                $raw,
                &slots[1..],
                [$($ty,)* i64],
                [$($arg,)* value],
                $ret,
                [$($rest)*]
            ),
            Slot::Float(value) => typed_call!(
                $raw,
                &slots[1..],
                [$($ty,)* f64],
                [$($arg,)* value],
                $ret,
                [$($rest)*]
            ),
        }
    }};
}

macro_rules! call_with_ret {
    ($raw:expr, $slots:expr, $ret:ty) => {{
        match $slots.len() {
            0 => typed_call!($raw, $slots, [], [], $ret, []),
            1 => typed_call!($raw, $slots, [], [], $ret, [x]),
            2 => typed_call!($raw, $slots, [], [], $ret, [x x]),
            3 => typed_call!($raw, $slots, [], [], $ret, [x x x]),
            4 => typed_call!($raw, $slots, [], [], $ret, [x x x x]),
            5 => typed_call!($raw, $slots, [], [], $ret, [x x x x x]),
            6 => typed_call!($raw, $slots, [], [], $ret, [x x x x x x]),
            7 => typed_call!($raw, $slots, [], [], $ret, [x x x x x x x]),
            8 => typed_call!($raw, $slots, [], [], $ret, [x x x x x x x x]),
            count => return Err(format!("at most 8 arguments are supported, got {count}")),
        }
    }};
}

macro_rules! int_call_n {
    ($raw:expr, [$($ty:ty),*], [$($arg:expr),*], $ret:ty) => {{
        let function: unsafe extern "C" fn($($ty),*) -> $ret =
            unsafe { std::mem::transmute::<usize, unsafe extern "C" fn($($ty),*) -> $ret>($raw) };
        unsafe { function($($arg),*) }
    }};
}

/// All-integer calls skip the slot-type tree and support up to 16 arguments,
/// which covers wide Win32 APIs such as `CreateWindowExA` and `StretchDIBits`
macro_rules! all_int_call {
    ($raw:expr, $ints:expr, $ret:ty) => {{
        let ints: &[i64] = $ints;
        match ints.len() {
            0 => int_call_n!($raw, [], [], $ret),
            1 => int_call_n!($raw, [i64], [ints[0]], $ret),
            2 => int_call_n!($raw, [i64, i64], [ints[0], ints[1]], $ret),
            3 => int_call_n!($raw, [i64, i64, i64], [ints[0], ints[1], ints[2]], $ret),
            4 => int_call_n!(
                $raw,
                [i64, i64, i64, i64],
                [ints[0], ints[1], ints[2], ints[3]],
                $ret
            ),
            5 => int_call_n!(
                $raw,
                [i64, i64, i64, i64, i64],
                [ints[0], ints[1], ints[2], ints[3], ints[4]],
                $ret
            ),
            6 => int_call_n!(
                $raw,
                [i64, i64, i64, i64, i64, i64],
                [ints[0], ints[1], ints[2], ints[3], ints[4], ints[5]],
                $ret
            ),
            7 => int_call_n!(
                $raw,
                [i64, i64, i64, i64, i64, i64, i64],
                [ints[0], ints[1], ints[2], ints[3], ints[4], ints[5], ints[6]],
                $ret
            ),
            8 => int_call_n!(
                $raw,
                [i64, i64, i64, i64, i64, i64, i64, i64],
                [
                    ints[0], ints[1], ints[2], ints[3], ints[4], ints[5], ints[6], ints[7]
                ],
                $ret
            ),
            9 => int_call_n!(
                $raw,
                [i64, i64, i64, i64, i64, i64, i64, i64, i64],
                [
                    ints[0], ints[1], ints[2], ints[3], ints[4], ints[5], ints[6], ints[7],
                    ints[8]
                ],
                $ret
            ),
            10 => int_call_n!(
                $raw,
                [i64, i64, i64, i64, i64, i64, i64, i64, i64, i64],
                [
                    ints[0], ints[1], ints[2], ints[3], ints[4], ints[5], ints[6], ints[7],
                    ints[8], ints[9]
                ],
                $ret
            ),
            11 => int_call_n!(
                $raw,
                [i64, i64, i64, i64, i64, i64, i64, i64, i64, i64, i64],
                [
                    ints[0], ints[1], ints[2], ints[3], ints[4], ints[5], ints[6], ints[7],
                    ints[8], ints[9], ints[10]
                ],
                $ret
            ),
            12 => int_call_n!(
                $raw,
                [i64, i64, i64, i64, i64, i64, i64, i64, i64, i64, i64, i64],
                [
                    ints[0], ints[1], ints[2], ints[3], ints[4], ints[5], ints[6], ints[7],
                    ints[8], ints[9], ints[10], ints[11]
                ],
                $ret
            ),
            13 => int_call_n!(
                $raw,
                [i64, i64, i64, i64, i64, i64, i64, i64, i64, i64, i64, i64, i64],
                [
                    ints[0], ints[1], ints[2], ints[3], ints[4], ints[5], ints[6], ints[7],
                    ints[8], ints[9], ints[10], ints[11], ints[12]
                ],
                $ret
            ),
            14 => int_call_n!(
                $raw,
                [i64, i64, i64, i64, i64, i64, i64, i64, i64, i64, i64, i64, i64, i64],
                [
                    ints[0], ints[1], ints[2], ints[3], ints[4], ints[5], ints[6], ints[7],
                    ints[8], ints[9], ints[10], ints[11], ints[12], ints[13]
                ],
                $ret
            ),
            15 => int_call_n!(
                $raw,
                [
                    i64, i64, i64, i64, i64, i64, i64, i64, i64, i64, i64, i64, i64, i64, i64
                ],
                [
                    ints[0], ints[1], ints[2], ints[3], ints[4], ints[5], ints[6], ints[7],
                    ints[8], ints[9], ints[10], ints[11], ints[12], ints[13], ints[14]
                ],
                $ret
            ),
            16 => int_call_n!(
                $raw,
                [
                    i64, i64, i64, i64, i64, i64, i64, i64, i64, i64, i64, i64, i64, i64, i64,
                    i64
                ],
                [
                    ints[0], ints[1], ints[2], ints[3], ints[4], ints[5], ints[6], ints[7],
                    ints[8], ints[9], ints[10], ints[11], ints[12], ints[13], ints[14], ints[15]
                ],
                $ret
            ),
            count => return Err(format!("at most 16 arguments are supported, got {count}")),
        }
    }};
}

macro_rules! call_dispatch {
    ($raw:expr, $slots:expr, $all_int:expr, $ret:ty) => {{
        if $all_int {
            let ints: Vec<i64> = $slots
                .iter()
                .map(|slot| match slot {
                    Slot::Int(value) => *value,
                    Slot::Float(_) => 0,
                })
                .collect();
            all_int_call!($raw, ints.as_slice(), $ret)
        } else {
            call_with_ret!($raw, $slots.as_slice(), $ret)
        }
    }};
}

fn extern_int_kind(ty: ExternType) -> Option<IntKind> {
    Some(match ty {
        ExternType::I8 => IntKind::I8,
        ExternType::I16 => IntKind::I16,
        ExternType::I32 => IntKind::I32,
        ExternType::I64 => IntKind::I64,
        ExternType::U8 => IntKind::U8,
        ExternType::U16 => IntKind::U16,
        ExternType::U32 => IntKind::U32,
        ExternType::U64 => IntKind::U64,
        _ => return None,
    })
}

fn arg_mismatch(
    symbol: &str,
    param_name: &str,
    index: usize,
    expected: &str,
    value: &Value,
) -> String {
    format!(
        "`{symbol}` argument {} (`{param_name}`) expects {expected}, got {}",
        index + 1,
        value.type_name()
    )
}

fn convert_arg(
    symbol: &str,
    param_name: &str,
    index: usize,
    ty: ExternType,
    value: &Value,
    cstrings: &mut Vec<CString>,
) -> Result<Slot, String> {
    if let Some(kind) = extern_int_kind(ty) {
        let raw = match value {
            Value::Int(n) => i128::from(*n),
            Value::TypedInt(n, _) => *n,
            Value::Bool(flag) => i128::from(*flag),
            other => {
                return Err(arg_mismatch(symbol, param_name, index, ty.name(), other));
            }
        };
        return Ok(Slot::Int(kind.wrap(raw) as i64));
    }

    match ty {
        ExternType::F32 | ExternType::F64 => {
            let number = match value {
                Value::Float(number) => *number,
                Value::Float32(number) => f64::from(*number),
                Value::Int(number) => *number as f64,
                Value::TypedInt(number, _) => *number as f64,
                other => {
                    return Err(arg_mismatch(symbol, param_name, index, ty.name(), other));
                }
            };
            if ty == ExternType::F32 {
                let narrow = number as f32;
                return Ok(Slot::Float(f64::from_bits(u64::from(narrow.to_bits()))));
            }
            Ok(Slot::Float(number))
        }
        ExternType::Bool => {
            let flag = match value {
                Value::Bool(flag) => *flag,
                Value::Int(number) => *number != 0,
                Value::TypedInt(number, _) => *number != 0,
                other => {
                    return Err(arg_mismatch(symbol, param_name, index, "bool", other));
                }
            };
            Ok(Slot::Int(i64::from(flag)))
        }
        ExternType::Str => {
            let (Value::Str(text) | Value::FString(text)) = value else {
                return Err(arg_mismatch(symbol, param_name, index, "string", value));
            };
            let cstring = CString::new(&**text).map_err(|_| {
                format!(
                    "`{symbol}` argument {} (`{param_name}`) contains a NUL byte",
                    index + 1
                )
            })?;
            let pointer = cstring.as_ptr() as usize as i64;
            cstrings.push(cstring);
            Ok(Slot::Int(pointer))
        }
        ExternType::Ptr => {
            let address = match value {
                Value::Int(number) => *number,
                Value::TypedInt(number, _) => *number as i64,
                Value::Buffer(buffer) => buffer.borrow().ptr()? as i64,
                Value::Null => 0,
                other => {
                    return Err(arg_mismatch(
                        symbol,
                        param_name,
                        index,
                        "ptr (int or Buffer)",
                        other,
                    ));
                }
            };
            Ok(Slot::Int(address))
        }
        ExternType::Buffer => {
            let address = match value {
                Value::Buffer(buffer) => buffer.borrow().ptr()? as i64,
                Value::Null => 0,
                other => {
                    return Err(arg_mismatch(
                        symbol,
                        param_name,
                        index,
                        "Buffer",
                        other,
                    ));
                }
            };
            Ok(Slot::Int(address))
        }
        ExternType::Void => Err(format!(
            "`{symbol}` parameter `{param_name}` cannot be void"
        )),
        _ => unreachable!("integer extern types are handled above"),
    }
}

/// Calls a function declared in an `extern` block with typed argument conversion
pub fn call_extern(
    library: &ExternLibrary,
    symbol: &str,
    params: &[(&str, ExternType)],
    ret: ExternType,
    args: &[Value],
) -> Result<Value, String> {
    let mut cstrings: Vec<CString> = Vec::new();
    let mut slots: Vec<Slot> = Vec::with_capacity(args.len());
    for (index, ((param_name, ty), value)) in params.iter().zip(args.iter()).enumerate() {
        slots.push(convert_arg(
            symbol,
            param_name,
            index,
            *ty,
            value,
            &mut cstrings,
        )?);
    }

    let raw = library.symbol(symbol)?;

    let all_int = slots.iter().all(|slot| matches!(slot, Slot::Int(_)));
    match ret {
        ExternType::Void => {
            call_dispatch!(raw, slots, all_int, ());
            Ok(Value::Null)
        }
        ExternType::F32 => {
            let value: f64 = call_dispatch!(raw, slots, all_int, f64);
            Ok(Value::Float32(f32::from_bits(value.to_bits() as u32)))
        }
        ExternType::F64 => {
            let value: f64 = call_dispatch!(raw, slots, all_int, f64);
            Ok(Value::Float(value))
        }
        ExternType::Bool => {
            let value: i64 = call_dispatch!(raw, slots, all_int, i64);
            Ok(Value::Bool((value as u8) != 0))
        }
        ExternType::Str => {
            let value: i64 = call_dispatch!(raw, slots, all_int, i64);
            if value == 0 {
                return Ok(Value::Str(Arc::from("")));
            }
            let text = unsafe { CStr::from_ptr(value as *const c_char) }
                .to_string_lossy()
                .into_owned();
            Ok(Value::Str(Arc::from(text)))
        }
        ExternType::Ptr => {
            let value: i64 = call_dispatch!(raw, slots, all_int, i64);
            Ok(Value::Int(value))
        }
        other => {
            let kind = extern_int_kind(other).expect("integer extern type");
            let value: i64 = call_dispatch!(raw, slots, all_int, i64);
            Ok(Value::TypedInt(kind.wrap(i128::from(value)), kind))
        }
    }
}
