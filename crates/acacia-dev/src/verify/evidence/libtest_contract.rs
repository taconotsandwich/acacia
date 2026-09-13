use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CargoTestTarget {
    Default,
    Lib,
    Bin(&'static str),
    IntegrationTest(&'static str),
    DocTests(&'static str),
}

impl CargoTestTarget {
    pub(crate) fn descriptor(self) -> String {
        match self {
            Self::Default => "default".to_string(),
            Self::Lib => "lib".to_string(),
            Self::Bin(name) => format!("bin:{name}"),
            Self::IntegrationTest(name) => format!("test:{name}"),
            Self::DocTests(name) => format!("doc-tests:{name}"),
        }
    }

    fn to_json(self) -> Value {
        match self {
            Self::Default => json!({ "kind": "default" }),
            Self::Lib => json!({ "kind": "lib" }),
            Self::Bin(name) => json!({ "kind": "bin", "name": name }),
            Self::IntegrationTest(name) => {
                json!({ "kind": "integration-test", "name": name })
            }
            Self::DocTests(name) => json!({ "kind": "doc-tests", "name": name }),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct HostExpectations<T> {
    pub(crate) macos_aarch64: Option<T>,
    pub(crate) linux_x86_64: Option<T>,
    pub(crate) windows_x86_64: Option<T>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ModeledHostScope {
    UnixDesktop,
    LinuxX86_64,
    MacosAarch64,
}

/// The host triples a scope covers, or every modeled host when there is no
/// scope.
impl<T> HostExpectations<T> {
    pub(crate) const fn new(macos_aarch64: T, linux_x86_64: T, windows_x86_64: T) -> Self {
        Self {
            macos_aarch64: Some(macos_aarch64),
            linux_x86_64: Some(linux_x86_64),
            windows_x86_64: Some(windows_x86_64),
        }
    }

    pub(crate) const fn unix(macos_aarch64: T, linux_x86_64: T) -> Self {
        Self {
            macos_aarch64: Some(macos_aarch64),
            linux_x86_64: Some(linux_x86_64),
            windows_x86_64: None,
        }
    }

    fn current(&self) -> Option<&T> {
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        {
            self.macos_aarch64.as_ref()
        }
        #[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
        {
            self.linux_x86_64.as_ref()
        }
        #[cfg(all(target_os = "windows", target_arch = "x86_64", target_env = "msvc"))]
        {
            self.windows_x86_64.as_ref()
        }
        #[cfg(not(any(
            all(target_os = "macos", target_arch = "aarch64"),
            all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"),
            all(target_os = "windows", target_arch = "x86_64", target_env = "msvc")
        )))]
        {
            None
        }
    }

    pub(crate) fn values(&self) -> [(&'static str, Option<&T>); 3] {
        [
            ("aarch64-apple-darwin", self.macos_aarch64.as_ref()),
            ("x86_64-unknown-linux-gnu", self.linux_x86_64.as_ref()),
            ("x86_64-pc-windows-msvc", self.windows_x86_64.as_ref()),
        ]
    }

    fn retain_scope(&mut self, scope: ModeledHostScope) {
        match scope {
            ModeledHostScope::UnixDesktop => {
                self.windows_x86_64 = None;
            }
            ModeledHostScope::LinuxX86_64 => {
                self.macos_aarch64 = None;
                self.windows_x86_64 = None;
            }
            ModeledHostScope::MacosAarch64 => {
                self.linux_x86_64 = None;
                self.windows_x86_64 = None;
            }
        }
    }
}

impl<T: Clone> HostExpectations<T> {
    fn uniform(value: T) -> Self {
        Self {
            macos_aarch64: Some(value.clone()),
            linux_x86_64: Some(value.clone()),
            windows_x86_64: Some(value),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct LibtestSuite {
    pub(crate) package: &'static str,
    pub(crate) target: CargoTestTarget,
    pub(crate) lib_runner: Option<&'static str>,
    /// Which modeled hosts this target is expected to run on. The payload is
    /// unit because a suite says only that the target exists and executes here;
    /// whether its tests pass is libtest's own exit status to report.
    pub(crate) expectations: HostExpectations<()>,
}

impl LibtestSuite {
    pub(crate) fn new(package: &'static str, target: CargoTestTarget) -> Self {
        Self::for_hosts(package, target, HostExpectations::uniform(()))
    }

    pub(crate) const fn for_hosts(
        package: &'static str,
        target: CargoTestTarget,
        expectations: HostExpectations<()>,
    ) -> Self {
        Self {
            package,
            target,
            lib_runner: None,
            expectations,
        }
    }

    pub(crate) const fn with_lib_runner(mut self, lib_runner: Option<&'static str>) -> Self {
        self.lib_runner = lib_runner;
        self
    }

    pub(crate) fn unix_only(mut self) -> Self {
        self.expectations
            .retain_scope(ModeledHostScope::UnixDesktop);
        self
    }

    pub(super) fn retain_scope(&mut self, scope: ModeledHostScope) {
        self.expectations.retain_scope(scope);
    }

    pub(crate) fn applies_to_current_host(&self) -> bool {
        self.expectations.current().is_some()
    }

    pub(crate) fn descriptor(&self) -> String {
        format!("{}:{}", self.package, self.target.descriptor())
    }

    fn to_json(&self) -> Value {
        json!({
            "package": self.package,
            "target": self.target.to_json(),
            "selectedHost": selected_host_triple(),
            "expectations": {
                "aarch64-apple-darwin": host_applicable_json(self.expectations.macos_aarch64.as_ref()),
                "x86_64-unknown-linux-gnu": host_applicable_json(self.expectations.linux_x86_64.as_ref()),
                "x86_64-pc-windows-msvc": host_applicable_json(self.expectations.windows_x86_64.as_ref()),
            },
        })
    }
}

fn host_applicable_json(applicable: Option<&()>) -> Value {
    json!({ "applicable": applicable.is_some() })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct LibtestSelection {
    pub(crate) filter: Option<&'static str>,
    pub(crate) exact: bool,
    pub(crate) ignored_only: bool,
    pub(crate) include_ignored: bool,
    pub(crate) package_wide: bool,
}

impl LibtestSelection {
    pub(crate) const fn new(filter: Option<&'static str>, exact: bool, ignored_only: bool) -> Self {
        Self {
            filter,
            exact,
            ignored_only,
            include_ignored: false,
            package_wide: false,
        }
    }

    pub(crate) const fn with_include_ignored(mut self, include_ignored: bool) -> Self {
        self.include_ignored = include_ignored;
        self
    }

    pub(crate) const fn with_package_wide(mut self, package_wide: bool) -> Self {
        self.package_wide = package_wide;
        self
    }

    fn to_json(self) -> Value {
        json!({
            "filter": self.filter,
            "exact": self.exact,
            "ignoredOnly": self.ignored_only,
            "includeIgnored": self.include_ignored,
            "packageWide": self.package_wide,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LibtestRunner {
    Cargo,
    Nextest,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct LibtestTarget {
    pub(crate) runner: LibtestRunner,
    pub(crate) packages: Vec<&'static str>,
    pub(crate) selection: LibtestSelection,
    pub(crate) required_suites: Vec<LibtestSuite>,
}

impl LibtestTarget {
    pub(crate) fn cargo_target(&self) -> CargoTestTarget {
        if self.selection.package_wide {
            return CargoTestTarget::Default;
        }
        match self.required_suites.as_slice() {
            [suite] if self.packages.as_slice() == [suite.package] => suite.target,
            _ => CargoTestTarget::Default,
        }
    }

    pub(super) fn descriptor(&self) -> String {
        format!(
            "runner={:?}:package={}:target={}:selection={:?}:suites={:?}:selected-host={}",
            self.runner,
            self.packages.join(","),
            self.cargo_target().descriptor(),
            self.selection,
            self.required_suites,
            selected_host_triple()
        )
    }

    pub(super) fn to_json(&self) -> Value {
        json!({
            "kind": "libtest-target",
            "runner": match self.runner { LibtestRunner::Cargo => "cargo", LibtestRunner::Nextest => "nextest" },
            "packages": self.packages,
            "target": self.cargo_target().to_json(),
            "expectation": "executing",
            "selectedHost": selected_host_triple(),
            "selection": self.selection.to_json(),
            "requiredSuites": self.required_suites.iter().map(LibtestSuite::to_json).collect::<Vec<_>>(),
        })
    }
}

pub(crate) const fn current_host_triple() -> Option<&'static str> {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        Some("aarch64-apple-darwin")
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
    {
        Some("x86_64-unknown-linux-gnu")
    }
    #[cfg(all(target_os = "windows", target_arch = "x86_64", target_env = "msvc"))]
    {
        Some("x86_64-pc-windows-msvc")
    }
    #[cfg(not(any(
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"),
        all(target_os = "windows", target_arch = "x86_64", target_env = "msvc")
    )))]
    {
        None
    }
}

const fn selected_host_triple() -> &'static str {
    match current_host_triple() {
        Some(triple) => triple,
        None => "unsupported",
    }
}
