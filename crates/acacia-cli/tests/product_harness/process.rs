use std::{
    ffi::OsString,
    fs::{self, File},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    thread,
    time::Duration,
};

use wait_timeout::ChildExt;

pub(super) struct ProcessGuard {
    child: Child,
    pub(super) stdout_path: PathBuf,
    stderr_path: PathBuf,
}

impl ProcessGuard {
    pub(super) fn spawn(
        executable: &Path,
        working_dir: &Path,
        log_dir: &Path,
        log_name: &str,
        variables: &[(&str, String)],
    ) -> Self {
        let command = Command::new(executable);
        Self::spawn_command(
            command,
            executable,
            working_dir,
            log_dir,
            log_name,
            variables,
        )
    }

    pub(super) fn spawn_with_args(
        executable: &Path,
        arguments: &[OsString],
        working_dir: &Path,
        log_dir: &Path,
        log_name: &str,
        variables: &[(&str, String)],
    ) -> Self {
        let mut command = Command::new(executable);
        command.args(arguments);
        Self::spawn_command(
            command,
            executable,
            working_dir,
            log_dir,
            log_name,
            variables,
        )
    }

    pub(super) fn spawn_command(
        mut command: Command,
        executable: &Path,
        working_dir: &Path,
        log_dir: &Path,
        log_name: &str,
        variables: &[(&str, String)],
    ) -> Self {
        let stdout_path = log_dir.join(format!("{log_name}.stdout.log"));
        let stderr_path = log_dir.join(format!("{log_name}.stderr.log"));
        let stdout = File::create(&stdout_path)
            .unwrap_or_else(|error| panic!("create {}: {error}", stdout_path.display()));
        let stderr = File::create(&stderr_path)
            .unwrap_or_else(|error| panic!("create {}: {error}", stderr_path.display()));
        command
            .current_dir(working_dir)
            .stdout(Stdio::from(stdout))
            .stderr(Stdio::from(stderr));
        for (key, value) in variables {
            command.env(key, value);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let child = command
            .spawn()
            .unwrap_or_else(|error| panic!("launch {}: {error}", executable.display()));
        Self {
            child,
            stdout_path,
            stderr_path,
        }
    }

    pub(super) fn pid(&self) -> u32 {
        self.child.id()
    }

    #[allow(dead_code, reason = "only server_images waits without a deadline")]
    pub(super) fn wait(&mut self) -> ExitStatus {
        self.child
            .wait()
            .unwrap_or_else(|error| panic!("wait for process {}: {error}", self.pid()))
    }

    pub(super) fn wait_timeout(&mut self, timeout: Duration) -> Option<ExitStatus> {
        self.child
            .wait_timeout(timeout)
            .unwrap_or_else(|error| panic!("wait for process {}: {error}", self.pid()))
    }

    pub(super) fn try_wait(&mut self) -> Option<ExitStatus> {
        self.child
            .try_wait()
            .unwrap_or_else(|error| panic!("query process {}: {error}", self.pid()))
    }

    pub(super) fn logs(&self) -> String {
        format!(
            "stdout:\n{}\nstderr:\n{}",
            fs::read_to_string(&self.stdout_path).unwrap_or_default(),
            fs::read_to_string(&self.stderr_path).unwrap_or_default()
        )
    }

    pub(super) fn assert_no_surface_errors(&self) {
        let logs = self.logs();
        assert!(
            !logs.contains("failed to create surface"),
            "client failed to create its presentation surface\n{logs}"
        );
    }

    pub(super) fn terminate(&mut self, timeout: Duration) -> ExitStatus {
        if let Some(status) = self
            .child
            .try_wait()
            .unwrap_or_else(|error| panic!("query process {}: {error}", self.pid()))
        {
            let _ = self.kill_group();
            return status;
        }

        if !self.terminate_group() {
            if let Some(status) = self
                .child
                .try_wait()
                .unwrap_or_else(|error| panic!("query process {}: {error}", self.pid()))
            {
                let _ = self.kill_group();
                return status;
            }
            panic!("failed to SIGTERM process {}", self.pid());
        }
        if let Some(status) = self.wait_timeout(timeout) {
            let _ = self.kill_group();
            return status;
        }

        let _ = self.kill_group();
        let _ = self.child.kill();
        let _ = self.child.wait();
        panic!(
            "process {} did not exit after SIGTERM\n{}",
            self.pid(),
            self.logs()
        );
    }

    fn terminate_group(&mut self) -> bool {
        #[cfg(unix)]
        {
            self.signal_group(libc::SIGTERM)
        }
        #[cfg(not(unix))]
        {
            self.child.kill().is_ok()
        }
    }

    fn kill_group(&mut self) -> bool {
        #[cfg(unix)]
        {
            self.signal_group(libc::SIGKILL)
        }
        #[cfg(not(unix))]
        {
            self.child.kill().is_ok()
        }
    }

    #[cfg(unix)]
    fn signal_group(&mut self, signal: i32) -> bool {
        let process_group = -(self.pid() as i32);
        // SAFETY: the child is the leader of the fresh process group set at spawn.
        let status = unsafe { libc::kill(process_group, signal) };
        status == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
    }
}

impl Drop for ProcessGuard {
    fn drop(&mut self) {
        if thread::panicking() {
            eprintln!(
                "process {} logs during test failure:\n{}",
                self.pid(),
                self.logs()
            );
        }
        let running = self.child.try_wait().ok().flatten().is_none();
        let _ = self.kill_group();
        if running {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
