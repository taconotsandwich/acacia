//! Leaves the signal stacks of a Linux process to .NET.
//!
//! .NET turns a null dereference in C# into a `NullReferenceException` in its
//! SIGSEGV handler, which runs on the thread's alternate signal stack. It
//! makes that stack itself, as large as it needs, but only on a thread that
//! has none. Rust's standard library gives every thread one that is too small
//! for .NET, unless SIGSEGV and SIGBUS already have a handler when `main`
//! begins. So this module installs one before `main`, for both.
//!
//! The standard library's report of a stack overflow goes with its signal
//! stacks: the process still ends with the same signal, without the message.

use std::ptr::null;

#[used]
#[unsafe(link_section = ".init_array")]
static BEFORE_MAIN: extern "C" fn() = claim_fault_signals;

extern "C" fn claim_fault_signals() {
    for signal in [libc::SIGSEGV, libc::SIGBUS] {
        // SAFETY: a zeroed `sigaction` is a valid value for the call to fill
        // in, a null action only reads the current one, and `end_process`
        // is a handler of the type `signal` takes that calls nothing but
        // async-signal-safe functions.
        unsafe {
            let mut current: libc::sigaction = std::mem::zeroed();
            if libc::sigaction(signal, null(), &mut current) == 0 && current.sa_sigaction == libc::SIG_DFL {
                libc::signal(signal, end_process as *const () as libc::sighandler_t);
            }
        }
    }
}

/// Ends the process as an unhandled fault does: with the default action back
/// in place, the instruction that faulted runs again when this returns.
extern "C" fn end_process(signal: libc::c_int) {
    // SAFETY: `signal` is async-signal-safe and `SIG_DFL` is always valid.
    unsafe {
        libc::signal(signal, libc::SIG_DFL);
    }
}
