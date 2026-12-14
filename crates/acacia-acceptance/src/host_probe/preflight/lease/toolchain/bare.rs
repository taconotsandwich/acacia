use std::path::Path;

use crate::executable_artifact::ExecutableFileIdentity;

use super::{require_absolute_paths, require_tool_under_rustc};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct BareToolchainOwner {
    rustup: ExecutableFileIdentity,
    rustc: ExecutableFileIdentity,
    llvm_nm: ExecutableFileIdentity,
    target: String,
}

impl BareToolchainOwner {
    pub(crate) fn from_observed(
        rustup: ExecutableFileIdentity,
        rustc: ExecutableFileIdentity,
        llvm_nm: ExecutableFileIdentity,
        target: String,
    ) -> Result<Self, String> {
        Self::validate_facts(
            rustup.canonical_path(),
            rustc.canonical_path(),
            llvm_nm.canonical_path(),
            &target,
        )?;
        require_tool_under_rustc(rustc.canonical_path(), llvm_nm.canonical_path())?;
        Ok(Self {
            rustup,
            rustc,
            llvm_nm,
            target,
        })
    }

    pub(crate) fn validate_facts(
        rustup_path: &Path,
        rustc_path: &Path,
        llvm_nm_path: &Path,
        target: &str,
    ) -> Result<(), String> {
        require_absolute_paths([rustup_path, rustc_path, llvm_nm_path])?;
        if target != "aarch64-unknown-none" {
            return Err("bare capability probe target must be `aarch64-unknown-none`".to_owned());
        }
        Ok(())
    }

    #[must_use]
    pub(crate) fn rustup_path(&self) -> &Path {
        self.rustup.canonical_path()
    }

    #[must_use]
    pub(crate) fn rustc_path(&self) -> &Path {
        self.rustc.canonical_path()
    }

    #[must_use]
    pub(crate) fn llvm_nm_path(&self) -> &Path {
        self.llvm_nm.canonical_path()
    }

    #[must_use]
    pub(crate) fn target(&self) -> &str {
        &self.target
    }

    pub(crate) fn validate_executables_unchanged(&self) -> Result<(), String> {
        for (label, executable) in [
            ("rustup", &self.rustup),
            ("Rust compiler", &self.rustc),
            ("llvm-nm", &self.llvm_nm),
        ] {
            executable
                .validate_unchanged()
                .map_err(|error| format!("{label} identity changed after bare-toolchain probe: {error}"))?;
        }
        Ok(())
    }
}
