use std::{
    fs::File,
    path::Path,
    process::{Command, Output},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

use acacia_file_lock::FileLock;

use crate::error::PkgError;

/// One operation budget shared by package resolution, installation and publication.
#[derive(Clone, Default)]
pub struct PackageControl {
    pub deadline: Option<Instant>,
    pub cancellation: Option<Arc<AtomicBool>>,
}

impl PackageControl {
    fn canceled(&self) -> bool {
        self.cancellation
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Acquire))
    }

    pub fn check(&self) -> Result<(), PkgError> {
        acacia_process_supervisor::check_cancellation(
            "install project packages",
            self.deadline,
            &|| self.canceled(),
        )?;
        Ok(())
    }

    pub(crate) fn run(&self, command: &mut Command, description: &str) -> Result<Output, PkgError> {
        command.stdin(std::process::Stdio::null());
        Ok(acacia_process_supervisor::run_captured(
            command,
            description,
            self.deadline,
            &|| self.canceled(),
        )?)
    }

    pub(crate) fn lock(&self, path: &Path) -> Result<FileLock, PkgError> {
        self.check()?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)?;
        Ok(acacia_process_supervisor::lock_file(
            file,
            "lock package installation",
            self.deadline,
            &|| self.canceled(),
        )?)
    }
}
