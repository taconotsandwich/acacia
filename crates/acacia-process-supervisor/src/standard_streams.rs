//! The standard streams of a process whose standard output is its answer.

use std::{
    fs::File,
    io::{self, Write},
    os::fd::AsFd,
};

/// Take standard output for what this process answers with. The file is that
/// stream, and only its holder writes to it: whatever else this process and its
/// children print there goes to standard error from here on.
pub fn take_stdout() -> io::Result<File> {
    let mut stdout = io::stdout().lock();
    stdout.flush()?;
    let taken = stdout.as_fd().try_clone_to_owned()?;
    rustix::stdio::dup2_stdout(io::stderr())?;
    Ok(taken.into())
}
