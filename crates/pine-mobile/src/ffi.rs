//! C ABI for the iOS app (and any other host that speaks C). See
//! `include/pineos.h`. Every string PineOS returns is owned by the caller and
//! must be released with `pineos_free`.
//!
//! Calls may block (the agent can wait on the network), so call them off the
//! main thread. The platform callback can be invoked from any thread.
use crate::{parse_reply, start, Runtime};
use pine_hal::host::Platform;
use serde_json::Value;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::PathBuf;
use std::sync::Arc;

/// Hardware callbacks implemented by the app.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct PinePlatform {
    /// Passed back to `call` and `free_reply` untouched.
    pub ctx: *mut c_void,
    /// "ios", "android", ...
    pub name: *const c_char,
    /// Do `method` (a bus name like "phone.dial") with JSON `args`. Return a
    /// NUL-terminated JSON reply, `{"ok": ...}` or `{"error": "..."}`,
    /// allocated however the app likes; PineOS hands it to `free_reply`.
    pub call: extern "C" fn(ctx: *mut c_void, method: *const c_char, args_json: *const c_char) -> *mut c_char,
    pub free_reply: extern "C" fn(ctx: *mut c_void, reply: *mut c_char),
}

struct CPlatform { p: PinePlatform, name: String }

// The app promises its callbacks are thread-safe (documented in pineos.h).
unsafe impl Send for CPlatform {}
unsafe impl Sync for CPlatform {}

impl Platform for CPlatform {
    fn name(&self) -> &str { &self.name }
    fn call(&self, method: &str, args: Value) -> crate::Result<Value> {
        let m = CString::new(method).map_err(|e| e.to_string())?;
        let a = CString::new(args.to_string()).map_err(|e| e.to_string())?;
        let raw = (self.p.call)(self.p.ctx, m.as_ptr(), a.as_ptr());
        let reply = if raw.is_null() {
            None
        } else {
            let s = unsafe { CStr::from_ptr(raw) }.to_string_lossy().into_owned();
            (self.p.free_reply)(self.p.ctx, raw);
            Some(s)
        };
        parse_reply(method, reply)
    }
}

unsafe fn str_arg<'a>(p: *const c_char) -> Option<&'a str> {
    if p.is_null() { None } else { CStr::from_ptr(p).to_str().ok() }
}

fn out(s: String) -> *mut c_char {
    CString::new(s.replace('\0', "")).unwrap().into_raw()
}

fn rt() -> &'static Runtime { crate::runtime().unwrap_or_else(|| start(None, None)) }

/// Start PineOS (or give a running one a new platform). `runtime_dir` is a
/// writable app directory. `platform` may be NULL for simulated hardware.
/// Returns 1 on success.
#[no_mangle]
pub unsafe extern "C" fn pineos_start(runtime_dir: *const c_char, platform: *const PinePlatform) -> c_int {
    let dir = str_arg(runtime_dir).map(PathBuf::from);
    let p: Option<Arc<dyn Platform>> = platform.as_ref().map(|p| {
        let name = str_arg(p.name).unwrap_or("host").to_string();
        Arc::new(CPlatform { p: *p, name }) as Arc<dyn Platform>
    });
    start(p, dir);
    1
}

/// One bus call. Returns the JSON response (`{"status":"ok","result":...}`).
#[no_mangle]
pub unsafe extern "C" fn pineos_call(service: *const c_char, method: *const c_char, params_json: *const c_char) -> *mut c_char {
    let (Some(s), Some(m)) = (str_arg(service), str_arg(method)) else {
        return out(r#"{"status":"error","message":"missing service or method"}"#.into());
    };
    let params = str_arg(params_json).and_then(|p| serde_json::from_str(p).ok()).unwrap_or(Value::Null);
    out(serde_json::to_string(&rt().call(s, m, params)).unwrap())
}

/// The whole shell page for a web view.
#[no_mangle]
pub extern "C" fn pineos_ui_page() -> *mut c_char { out(rt().ui_page()) }

/// Apply a UI action from the page's bridge; returns the new screen HTML,
/// to pass to `pine.render(...)` in the page.
#[no_mangle]
pub unsafe extern "C" fn pineos_ui_action(action_json: *const c_char) -> *mut c_char {
    out(rt().ui_action(str_arg(action_json).unwrap_or("{}")))
}

/// Ask Joy without the screen (Siri). Returns `{"said": "...", "open": bool}`:
/// what Joy answers, and whether the app must be opened to finish.
#[no_mangle]
pub unsafe extern "C" fn pineos_ask(text: *const c_char) -> *mut c_char {
    out(rt().ask_aloud(str_arg(text).unwrap_or("")))
}

#[no_mangle]
pub unsafe extern "C" fn pineos_free(s: *mut c_char) {
    if !s.is_null() { drop(CString::from_raw(s)) }
}
