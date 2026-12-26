//! C ABI. Commands cross the boundary as JSON. A handle must not be used from two threads at once.
use mx_model::{Command, Session, Store};
use std::cell::RefCell;
use std::ffi::{c_char, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;

pub struct MxSession {
    session: Session,
    store: Option<Store>,
}

fn boxed(session: Session, store: Option<Store>) -> *mut MxSession {
    Box::into_raw(Box::new(MxSession { session, store }))
}

thread_local!(static LAST_ERROR: RefCell<CString> = RefCell::new(CString::default()));

fn guard<T>(fallback: T, f: impl FnOnce() -> Result<T, String>) -> T {
    let result = catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err("internal error".into()));
    result.unwrap_or_else(|e| {
        let e = CString::new(e.replace('\0', " ")).unwrap_or_default();
        LAST_ERROR.with(|c| *c.borrow_mut() = e);
        fallback
    })
}

unsafe fn text<'a>(p: *const c_char) -> Result<&'a str, String> {
    if p.is_null() {
        return Err("null text".into());
    }
    CStr::from_ptr(p).to_str().map_err(|e| e.to_string())
}

unsafe fn session<'a>(s: *mut MxSession) -> Result<&'a mut Session, String> {
    s.as_mut().map(|s| &mut s.session).ok_or_else(|| "null session".into())
}

/// Returns null on failure.
///
/// # Safety
/// `json` must be a NUL-terminated string or null.
#[no_mangle]
pub unsafe extern "C" fn mx_open(json: *const c_char) -> *mut MxSession {
    guard(std::ptr::null_mut(), || {
        let project = mx_import::import(text(json)?)?;
        Ok(boxed(Session::new(project), None))
    })
}

/// Open a project folder written by `mx_save_as`. Returns null on failure.
///
/// # Safety
/// `dir` must be a NUL-terminated UTF-8 string or null.
#[no_mangle]
pub unsafe extern "C" fn mx_load(dir: *const c_char) -> *mut MxSession {
    guard(std::ptr::null_mut(), || {
        let (store, session) = Store::open(Path::new(text(dir)?)).map_err(|e| e.to_string())?;
        Ok(boxed(session, Some(store)))
    })
}

/// Start saving to an empty folder.
///
/// # Safety
/// `s` must come from `mx_open` or `mx_load`; `dir` must be a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn mx_save_as(s: *mut MxSession, dir: *const c_char) -> i32 {
    guard(-1, || {
        let dir = Path::new(text(dir)?);
        let s = s.as_mut().ok_or("null session")?;
        s.store = Some(Store::create(dir, &mut s.session).map_err(|e| e.to_string())?);
        Ok(0)
    })
}

/// Append the edits made since the last save to the journal. Cheap: call it after each edit.
///
/// # Safety
/// `s` must come from `mx_open` or `mx_load`.
#[no_mangle]
pub unsafe extern "C" fn mx_save(s: *mut MxSession) -> i32 {
    guard(-1, || {
        let s = s.as_mut().ok_or("null session")?;
        let store = s.store.as_mut().ok_or("no folder chosen")?;
        store.sync(&mut s.session).map_err(|e| e.to_string())?;
        Ok(0)
    })
}

/// Returns 0 on success, -1 on failure.
///
/// # Safety
/// `s` must come from `mx_open`; `command` must be a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn mx_apply(s: *mut MxSession, command: *const c_char) -> i32 {
    guard(-1, || {
        let c: Command = serde_json::from_str(text(command)?).map_err(|e| e.to_string())?;
        session(s)?.execute(c).map_err(|e| e.to_string())?;
        Ok(0)
    })
}

/// # Safety
/// `s` must come from `mx_open`.
#[no_mangle]
pub unsafe extern "C" fn mx_undo(s: *mut MxSession) -> i32 {
    guard(-1, || session(s)?.undo().map(|_| 0).map_err(|e| e.to_string()))
}

/// # Safety
/// `s` must come from `mx_open`.
#[no_mangle]
pub unsafe extern "C" fn mx_redo(s: *mut MxSession) -> i32 {
    guard(-1, || session(s)?.redo().map(|_| 0).map_err(|e| e.to_string()))
}

/// The project in its original file format. Free with `mx_string_free`.
///
/// # Safety
/// `s` must come from `mx_open`.
#[no_mangle]
pub unsafe extern "C" fn mx_export(s: *mut MxSession) -> *mut c_char {
    guard(std::ptr::null_mut(), || {
        let v = mx_import::export(session(s)?.project())?;
        Ok(CString::new(v.to_string()).map_err(|e| e.to_string())?.into_raw())
    })
}

/// Valid until the next failing call on this thread.
#[no_mangle]
pub extern "C" fn mx_last_error() -> *const c_char {
    LAST_ERROR.with(|c| c.borrow().as_ptr())
}

/// # Safety
/// `p` must come from `mx_export`, and be freed once.
#[no_mangle]
pub unsafe extern "C" fn mx_string_free(p: *mut c_char) {
    if !p.is_null() {
        drop(CString::from_raw(p));
    }
}

/// # Safety
/// `s` must come from `mx_open`, and be closed once.
#[no_mangle]
pub unsafe extern "C" fn mx_close(s: *mut MxSession) {
    if !s.is_null() {
        drop(Box::from_raw(s));
    }
}
