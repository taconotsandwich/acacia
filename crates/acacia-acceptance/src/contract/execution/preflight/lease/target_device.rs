use std::{path::Path, path::PathBuf, rc::Rc};

use acacia_asset::Sha256Digest;

use super::{CapabilityLeaseOwner, CapabilityProbeFacts, CapabilityProbeLease};
use crate::{
    executable_artifact::{ExecutableFileIdentity, ExecutableRole, RequiredExecutableArtifact},
    PlatformTarget, ScenarioCapability,
};

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct TargetDeviceOwner {
    target: PlatformTarget,
    runner: RequiredExecutableArtifact,
    device_id: String,
    adb: Option<ExecutableFileIdentity>,
}

impl TargetDeviceOwner {
    pub(crate) fn capture(
        target: PlatformTarget,
        runner_path: PathBuf,
        device_id: String,
        adb: Option<ExecutableFileIdentity>,
    ) -> Result<Self, String> {
        if !matches!(
            target,
            PlatformTarget::Windows | PlatformTarget::Ios | PlatformTarget::Android
        ) {
            return Err(format!(
                "target-device owner cannot retain non-runtime target `{target}`"
            ));
        }
        if device_id.trim().is_empty() {
            return Err("target-device owner device ID must not be empty".to_owned());
        }
        match (target, &adb) {
            (PlatformTarget::Android, None) => {
                return Err("Android target-device owner requires the Android SDK adb".to_owned());
            }
            (PlatformTarget::Windows | PlatformTarget::Ios, Some(_)) => {
                return Err(format!(
                    "target-device owner for `{target}` cannot retain an Android SDK adb"
                ));
            }
            _ => {}
        }
        let runner =
            RequiredExecutableArtifact::capture(ExecutableRole::TargetDeviceRunner, runner_path)
                .map_err(|error| format!("capture exact target-device runner: {error}"))?;
        runner.canonical_path().to_str().ok_or_else(|| {
            format!(
                "target-device runner path is not UTF-8: {}",
                runner.canonical_path().display()
            )
        })?;
        Ok(Self {
            target,
            runner,
            device_id,
            adb,
        })
    }

    #[must_use]
    pub(crate) const fn target(&self) -> PlatformTarget {
        self.target
    }

    #[must_use]
    pub(crate) fn runner_path(&self) -> &Path {
        self.runner.canonical_path()
    }

    #[must_use]
    pub(crate) fn device_id(&self) -> &str {
        &self.device_id
    }

    /// The Android SDK platform-tools directory holding the retained adb.
    #[must_use]
    pub(crate) fn adb_directory(&self) -> Option<&Path> {
        self.adb
            .as_ref()
            .and_then(|adb| adb.canonical_path().parent())
    }

    #[must_use]
    pub(crate) const fn runner_byte_length(&self) -> u64 {
        self.runner.byte_length()
    }

    #[must_use]
    pub(crate) const fn runner_digest(&self) -> &Sha256Digest {
        self.runner.sha256()
    }

    pub(crate) fn facts(&self) -> CapabilityProbeFacts {
        CapabilityProbeFacts::TargetDevice {
            target: self.target,
            runner: self
                .runner
                .canonical_path()
                .to_str()
                .expect("target-device owner rejects non-UTF-8 runner paths")
                .to_owned(),
            device_id: self.device_id.clone(),
        }
    }

    pub(crate) fn validate_unchanged(&self) -> Result<(), String> {
        self.runner
            .validate_unchanged()
            .map_err(|error| format!("validate exact target-device runner: {error}"))?;
        if let Some(adb) = &self.adb {
            adb.validate_unchanged()
                .map_err(|error| format!("validate retained Android SDK adb: {error}"))?;
        }
        Ok(())
    }
}

impl CapabilityProbeLease {
    pub(crate) fn from_target_device_probe(
        probe_id: impl Into<String>,
        facts: CapabilityProbeFacts,
        owner: TargetDeviceOwner,
    ) -> Result<Self, String> {
        let lease = Self::from_typed_probe(
            ScenarioCapability::TargetDevice,
            probe_id,
            facts,
            CapabilityLeaseOwner::TargetDevice(Rc::new(owner)),
        )?;
        lease.validate_target_device_facts()?;
        Ok(lease)
    }

    pub(crate) fn target_device(&self) -> Result<Rc<TargetDeviceOwner>, String> {
        self.validate_access(ScenarioCapability::TargetDevice)?;
        let CapabilityLeaseOwner::TargetDevice(owner) = &self.owner else {
            return Err(self.wrong_owner_error(ScenarioCapability::TargetDevice));
        };
        self.validate_target_device_facts()?;
        owner.validate_unchanged()?;
        Ok(Rc::clone(owner))
    }

    fn validate_target_device_facts(&self) -> Result<(), String> {
        let (
            CapabilityProbeFacts::TargetDevice {
                target,
                runner,
                device_id,
            },
            CapabilityLeaseOwner::TargetDevice(owner),
        ) = (&self.facts, &self.owner)
        else {
            return Err(self.wrong_owner_error(ScenarioCapability::TargetDevice));
        };
        let owner_runner = owner.runner_path().to_str().ok_or_else(|| {
            format!(
                "capability probe `{}` retained a non-UTF-8 target-device runner",
                self.probe_id
            )
        })?;
        if *target == owner.target() && runner == owner_runner && device_id == owner.device_id() {
            Ok(())
        } else {
            Err(format!(
                "capability probe `{}` target-device facts do not exactly describe its retained \
                 runner and device",
                self.probe_id
            ))
        }
    }
}
