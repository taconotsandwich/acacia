use std::{fs, path::Path};

use super::ReviewedFeatureExecution;

impl ReviewedFeatureExecution {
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
