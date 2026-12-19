//! A library a JS host loads, which reads a data file through the map as a binding of the kernel does, and faults:
//! what `tests/hosts.rs` runs in Node and in Electron.
//!
//! It is written on Node's C interface as it stands, five of its functions, each found in the host when the library is
//! loaded: so it links nothing, and is built with the rest of the crate. Each function it gives JS takes a string and
//! answers one, or throws what went wrong.
//!
//! It keeps nothing of a thread's, so that nothing but the crate it probes holds it in memory once the host lets go of
//! it. A value with a destructor kept for a thread does, on both systems, and would hide what a library unloaded does.

#![cfg(all(unix, target_pointer_width = "64"))]

use std::ffi::{CStr, c_char, c_int, c_void};
use std::path::Path;
use std::ptr::null_mut;

use hardwood_kernel::system::{Fault, File, System};
use hardwood_sys::Directory;

type Env = *mut c_void;
type Value = *mut c_void;
type Info = *mut c_void;
type Called = extern "C" fn(Env, Info) -> Value;

/// The function of the host's of this name.
fn host(name: &CStr) -> *mut c_void {
    // SAFETY: a name the process is searched for, and nothing else.
    let found = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
    assert!(!found.is_null(), "{name:?} is the host's");
    found
}

/// A string of the host's.
fn string(env: Env, text: &str) -> Value {
    type Create = extern "C" fn(Env, *const c_char, usize, *mut Value) -> c_int;
    // SAFETY: `napi_create_string_utf8` has this signature in every version of the interface.
    let create: Create = unsafe { std::mem::transmute(host(c"napi_create_string_utf8")) };
    let mut value = null_mut();
    create(env, text.as_ptr().cast(), text.len(), &raw mut value);
    value
}

/// The string the function called was given.
fn given(env: Env, info: Info) -> String {
    type Arguments = extern "C" fn(Env, Info, *mut usize, *mut Value, *mut Value, *mut *mut c_void) -> c_int;
    type Read = extern "C" fn(Env, Value, *mut c_char, usize, *mut usize) -> c_int;
    // SAFETY: `napi_get_cb_info` has this signature in every version of the interface.
    let arguments: Arguments = unsafe { std::mem::transmute(host(c"napi_get_cb_info")) };
    // SAFETY: and `napi_get_value_string_utf8` this one.
    let read: Read = unsafe { std::mem::transmute(host(c"napi_get_value_string_utf8")) };
    let (mut count, mut value) = (1, null_mut());
    arguments(env, info, &raw mut count, &raw mut value, null_mut(), null_mut());
    let (mut bytes, mut len) = (vec![0_u8; 4096], 0);
    let read = read(env, value, bytes.as_mut_ptr().cast(), bytes.len(), &raw mut len);
    assert_eq!((count, read), (1, 0), "it is given one string");
    String::from_utf8(bytes[..len].to_vec()).expect("a string of the host's")
}

/// What `does` answers, as the host's string, or thrown if it was an error.
fn answered(env: Env, does: Result<String, String>) -> Value {
    type Throw = extern "C" fn(Env, *const c_char, *const c_char) -> c_int;
    match does {
        Ok(text) => string(env, &text),
        Err(why) => {
            // SAFETY: `napi_throw_error` has this signature in every version of the interface.
            let throw: Throw = unsafe { std::mem::transmute(host(c"napi_throw_error")) };
            throw(env, null_mut(), format!("{why}\0").as_ptr().cast());
            null_mut()
        }
    }
}

/// A page another open cut off the file, read through the map that saw it there: a fault in the copy, which is to be
/// told as past the end, and the page before it then read whole.
fn faulted_in_the_copy(dir: &Path) -> Result<String, String> {
    let said = |what: &'static str| move |fault: Fault| format!("{what}: {fault:?}");
    let data = || {
        let mut directory = Directory::open(dir).map_err(|error| error.to_string())?;
        directory.data().map(|data| (directory, data)).map_err(said("opened"))
    };
    let ((_one, mut one), (_two, mut two)) = (data()?, data()?);
    let mut page = vec![0; 4096];
    one.grow(1 << 20).map_err(said("grown"))?;
    one.write(0, &[5; 4096]).map_err(said("written"))?;
    one.copy_out(200 * 4096, &mut page).map_err(said("read while it is there"))?;
    two.cut(1 << 16).map_err(said("cut"))?;
    let past = one.copy_out(200 * 4096, &mut page);
    one.copy_out(0, &mut page).map_err(said("read after the fault"))?;
    match past {
        Err(Fault::PastTheEnd { .. }) if page == [5; 4096] => Ok("past the end".to_string()),
        other => Err(format!("{other:?}, and then a page of {}", page[0])),
    }
}

extern "C" fn fault_in_the_copy(env: Env, info: Info) -> Value {
    let dir = given(env, info);
    answered(env, faulted_in_the_copy(Path::new(&dir)))
}

/// The same with no host: whether the fault was told as it should be, of the directory named (`tests/unloaded.rs`).
///
/// # Safety
///
/// `dir` is a string with a zero at its end, there until this returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn in_a_host_faults(dir: *const c_char) -> c_int {
    // SAFETY: the caller's to see to, as said.
    let dir = unsafe { CStr::from_ptr(dir) }.to_string_lossy().into_owned();
    c_int::from(faulted_in_the_copy(Path::new(&dir)).is_ok())
}

/// A read of memory no one may read: a fault that is nobody's.
extern "C" fn fault_elsewhere(env: Env, _: Info) -> Value {
    // SAFETY: the system chooses the address of a private, anonymous page no one may read.
    let none = unsafe { libc::mmap(null_mut(), 1 << 16, libc::PROT_NONE, libc::MAP_PRIVATE | libc::MAP_ANON, -1, 0) };
    // SAFETY: none: reading the page faults, which is the point, and the process is ended by it.
    let read = unsafe { std::ptr::read_volatile(none.cast::<u8>()) };
    answered(env, Ok(format!("read {read} where nothing may be read")))
}

/// Both signals a fault is given back to the system, whoever had them.
extern "C" fn faults_to_the_system(env: Env, _: Info) -> Value {
    for signal in [libc::SIGBUS, libc::SIGSEGV] {
        // SAFETY: the system's own handling may be asked for at any time.
        unsafe { libc::signal(signal, libc::SIG_DFL) };
    }
    answered(env, Ok("given back".to_string()))
}

/// What Node looks for in a library it loads: its functions put on `exports`.
#[unsafe(no_mangle)]
pub extern "C" fn napi_register_module_v1(env: Env, exports: Value) -> Value {
    type Function = extern "C" fn(Env, *const c_char, usize, Called, *mut c_void, *mut Value) -> c_int;
    type Name = extern "C" fn(Env, Value, *const c_char, Value) -> c_int;
    // SAFETY: `napi_create_function` has this signature in every version of the interface.
    let function: Function = unsafe { std::mem::transmute(host(c"napi_create_function")) };
    // SAFETY: and `napi_set_named_property` this one.
    let name: Name = unsafe { std::mem::transmute(host(c"napi_set_named_property")) };
    let functions: [(&CStr, Called); 3] = [
        (c"faultInTheCopy", fault_in_the_copy),
        (c"faultElsewhere", fault_elsewhere),
        (c"faultsToTheSystem", faults_to_the_system),
    ];
    for (named, called) in functions {
        let mut value = null_mut();
        function(env, named.as_ptr(), named.count_bytes(), called, null_mut(), &raw mut value);
        name(env, exports, named.as_ptr(), value);
    }
    exports
}
