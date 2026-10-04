//! Control values for the SDK-derived ASIO fixture drivers that
//! tests/fixtures/asio/build.py builds.

use std::path::PathBuf;

/// The driver event a fixture emits from its buffer callback while it is set.
pub(crate) const EVENT: &str = "acacia-asio-test-event";

/// A value the fixture drivers read from a file in the temporary directory.
/// Setting the process environment instead would race the libtest and driver
/// threads.
pub(crate) struct FixtureControl(PathBuf);

impl FixtureControl {
    pub(crate) fn new(name: &str) -> Self {
        let control = Self(std::env::temp_dir().join(name));
        control.clear();
        control
    }

    pub(crate) fn set(&self, value: &str) {
        std::fs::write(&self.0, value).unwrap();
    }

    pub(crate) fn clear(&self) {
        // A missing file already means no value.
        let _ = std::fs::remove_file(&self.0);
    }
}

impl Drop for FixtureControl {
    fn drop(&mut self) {
        self.clear();
    }
}
