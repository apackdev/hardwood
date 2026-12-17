//! A library that read through the map and was let go of is still in memory.
//!
//! A host lets go of a library it loaded: Node does when the thread that loaded it ends and no other has. The map's
//! fault handler (`crates/sys/src/mapped.rs`) is an address in that library, and the system sends every fault of the
//! process there from then on, the host's own among them. So the kernel marks the library it is in never to be unloaded
//! as it puts the handler in place. Without that, Node on Linux ended by a signal at its next WebAssembly trap, which is
//! how it was found (`tests/hosts.rs`).
//!
//! The library is the one the hosts load, `examples/in_a_host.rs`, which `cargo test` builds beside this.
#![cfg(unix)]

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};

/// A copy of the library under a name of its own, so that nothing else has it loaded.
fn library(name: &str) -> (PathBuf, CString) {
    let built = std::env::current_exe().expect("it is known");
    let examples = built.parent().and_then(Path::parent).expect("it is in `deps`").join("examples");
    let file = if cfg!(target_vendor = "apple") { "libin_a_host.dylib" } else { "libin_a_host.so" };
    let to = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}.so", std::process::id()));
    std::fs::copy(examples.join(file), &to).expect("`cargo build -p hardwood-probes --example in_a_host` made it");
    let named = CString::new(to.as_os_str().as_bytes()).expect("a path has no zero");
    (to, named)
}

fn is_loaded(library: &CStr) -> bool {
    // SAFETY: nothing is loaded by this: it answers whether the library is there, and takes a hold of it if so.
    let there = unsafe { libc::dlopen(library.as_ptr(), libc::RTLD_NOW | libc::RTLD_NOLOAD) };
    if !there.is_null() {
        // SAFETY: the hold just taken, given back.
        unsafe { libc::dlclose(there) };
    }
    !there.is_null()
}

/// Load `library` in a thread that ends, have it fault in the copy if `faults`, and let go of it.
fn loaded_and_let_go(library: &CString, faults: bool) {
    let named = library.clone();
    let loaded = std::thread::spawn(move || {
        // SAFETY: the library this crate builds, which does nothing as it is loaded.
        let loaded = unsafe { libc::dlopen(named.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        assert!(!loaded.is_null(), "it loads");
        if faults {
            // SAFETY: the library is loaded, and the name is one of its own.
            let found: *mut c_void = unsafe { libc::dlsym(loaded, c"in_a_host_faults".as_ptr()) };
            assert!(!found.is_null(), "it has it");
            // SAFETY: the function has this signature.
            let fault: unsafe extern "C" fn(*const c_char) -> c_int = unsafe { std::mem::transmute(found) };
            let dir = std::env::temp_dir().join(format!("hardwood-unloaded-{}", std::process::id()));
            std::fs::create_dir_all(&dir).expect("it is made");
            let named = CString::new(dir.as_os_str().as_bytes()).expect("a path has no zero");
            // SAFETY: a string with a zero at its end, there until the call returns.
            assert_eq!(unsafe { fault(named.as_ptr()) }, 1, "the fault is told as past the end");
            let _ = std::fs::remove_dir_all(dir);
        }
        loaded as usize
    })
    .join()
    .expect("the thread ends");
    assert!(is_loaded(library), "it is loaded until it is let go of");
    // SAFETY: what `dlopen` gave above, let go of once.
    assert_eq!(unsafe { libc::dlclose(loaded as *mut c_void) }, 0);
}

// holds: os.fault-handler-stays-loaded
#[test]
fn the_library_the_fault_handler_is_in_is_never_unloaded() {
    // The same library, with no handler put in place, is gone once it is let go of where the system lets go of any: so
    // the one after is kept by the kernel and not by the system.
    let (file, named) = library("without");
    loaded_and_let_go(&named, false);
    if cfg!(all(target_os = "linux", target_env = "gnu")) {
        assert!(!is_loaded(&named), "a library let go of is unloaded");
    }
    let _ = std::fs::remove_file(file);
    let (file, named) = library("with");
    loaded_and_let_go(&named, true);
    assert!(is_loaded(&named), "the handler's address is still the handler");
    let _ = std::fs::remove_file(file);
}
