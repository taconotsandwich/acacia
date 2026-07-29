use std::{
    fmt, fs,
    path::{Path, PathBuf},
};

use acacia_asset::{hash_bytes, Sha256Digest};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ExecutableRole {
    AcaciaCli,
    ImportWorker,
    EditorUiDriver,
}

impl ExecutableRole {
    pub(super) const fn environment_variable(self) -> &'static str {
        match self {
            Self::AcaciaCli => "ACACIA_ACCEPTANCE_ACACIA_PATH",
            Self::ImportWorker => "ACACIA_IMPORT_FIXTURE_WORKER_PATH",
            Self::EditorUiDriver => "ACACIA_ACCEPTANCE_EDITOR_UI_DRIVER_PATH",
        }
    }

    const fn file_stem(self) -> &'static str {
        match self {
            Self::AcaciaCli => "acacia",
            Self::ImportWorker => "acacia-import-worker",
            Self::EditorUiDriver => "acacia-editor-ui-driver",
        }
    }

    fn file_name(self) -> String {
        format!("{}{}", self.file_stem(), std::env::consts::EXE_SUFFIX)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct RequiredExecutableArtifact {
    role: ExecutableRole,
    canonical_path: PathBuf,
    sha256: Sha256Digest,
    byte_length: u64,
}

impl RequiredExecutableArtifact {
    pub(super) fn from_environment(role: ExecutableRole) -> Result<Self, ExecutableArtifactError> {
        let variable = role.environment_variable();
        let value = std::env::var_os(variable)
            .ok_or(ExecutableArtifactError::EnvironmentMissing { role, variable })?;
        Self::capture(role, PathBuf::from(value))
    }

    pub(super) fn capture(
        role: ExecutableRole,
        candidate: PathBuf,
    ) -> Result<Self, ExecutableArtifactError> {
        if !candidate.is_absolute() {
            return Err(ExecutableArtifactError::NotAbsolute { role, candidate });
        }
        let canonical_path =
            candidate
                .canonicalize()
                .map_err(|source| ExecutableArtifactError::Resolve {
                    role,
                    candidate: candidate.clone(),
                    source,
                })?;
        if canonical_path != candidate {
            return Err(ExecutableArtifactError::NotCanonical {
                role,
                candidate,
                canonical_path,
            });
        }
        if canonical_path.file_name().and_then(|name| name.to_str())
            != Some(role.file_name().as_str())
        {
            return Err(ExecutableArtifactError::WrongFileName {
                role,
                canonical_path,
                expected: role.file_name(),
            });
        }
        let metadata =
            canonical_path
                .metadata()
                .map_err(|source| ExecutableArtifactError::Metadata {
                    role,
                    canonical_path: canonical_path.clone(),
                    source,
                })?;
        if !metadata.is_file() {
            return Err(ExecutableArtifactError::NotRegularFile {
                role,
                canonical_path,
            });
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;

            if metadata.permissions().mode() & 0o111 == 0 {
                return Err(ExecutableArtifactError::NotExecutable {
                    role,
                    canonical_path,
                });
            }
        }
        let bytes = fs::read(&canonical_path).map_err(|source| ExecutableArtifactError::Read {
            role,
            canonical_path: canonical_path.clone(),
            source,
        })?;
        if bytes.is_empty() {
            return Err(ExecutableArtifactError::Empty {
                role,
                canonical_path,
            });
        }
        Ok(Self {
            role,
            canonical_path,
            sha256: hash_bytes(&bytes),
            byte_length: bytes.len() as u64,
        })
    }

    pub(super) fn validate_unchanged(&self) -> Result<(), ExecutableArtifactError> {
        let observed = Self::capture(self.role, self.canonical_path.clone())?;
        if observed == *self {
            Ok(())
        } else {
            Err(ExecutableArtifactError::Changed {
                expected: Box::new(self.clone()),
                observed: Box::new(observed),
            })
        }
    }

    pub(super) fn canonical_path(&self) -> &Path {
        &self.canonical_path
    }

    pub(super) const fn sha256(&self) -> &Sha256Digest {
        &self.sha256
    }

    pub(super) const fn byte_length(&self) -> u64 {
        self.byte_length
    }
}

#[derive(Debug)]
pub(super) enum ExecutableArtifactError {
    EnvironmentMissing {
        role: ExecutableRole,
        variable: &'static str,
    },
    NotAbsolute {
        role: ExecutableRole,
        candidate: PathBuf,
    },
    Resolve {
        role: ExecutableRole,
        candidate: PathBuf,
        source: std::io::Error,
    },
    NotCanonical {
        role: ExecutableRole,
        candidate: PathBuf,
        canonical_path: PathBuf,
    },
    WrongFileName {
        role: ExecutableRole,
        canonical_path: PathBuf,
        expected: String,
    },
    Metadata {
        role: ExecutableRole,
        canonical_path: PathBuf,
        source: std::io::Error,
    },
    NotRegularFile {
        role: ExecutableRole,
        canonical_path: PathBuf,
    },
    NotExecutable {
        role: ExecutableRole,
        canonical_path: PathBuf,
    },
    Read {
        role: ExecutableRole,
        canonical_path: PathBuf,
        source: std::io::Error,
    },
    Empty {
        role: ExecutableRole,
        canonical_path: PathBuf,
    },
    Changed {
        expected: Box<RequiredExecutableArtifact>,
        observed: Box<RequiredExecutableArtifact>,
    },
}

impl fmt::Display for ExecutableArtifactError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EnvironmentMissing { role, variable } => {
                write!(
                    formatter,
                    "{role:?} requires environment variable `{variable}`"
                )
            }
            Self::NotAbsolute { role, candidate } => {
                write!(
                    formatter,
                    "{role:?} path `{}` is not absolute",
                    candidate.display()
                )
            }
            Self::Resolve {
                role,
                candidate,
                source,
            } => write!(
                formatter,
                "cannot resolve {role:?} path `{}`: {source}",
                candidate.display()
            ),
            Self::NotCanonical {
                role,
                candidate,
                canonical_path,
            } => write!(
                formatter,
                "{role:?} path `{}` is not canonical `{}`",
                candidate.display(),
                canonical_path.display()
            ),
            Self::WrongFileName {
                role,
                canonical_path,
                expected,
            } => write!(
                formatter,
                "{role:?} path `{}` does not have required name `{expected}`",
                canonical_path.display()
            ),
            Self::Metadata {
                role,
                canonical_path,
                source,
            } => write!(
                formatter,
                "cannot inspect {role:?} path `{}`: {source}",
                canonical_path.display()
            ),
            Self::NotRegularFile {
                role,
                canonical_path,
            } => write!(
                formatter,
                "{role:?} path `{}` is not a regular file",
                canonical_path.display()
            ),
            Self::NotExecutable {
                role,
                canonical_path,
            } => write!(
                formatter,
                "{role:?} path `{}` is not executable",
                canonical_path.display()
            ),
            Self::Read {
                role,
                canonical_path,
                source,
            } => write!(
                formatter,
                "cannot read {role:?} path `{}`: {source}",
                canonical_path.display()
            ),
            Self::Empty {
                role,
                canonical_path,
            } => write!(
                formatter,
                "{role:?} path `{}` is empty",
                canonical_path.display()
            ),
            Self::Changed { expected, observed } => write!(
                formatter,
                "{:?} executable changed at `{}`: expected {} bytes {}, observed {} bytes {}",
                expected.role,
                expected.canonical_path.display(),
                expected.byte_length,
                expected.sha256,
                observed.byte_length,
                observed.sha256
            ),
        }
    }
}

impl std::error::Error for ExecutableArtifactError {}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

    struct TempExecutable {
        root: PathBuf,
        path: PathBuf,
    }

    impl TempExecutable {
        fn new(role: ExecutableRole, bytes: &[u8]) -> Self {
            let root = std::env::temp_dir().join(format!(
                "acacia-required-executable-{}-{}",
                std::process::id(),
                NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&root).unwrap();
            let root = root.canonicalize().unwrap();
            let path = root.join(role.file_name());
            fs::write(&path, bytes).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;

                let mut permissions = path.metadata().unwrap().permissions();
                permissions.set_mode(0o755);
                fs::set_permissions(&path, permissions).unwrap();
            }
            Self { root, path }
        }
    }

    impl Drop for TempExecutable {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.root).unwrap();
        }
    }

    #[test]
    fn capture_binds_exact_canonical_executable_bytes() {
        for role in [
            ExecutableRole::AcaciaCli,
            ExecutableRole::ImportWorker,
            ExecutableRole::EditorUiDriver,
        ] {
            let fixture = TempExecutable::new(role, b"reviewed executable bytes");
            let artifact = RequiredExecutableArtifact::capture(role, fixture.path.clone()).unwrap();
            assert_eq!(artifact.canonical_path(), fixture.path);
            assert_eq!(artifact.sha256(), &hash_bytes(b"reviewed executable bytes"));
            assert_eq!(artifact.byte_length(), 25);
            artifact.validate_unchanged().unwrap();
        }
    }

    #[test]
    fn capture_rejects_relative_wrong_name_directory_and_non_executable_inputs() {
        assert!(matches!(
            RequiredExecutableArtifact::capture(ExecutableRole::AcaciaCli, PathBuf::from("acacia")),
            Err(ExecutableArtifactError::NotAbsolute { .. })
        ));

        let fixture = TempExecutable::new(ExecutableRole::AcaciaCli, b"binary");
        let wrong_name = fixture.root.join("renamed");
        fs::rename(&fixture.path, &wrong_name).unwrap();
        assert!(matches!(
            RequiredExecutableArtifact::capture(ExecutableRole::AcaciaCli, wrong_name),
            Err(ExecutableArtifactError::WrongFileName { .. })
        ));

        let directory = TempExecutable::new(ExecutableRole::ImportWorker, b"binary");
        fs::remove_file(&directory.path).unwrap();
        fs::create_dir(&directory.path).unwrap();
        assert!(matches!(
            RequiredExecutableArtifact::capture(
                ExecutableRole::ImportWorker,
                directory.path.clone()
            ),
            Err(ExecutableArtifactError::NotRegularFile { .. })
        ));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;

            let non_executable = TempExecutable::new(ExecutableRole::EditorUiDriver, b"binary");
            let mut permissions = non_executable.path.metadata().unwrap().permissions();
            permissions.set_mode(0o644);
            fs::set_permissions(&non_executable.path, permissions).unwrap();
            assert!(matches!(
                RequiredExecutableArtifact::capture(
                    ExecutableRole::EditorUiDriver,
                    non_executable.path.clone()
                ),
                Err(ExecutableArtifactError::NotExecutable { .. })
            ));
        }
    }

    #[test]
    fn validation_detects_replaced_executable_bytes() {
        let fixture = TempExecutable::new(ExecutableRole::ImportWorker, b"first binary");
        let artifact =
            RequiredExecutableArtifact::capture(ExecutableRole::ImportWorker, fixture.path.clone())
                .unwrap();
        fs::write(&fixture.path, b"second binary").unwrap();
        assert!(matches!(
            artifact.validate_unchanged(),
            Err(ExecutableArtifactError::Changed { .. })
        ));
    }
}
