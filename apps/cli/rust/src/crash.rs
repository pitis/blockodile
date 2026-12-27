//! A crash (a stack overflow, the memory cap) exits 2: ended by a signal, a hook is an allow.

/// Not logged: nothing but `write` and `_exit` is safe here.
extern "C" fn crashed(_: libc::c_int) {
    const MESSAGE: &[u8] =
        b"blockodile: internal error: the hook crashed. Run \"blockodile status\".\n";
    // SAFETY: both may be called in a signal handler, and MESSAGE lives forever.
    unsafe {
        libc::write(libc::STDERR_FILENO, MESSAGE.as_ptr().cast(), MESSAGE.len());
        libc::_exit(2);
    }
}

pub fn fail_closed() {
    for signal in [
        libc::SIGABRT,
        libc::SIGSEGV,
        libc::SIGBUS,
        libc::SIGILL,
        libc::SIGTRAP,
        libc::SIGFPE,
    ] {
        // SAFETY: a zeroed `sigaction` is a valid one, and `crashed` is safe in a handler. A stack that
        // overflowed has no room for it, so it runs on the stack Rust sets aside for each thread.
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = crashed as *const () as usize;
            action.sa_flags = libc::SA_ONSTACK;
            libc::sigaction(signal, &raw const action, std::ptr::null_mut());
        }
    }
}
