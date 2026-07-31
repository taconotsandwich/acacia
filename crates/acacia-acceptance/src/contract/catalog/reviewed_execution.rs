use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug)]
pub struct ReviewedFeatureExecution {
    root: PathBuf,
}

impl ReviewedFeatureExecution {
    pub(super) const fn new(root: PathBuf) -> Self {
        Self { root }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.root
    }
}

impl Drop for ReviewedFeatureExecution {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
