//! The standard streams of a process that is asked and answers on them.

use std::{
    fs::File,
    io::{self, Write},
    os::fd::AsFd,
};

/// Take standard input for what this process is asked, before anything is read
/// there. The file is that stream, and only its holder reads it: whatever else
/// this process and its children read there is at its end.
pub fn take_stdin() -> io::Result<File> {
    let stdin = io::stdin().lock();
    let taken = stdin.as_fd().try_clone_to_owned()?;
    rustix::stdio::dup2_stdin(File::open("/dev/null")?)?;
    Ok(taken.into())
}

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
