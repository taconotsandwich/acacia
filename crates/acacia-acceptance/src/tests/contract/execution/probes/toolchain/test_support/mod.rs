use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    io,
    path::{Path, PathBuf},
};

use super::{
    ANDROID_RUST_TARGET, MAX_PROBE_DIRECTORY_ENTRIES, ProbeCommandOutput, ProbeSystem,
    RustTargetCompileOutput, WEB_RUST_TARGET,
};

#[derive(Default)]
pub(crate) struct TestProbeSystem {
    root: PathBuf,
    host_os: String,
    host_arch: String,
    variables: BTreeMap<String, OsString>,
    path_directories: Vec<PathBuf>,
    directories: BTreeSet<PathBuf>,
    files: BTreeMap<PathBuf, Vec<u8>>,
    links: BTreeMap<PathBuf, PathBuf>,
    commands: BTreeMap<(PathBuf, Vec<String>), io::Result<ProbeCommandOutput>>,
    target_compilations: BTreeMap<(PathBuf, String), io::Result<RustTargetCompileOutput>>,
}

impl TestProbeSystem {
    pub(crate) fn new(label: &str) -> Self {
        let root = std::env::temp_dir()
            .join("acacia-capability-probe-tests")
            .join(label);
        let mut system = Self {
            root: root.clone(),
            host_os: "linux".to_owned(),
            host_arch: "x86_64".to_owned(),
            ..Self::default()
        };
        system.add_dir(root);
        system
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn set_host(&mut self, os: &str, architecture: &str) {
        self.host_os = os.to_owned();
        self.host_arch = architecture.to_owned();
    }

    pub(crate) fn set_var(&mut self, name: &str, value: impl Into<OsString>) {
        self.variables.insert(name.to_owned(), value.into());
    }

    pub(crate) fn add_path_directory(&mut self, path: PathBuf) {
        self.add_dir(path.clone());
        self.path_directories.push(path);
    }

    pub(crate) fn add_dir(&mut self, path: PathBuf) {
        let mut current = Some(path.as_path());
        while let Some(directory) = current {
            self.directories.insert(directory.to_path_buf());
            current = directory.parent();
        }
    }

    pub(crate) fn add_file(&mut self, path: PathBuf) {
        if let Some(parent) = path.parent() {
            self.add_dir(parent.to_path_buf());
        }
        self.files
            .insert(path, b"reviewed executable bytes".to_vec());
    }

    /// A link at `link` that resolves to `target`.
    pub(crate) fn add_link(&mut self, link: PathBuf, target: PathBuf) {
        if let Some(parent) = link.parent() {
            self.add_dir(parent.to_path_buf());
        }
        self.links.insert(link, target);
    }

    fn resolve_link<'a>(&'a self, path: &'a Path) -> &'a Path {
        self.links.get(path).map_or(path, PathBuf::as_path)
    }

    pub(crate) fn remove_dir_tree(&mut self, path: &Path) {
        self.directories
            .retain(|candidate| !candidate.starts_with(path));
        self.files
            .retain(|candidate, _| !candidate.starts_with(path));
    }

    pub(crate) fn remove_file(&mut self, path: &Path) {
        self.files.remove(path);
    }

    pub(crate) fn command(
        &mut self,
        program: PathBuf,
        arguments: &[&str],
        success: bool,
        stdout: &str,
        stderr: &str,
    ) {
        self.commands.insert(
            (
                program,
                arguments.iter().map(|value| (*value).to_owned()).collect(),
            ),
            Ok(ProbeCommandOutput {
                success,
                stdout: stdout.as_bytes().to_vec(),
                stderr: stderr.as_bytes().to_vec(),
            }),
        );
    }

    pub(crate) fn target_compilation(
        &mut self,
        rustc: PathBuf,
        target: &str,
        success: bool,
        artifact: Vec<u8>,
        stderr: &str,
    ) {
        self.target_compilations.insert(
            (rustc, target.to_owned()),
            Ok(RustTargetCompileOutput {
                command: ProbeCommandOutput {
                    success,
                    stdout: Vec::new(),
                    stderr: stderr.as_bytes().to_vec(),
                },
                artifact,
            }),
        );
    }

    pub(crate) fn successful_target_compilation(&mut self, rustc: PathBuf, target: &str) {
        let artifact = match target {
            WEB_RUST_TARGET => vec![
                0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x01, 0x04, 0x01, 0x60, 0x00, 0x00,
                0x03, 0x02, 0x01, 0x00, 0x0a, 0x04, 0x01, 0x02, 0x00, 0x0b,
            ],
            ANDROID_RUST_TARGET => {
                let mut artifact = b"rust\0\0\0reviewed metadata".to_vec();
                artifact.resize(128, 0xa5);
                artifact
            }
            _ => panic!("unsupported fake Rust target `{target}`"),
        };
        self.target_compilation(rustc, target, true, artifact, "");
    }

    pub(crate) fn target_compilation_error(
        &mut self,
        rustc: PathBuf,
        target: &str,
        kind: io::ErrorKind,
        message: &str,
    ) {
        self.target_compilations.insert(
            (rustc, target.to_owned()),
            Err(io::Error::new(kind, message.to_owned())),
        );
    }
}

impl ProbeSystem for TestProbeSystem {
    fn host_os(&self) -> &str {
        &self.host_os
    }

    fn host_arch(&self) -> &str {
        &self.host_arch
    }

    fn var_os(&self, name: &str) -> Option<OsString> {
        if name == "PATH" {
            return std::env::join_paths(&self.path_directories).ok();
        }
        self.variables.get(name).cloned()
    }

    fn current_dir(&self) -> io::Result<PathBuf> {
        Ok(self.root.clone())
    }

    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        let path = self.resolve_link(path);
        if self.is_dir(path) || self.is_file(path) {
            Ok(path.to_path_buf())
        } else {
            Err(io::Error::new(io::ErrorKind::NotFound, "not found"))
        }
    }

    fn is_dir(&self, path: &Path) -> bool {
        self.directories.contains(path)
    }

    fn is_file(&self, path: &Path) -> bool {
        self.files.contains_key(self.resolve_link(path))
    }

    fn read_file(&self, path: &Path) -> io::Result<Vec<u8>> {
        self.files
            .get(self.resolve_link(path))
            .cloned()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "not found"))
    }

    fn read_dir(&self, path: &Path) -> io::Result<Vec<PathBuf>> {
        if !self.is_dir(path) {
            return Err(io::Error::new(io::ErrorKind::NotFound, "not found"));
        }
        let mut entries = self
            .directories
            .iter()
            .chain(self.files.keys())
            .filter(|entry| entry.parent() == Some(path))
            .cloned()
            .collect::<Vec<_>>();
        entries.sort();
        entries.dedup();
        if entries.len() > MAX_PROBE_DIRECTORY_ENTRIES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "fake probe directory exceeds the concrete entry limit",
            ));
        }
        Ok(entries)
    }

    fn run(&self, program: &Path, arguments: &[&str]) -> io::Result<ProbeCommandOutput> {
        let key = (
            program.to_path_buf(),
            arguments.iter().map(|value| (*value).to_owned()).collect(),
        );
        match self.commands.get(&key) {
            Some(Ok(output)) => Ok(output.clone()),
            Some(Err(error)) => Err(io::Error::new(error.kind(), error.to_string())),
            None => Err(io::Error::new(
                io::ErrorKind::NotFound,
                "unregistered fake command",
            )),
        }
    }

    fn compile_rust_target(
        &self,
        rustc: &Path,
        target: &str,
    ) -> io::Result<RustTargetCompileOutput> {
        match self
            .target_compilations
            .get(&(rustc.to_path_buf(), target.to_owned()))
        {
            Some(Ok(output)) => Ok(output.clone()),
            Some(Err(error)) => Err(io::Error::new(error.kind(), error.to_string())),
            None => Err(io::Error::new(
                io::ErrorKind::NotFound,
                "unregistered fake target compilation",
            )),
        }
    }
}
