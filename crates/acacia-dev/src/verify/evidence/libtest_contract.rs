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
pub(crate) struct LibtestOutcome {
    pub(crate) required_tests: Vec<&'static str>,
    pub(crate) expected_ignored: Vec<&'static str>,
    pub(crate) expected_skipped: Vec<&'static str>,
    pub(crate) expected_executed: usize,
    pub(crate) passed_inventory_digest: Option<&'static str>,
}

impl LibtestOutcome {
    pub(crate) fn new(required_tests: Vec<&'static str>, expected_executed: usize) -> Self {
        Self {
            required_tests,
            expected_ignored: Vec::new(),
            expected_skipped: Vec::new(),
            expected_executed,
            passed_inventory_digest: None,
        }
    }

    pub(crate) fn with_expected_ignored(mut self, tests: Vec<&'static str>) -> Self {
        self.expected_ignored = tests;
        self
    }

    pub(crate) const fn with_passed_inventory_digest(mut self, digest: &'static str) -> Self {
        self.passed_inventory_digest = Some(digest);
        self
    }

    fn to_json(&self) -> Value {
        json!({
            "requiredTests": self.required_tests,
            "expectedIgnored": self.expected_ignored,
            "expectedSkipped": self.expected_skipped,
            "expectedExecuted": self.expected_executed,
            "passedInventoryDigest": self.passed_inventory_digest,
        })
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

    pub(super) fn values(&self) -> [(&'static str, Option<&T>); 3] {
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

    fn map(mut self, update: impl Fn(&mut T)) -> Self {
        for value in [
            &mut self.macos_aarch64,
            &mut self.linux_x86_64,
            &mut self.windows_x86_64,
        ]
        .into_iter()
        .flatten()
        {
            update(value);
        }
        self
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct LibtestSuite {
    pub(crate) package: &'static str,
    pub(crate) target: CargoTestTarget,
    pub(crate) expectations: HostExpectations<LibtestOutcome>,
}

impl LibtestSuite {
    pub(crate) fn new(
        package: &'static str,
        target: CargoTestTarget,
        required_tests: Vec<&'static str>,
        expected_executed: usize,
    ) -> Self {
        Self::for_hosts(
            package,
            target,
            HostExpectations::uniform(LibtestOutcome::new(required_tests, expected_executed)),
        )
    }

    pub(crate) const fn for_hosts(
        package: &'static str,
        target: CargoTestTarget,
        expectations: HostExpectations<LibtestOutcome>,
    ) -> Self {
        Self {
            package,
            target,
            expectations,
        }
    }

    pub(crate) fn with_expected_ignored(mut self, tests: Vec<&'static str>) -> Self {
        self.expectations = self.expectations.map(|outcome| {
            outcome.expected_ignored.clone_from(&tests);
        });
        self
    }

    pub(crate) fn with_passed_inventory_digest(mut self, digest: &'static str) -> Self {
        self.expectations = self
            .expectations
            .map(|outcome| outcome.passed_inventory_digest = Some(digest));
        self
    }

    pub(crate) fn with_pending_passed_inventory_digest(mut self, digest: &'static str) -> Self {
        self.expectations = self.expectations.map(|outcome| {
            if outcome.required_tests.len() != outcome.expected_executed
                && outcome.passed_inventory_digest.is_none()
            {
                outcome.passed_inventory_digest = Some(digest);
            }
        });
        self
    }

    #[cfg(test)]
    pub(crate) fn with_expected_skipped(mut self, tests: Vec<&'static str>) -> Self {
        self.expectations = self.expectations.map(|outcome| {
            outcome.expected_skipped.clone_from(&tests);
        });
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

    pub(crate) fn current_outcome(&self) -> Option<&LibtestOutcome> {
        self.expectations.current()
    }

    pub(crate) fn descriptor(&self) -> String {
        format!("{}:{}", self.package, self.target.descriptor())
    }

    fn to_json(&self) -> Value {
        let selected = self.current_outcome();
        json!({
            "package": self.package,
            "target": self.target.to_json(),
            "selectedHost": selected_host_triple(),
            "requiredTests": selected.map(|outcome| &outcome.required_tests),
            "expectedIgnored": selected.map(|outcome| &outcome.expected_ignored),
            "expectedSkipped": selected.map(|outcome| &outcome.expected_skipped),
            "expectedExecuted": selected.map(|outcome| outcome.expected_executed),
            "passedInventoryDigest": selected.and_then(|outcome| outcome.passed_inventory_digest),
            "expectations": {
                "aarch64-apple-darwin": host_outcome_json(self.expectations.macos_aarch64.as_ref()),
                "x86_64-unknown-linux-gnu": host_outcome_json(self.expectations.linux_x86_64.as_ref()),
                "x86_64-pc-windows-msvc": host_outcome_json(self.expectations.windows_x86_64.as_ref()),
            },
        })
    }
}

fn host_outcome_json(outcome: Option<&LibtestOutcome>) -> Value {
    match outcome {
        Some(outcome) => json!({
            "applicable": true,
            "outcome": outcome.to_json(),
        }),
        None => json!({ "applicable": false }),
    }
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

    #[cfg(test)]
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct LibtestTarget {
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

    pub(crate) fn current_expected_executed(&self) -> Option<usize> {
        self.required_suites
            .iter()
            .try_fold(0usize, |total, suite| {
                total.checked_add(suite.current_outcome()?.expected_executed)
            })
    }

    pub(super) fn descriptor(&self) -> String {
        format!(
            "package={}:target={}:selection={:?}:suites={:?}:selected-host={}:expected={:?}",
            self.packages.join(","),
            self.cargo_target().descriptor(),
            self.selection,
            self.required_suites,
            selected_host_triple(),
            self.current_expected_executed()
        )
    }

    pub(super) fn to_json(&self) -> Value {
        json!({
            "kind": "libtest-target",
            "packages": self.packages,
            "target": self.cargo_target().to_json(),
            "expectation": "executing",
            "selectedHost": selected_host_triple(),
            "selection": self.selection.to_json(),
            "requiredSuites": self.required_suites.iter().map(LibtestSuite::to_json).collect::<Vec<_>>(),
            "expectedExecuted": self.current_expected_executed(),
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
