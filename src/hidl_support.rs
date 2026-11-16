// FaceHAL/src/hidl_support.rs
//
// The HAL is AIDL, but the camera2ndk vendor library still talks HIDL to
// cameraservice, and those calls need an RPC thread pool in this process. This
// module keeps that one piece of process setup; it exists separately from the
// camera code so nothing else has to reach into libhidlbase.

use std::ffi::c_void;
use std::os::raw::{c_char, c_int};

use crate::logging;

const RTLD_NOW: c_int = 2;
const RTLD_GLOBAL: c_int = 0x100;

extern "C" {
    fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn dlerror() -> *const c_char;
}

fn load_lib(paths: &[&str]) -> Option<*mut c_void> {
    for p in paths {
        let c = match std::ffi::CString::new(*p) {
            Ok(c) => c,
            Err(_) => continue,
        };
        let h = unsafe { dlopen(c.as_ptr(), RTLD_NOW | RTLD_GLOBAL) };
        if !h.is_null() {
            logging::info(&format!("hidl: loaded {}", p));
            return Some(h);
        }
    }
    let err = unsafe {
        let e = dlerror();
        if e.is_null() {
            String::from("none")
        } else {
            std::ffi::CStr::from_ptr(e).to_string_lossy().into_owned()
        }
    };
    logging::error(&format!("hidl: dlopen failed: {}", err));
    None
}

fn symbol(handle: *mut c_void, name: &str) -> Option<*mut c_void> {
    let c = match std::ffi::CString::new(name) {
        Ok(c) => c,
        Err(_) => return None,
    };
    let s = unsafe { dlsym(handle, c.as_ptr()) };
    if s.is_null() {
        logging::error(&format!("hidl: missing symbol {}", name));
        None
    } else {
        Some(s)
    }
}

pub fn init_hidl_thread_pool() {
    let lib = load_lib(&["/system/lib64/libhidlbase.so", "libhidlbase.so"]);
    let handle = match lib {
        Some(h) => h,
        None => {
            logging::error("hidl: could not dlopen libhidlbase.so");
            return;
        }
    };

    type FnConfig = unsafe extern "C" fn(usize, bool);
    if let Some(sym) = symbol(handle, "_ZN7android8hardware22configureRpcThreadpoolEmb") {
        let fn_config: FnConfig = unsafe { std::mem::transmute(sym) };
        unsafe { fn_config(4, false) };
        logging::info("hidl: configureRpcThreadpool(4, false) ok");
    }

    type FnJoin = unsafe extern "C" fn();
    if let Some(sym) = symbol(handle, "_ZN7android8hardware17joinRpcThreadpoolEv") {
        let fn_join: FnJoin = unsafe { std::mem::transmute(sym) };
        std::thread::Builder::new()
            .name("hwbinder".into())
            .spawn(move || {
                logging::info("hidl: hwbinder worker thread started");
                unsafe { fn_join() };
            })
            .ok();
    }
}
