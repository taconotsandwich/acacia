mod bare;

use std::{
    path::{Path, PathBuf},
    rc::Rc,
};

use super::{CapabilityLeaseOwner, CapabilityProbeFacts, CapabilityProbeLease, require_absolute_paths};
#[cfg(test)]
use crate::executable_artifact::executable_identity_token;
use crate::{executable_artifact::ExecutableFileIdentity, host_probe::ScenarioCapability};

pub(crate) use bare::BareToolchainOwner;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct AndroidNdkExecutableIdentities {
    pub(crate) target_clang_wrapper: ExecutableFileIdentity,
    pub(crate) target_clangxx_wrapper: ExecutableFileIdentity,
    pub(crate) clang_driver: ExecutableFileIdentity,
    pub(crate) clangxx_driver: ExecutableFileIdentity,
    pub(crate) lld_linker: ExecutableFileIdentity,
    pub(crate) llvm_ar: ExecutableFileIdentity,
}

impl AndroidNdkExecutableIdentities {
    pub(crate) fn new(
        target_clang_wrapper: ExecutableFileIdentity,
        target_clangxx_wrapper: ExecutableFileIdentity,
        clang_driver: ExecutableFileIdentity,
        clangxx_driver: ExecutableFileIdentity,
        lld_linker: ExecutableFileIdentity,
        llvm_ar: ExecutableFileIdentity,
    ) -> Self {
        Self {
            target_clang_wrapper,
            target_clangxx_wrapper,
            clang_driver,
            clangxx_driver,
            lld_linker,
            llvm_ar,
        }
    }

    fn paths(&self) -> [&Path; 6] {
        [
            self.target_clang_wrapper.canonical_path(),
            self.target_clangxx_wrapper.canonical_path(),
            self.clang_driver.canonical_path(),
            self.clangxx_driver.canonical_path(),
            self.lld_linker.canonical_path(),
            self.llvm_ar.canonical_path(),
        ]
    }
}

/// Retains the NDK-owned target wrappers, their canonical compiler drivers, and
/// the archiver. Wrapper interpretation (`/usr/bin/env`, `bash`, and `dirname`
/// on the reviewed macOS NDK) remains controlled host-system substrate and is
/// deliberately not misrepresented as part of the NDK executable token.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct AndroidToolchainOwner {
    sdk_root: PathBuf,
    ndk_root: PathBuf,
    ndk_bin: PathBuf,
    rustc: ExecutableFileIdentity,
    cargo: ExecutableFileIdentity,
    ndk_tools: AndroidNdkExecutableIdentities,
    target_libdir: PathBuf,
}

impl AndroidToolchainOwner {
    pub(crate) fn from_observed(
        sdk_root: PathBuf,
        ndk_root: PathBuf,
        ndk_bin: PathBuf,
        rustc: ExecutableFileIdentity,
        cargo: ExecutableFileIdentity,
        ndk_tools: AndroidNdkExecutableIdentities,
        target_libdir: PathBuf,
    ) -> Result<Self, String> {
        require_absolute_paths([
            sdk_root.as_path(),
            ndk_root.as_path(),
            ndk_bin.as_path(),
            rustc.canonical_path(),
            cargo.canonical_path(),
            target_libdir.as_path(),
        ])?;
        require_absolute_paths(ndk_tools.paths())?;
        if !ndk_bin.starts_with(&ndk_root) {
            return Err("Android toolchain NDK bin directory is outside its NDK root".to_owned());
        }
        if ndk_tools.paths().into_iter().any(|tool| !tool.starts_with(&ndk_bin)) {
            return Err("Android NDK executables are outside the retained NDK bin".to_owned());
        }
        require_target_libdir_under_rustc(rustc.canonical_path(), &target_libdir)?;
        Ok(Self {
            sdk_root,
            ndk_root,
            ndk_bin,
            rustc,
            cargo,
            ndk_tools,
            target_libdir,
        })
    }

    #[must_use]
    pub(crate) fn sdk_root(&self) -> &Path {
        &self.sdk_root
    }

    #[must_use]
    pub(crate) fn ndk_root(&self) -> &Path {
        &self.ndk_root
    }

    #[cfg(test)]
    #[must_use]
    pub(crate) fn ndk_bin(&self) -> &Path {
        &self.ndk_bin
    }

    #[must_use]
    pub(crate) fn rustc_path(&self) -> &Path {
        self.rustc.canonical_path()
    }
}

/// Retains the Rust compiler, Cargo and the sysroot's rust-lld, and the C
/// compiler cc-rs runs for the target's C sources (zstd-sys among them): the
/// `clang` the repository's tools put first on PATH, handed to the nested
/// build by path rather than through it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct WebToolchainOwner {
    rustc: ExecutableFileIdentity,
    cargo: ExecutableFileIdentity,
    rust_lld: ExecutableFileIdentity,
    c_compiler: ExecutableFileIdentity,
    target_libdir: PathBuf,
}

impl WebToolchainOwner {
    pub(crate) fn from_observed(
        rustc: ExecutableFileIdentity,
        cargo: ExecutableFileIdentity,
        rust_lld: ExecutableFileIdentity,
        c_compiler: ExecutableFileIdentity,
        target_libdir: PathBuf,
    ) -> Result<Self, String> {
        require_absolute_paths([
            rustc.canonical_path(),
            cargo.canonical_path(),
            rust_lld.canonical_path(),
            c_compiler.canonical_path(),
            target_libdir.as_path(),
        ])?;
        require_target_libdir_under_rustc(rustc.canonical_path(), &target_libdir)?;
        require_tool_under_rustc(rustc.canonical_path(), rust_lld.canonical_path())?;
        Ok(Self {
            rustc,
            cargo,
            rust_lld,
            c_compiler,
            target_libdir,
        })
    }

    #[must_use]
    pub(crate) fn rustc_path(&self) -> &Path {
        self.rustc.canonical_path()
    }

    #[cfg(test)]
    #[must_use]
    pub(crate) fn c_compiler_path(&self) -> &Path {
        self.c_compiler.canonical_path()
    }

    #[cfg(test)]
    #[must_use]
    pub(crate) fn target_libdir(&self) -> &Path {
        &self.target_libdir
    }

    #[cfg(test)]
    pub(crate) fn executable_identity_token(&self) -> Result<String, String> {
        executable_identity_token(&[
            ("rustc", &self.rustc),
            ("cargo", &self.cargo),
            ("web-rust-lld", &self.rust_lld),
            ("web-c-compiler", &self.c_compiler),
        ])
    }

    #[cfg(test)]
    pub(crate) fn executable_identity_token_with_wasm_bindgen(
        &self,
        wasm_bindgen: &ExecutableFileIdentity,
    ) -> Result<String, String> {
        executable_identity_token(&[
            ("rustc", &self.rustc),
            ("cargo", &self.cargo),
            ("web-rust-lld", &self.rust_lld),
            ("web-c-compiler", &self.c_compiler),
            ("wasm-bindgen", wasm_bindgen),
        ])
    }
}

#[cfg(test)]
fn rust_lld_path_with_limit(rustc_path: &Path, max_host_entries: usize) -> Result<PathBuf, String> {
    let sysroot = rustc_path
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| "Web toolchain rustc path has no sysroot parent".to_owned())?;
    let rustlib = sysroot.join("lib/rustlib");
    let entries = std::fs::read_dir(&rustlib).map_err(|error| format!("read retained Rust host inventory: {error}"))?;
    let mut candidates = Vec::with_capacity(2);
    for (index, entry) in entries.enumerate() {
        if index >= max_host_entries {
            return Err(format!(
                "retained Rust host inventory exceeds the {max_host_entries}-entry limit"
            ));
        }
        let entry = entry.map_err(|error| format!("read retained Rust host inventory entry: {error}"))?;
        for file_name in ["rust-lld", "rust-lld.exe"] {
            if file_name.ends_with(".exe") && !cfg!(windows) {
                continue;
            }
            let candidate = entry.path().join("bin").join(file_name);
            match std::fs::metadata(&candidate) {
                Ok(metadata) if metadata.is_file() => candidates.push(candidate),
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(format!(
                        "inspect retained Web Rust linker `{}`: {error}",
                        candidate.display()
                    ));
                }
            }
            if candidates.len() > 1 {
                return Err("retained Rust sysroot contains more than one rust-lld candidate".to_owned());
            }
        }
    }
    let [candidate] = candidates.as_slice() else {
        return Err(format!(
            "retained Rust sysroot contains {} rust-lld candidates, expected one",
            candidates.len()
        ));
    };
    candidate
        .canonicalize()
        .map_err(|error| format!("canonicalize retained Web Rust linker: {error}"))
}

#[cfg(test)]
#[path = "../../../tests/host_probe/preflight/lease/toolchain/mod.rs"]
mod tests;

fn require_target_libdir_under_rustc(rustc_path: &Path, target_libdir: &Path) -> Result<(), String> {
    let sysroot = rustc_path
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| "toolchain rustc path has no sysroot parent".to_owned())?;
    if !target_libdir.starts_with(sysroot) {
        return Err("Rust target libdir is outside the retained rustc sysroot".to_owned());
    }
    Ok(())
}

fn require_tool_under_rustc(rustc_path: &Path, tool_path: &Path) -> Result<(), String> {
    let sysroot = rustc_path
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| "toolchain rustc path has no sysroot parent".to_owned())?;
    if !tool_path.starts_with(sysroot) {
        return Err("retained Rust tool is outside the retained rustc sysroot".to_owned());
    }
    Ok(())
}

impl CapabilityProbeLease {
    pub(crate) fn from_android_toolchain_probe(
        probe_id: impl Into<String>,
        facts: CapabilityProbeFacts,
        owner: AndroidToolchainOwner,
    ) -> Result<Self, String> {
        let lease = Self::from_typed_probe(
            ScenarioCapability::AndroidToolchain,
            probe_id,
            facts,
            CapabilityLeaseOwner::AndroidToolchain(Rc::new(owner)),
        )?;
        lease.validate_android_toolchain_facts()?;
        Ok(lease)
    }

    pub(crate) fn from_web_toolchain_probe(
        probe_id: impl Into<String>,
        facts: CapabilityProbeFacts,
        owner: WebToolchainOwner,
    ) -> Result<Self, String> {
        let lease = Self::from_typed_probe(
            ScenarioCapability::WebToolchain,
            probe_id,
            facts,
            CapabilityLeaseOwner::WebToolchain(Rc::new(owner)),
        )?;
        lease.validate_web_toolchain_facts()?;
        Ok(lease)
    }

    pub(crate) fn from_bare_toolchain_probe(
        probe_id: impl Into<String>,
        facts: CapabilityProbeFacts,
        owner: BareToolchainOwner,
    ) -> Result<Self, String> {
        let lease = Self::from_typed_probe(
            ScenarioCapability::BareToolchain,
            probe_id,
            facts,
            CapabilityLeaseOwner::BareToolchain(Rc::new(owner)),
        )?;
        lease.validate_bare_toolchain_facts()?;
        Ok(lease)
    }

    #[cfg(test)]
    pub(crate) fn android_toolchain(&self) -> Result<Rc<AndroidToolchainOwner>, String> {
        self.validate_access(ScenarioCapability::AndroidToolchain)?;
        let CapabilityLeaseOwner::AndroidToolchain(owner) = &self.owner else {
            return Err(self.wrong_owner_error(ScenarioCapability::AndroidToolchain));
        };
        self.validate_android_toolchain_facts()?;
        Ok(Rc::clone(owner))
    }

    #[cfg(test)]
    pub(crate) fn web_toolchain(&self) -> Result<Rc<WebToolchainOwner>, String> {
        self.validate_access(ScenarioCapability::WebToolchain)?;
        let CapabilityLeaseOwner::WebToolchain(owner) = &self.owner else {
            return Err(self.wrong_owner_error(ScenarioCapability::WebToolchain));
        };
        self.validate_web_toolchain_facts()?;
        Ok(Rc::clone(owner))
    }

    pub(crate) fn bare_toolchain(&self) -> Result<Rc<BareToolchainOwner>, String> {
        self.validate_access(ScenarioCapability::BareToolchain)?;
        let CapabilityLeaseOwner::BareToolchain(owner) = &self.owner else {
            return Err(self.wrong_owner_error(ScenarioCapability::BareToolchain));
        };
        self.validate_bare_toolchain_facts()?;
        Ok(Rc::clone(owner))
    }

    fn validate_android_toolchain_facts(&self) -> Result<(), String> {
        let (
            CapabilityProbeFacts::AndroidToolchain {
                sdk_root,
                ndk_root,
                rustc_path,
                target,
            },
            CapabilityLeaseOwner::AndroidToolchain(owner),
        ) = (&self.facts, &self.owner)
        else {
            return Err(self.wrong_owner_error(ScenarioCapability::AndroidToolchain));
        };
        if sdk_root != owner.sdk_root()
            || ndk_root != owner.ndk_root()
            || rustc_path != owner.rustc_path()
            || target != "aarch64-linux-android"
        {
            return Err(format!(
                "capability probe `{}` Android toolchain facts do not exactly describe its \
                 retained owner",
                self.probe_id
            ));
        }
        Ok(())
    }

    fn validate_web_toolchain_facts(&self) -> Result<(), String> {
        let (CapabilityProbeFacts::WebToolchain { rustc_path, target }, CapabilityLeaseOwner::WebToolchain(owner)) =
            (&self.facts, &self.owner)
        else {
            return Err(self.wrong_owner_error(ScenarioCapability::WebToolchain));
        };
        if rustc_path != owner.rustc_path() || target != "wasm32-unknown-unknown" {
            return Err(format!(
                "capability probe `{}` Web toolchain facts do not exactly describe its retained \
                 owner",
                self.probe_id
            ));
        }
        Ok(())
    }

    fn validate_bare_toolchain_facts(&self) -> Result<(), String> {
        let (
            CapabilityProbeFacts::BareToolchain {
                rustup_path,
                rustc_path,
                llvm_nm_path,
                target,
            },
            CapabilityLeaseOwner::BareToolchain(owner),
        ) = (&self.facts, &self.owner)
        else {
            return Err(self.wrong_owner_error(ScenarioCapability::BareToolchain));
        };
        if rustup_path != owner.rustup_path()
            || rustc_path != owner.rustc_path()
            || llvm_nm_path != owner.llvm_nm_path()
            || target != owner.target()
        {
            return Err(format!(
                "capability probe `{}` bare toolchain facts do not exactly describe its retained owner",
                self.probe_id
            ));
        }
        owner.validate_executables_unchanged()
    }
}
