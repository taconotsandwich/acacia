use std::{
    fs::File,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Instant,
};

use acacia_file_lock::FileLock;

use super::DotnetSdkError;

/// One caller budget shared by SDK validation, installation, and workloads.
#[derive(Clone, Debug, Default)]
pub struct DotnetSdkControl {
    pub deadline: Option<Instant>,
    pub cancellation: Option<Arc<AtomicBool>>,
}

impl DotnetSdkControl {
    pub(crate) fn canceled(&self) -> bool {
        self.cancellation
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Acquire))
    }

    pub(crate) fn check(&self) -> Result<(), DotnetSdkError> {
        acacia_process_supervisor::check_cancellation(
            ".NET SDK preparation",
            self.deadline,
            &|| self.canceled(),
        )?;
        Ok(())
    }

    pub(crate) fn lock(&self, file: File, path: &Path) -> Result<FileLock, DotnetSdkError> {
        self.check()?;
        Ok(acacia_process_supervisor::lock_file(
            file,
            &format!("lock .NET SDK installation at {}", path.display()),
            self.deadline,
            &|| self.canceled(),
        )?)
    }
}
