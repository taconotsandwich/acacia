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
    /// Every test name the suite was recorded passing, or `None` when the
    /// inventory files carry no section for it.
    ///
    /// `None` is not "no tests": a suite that genuinely runs none is recorded
    /// as an empty list. It means nobody has run this suite on this host since
    /// the pin was retired, so there is nothing to compare against and the
    /// gate has to say so.
    pub(crate) passed_inventory: Option<Vec<String>>,
}

impl LibtestOutcome {
    pub(crate) fn new(required_tests: Vec<&'static str>) -> Self {
        Self {
            required_tests,
            expected_ignored: Vec::new(),
            expected_skipped: Vec::new(),
            passed_inventory: None,
        }
    }

    pub(crate) fn with_expected_ignored(mut self, tests: Vec<&'static str>) -> Self {
        self.expected_ignored = tests;
        self
    }

    /// Records this host's passed inventory for a test fixture.
    ///
    /// Host-divergent fixtures set each outcome directly instead of applying
    /// one list to every host through [`LibtestSuite::with_passed_inventory`].
    #[cfg(test)]
    pub(crate) fn with_passed_inventory(mut self, names: Vec<&'static str>) -> Self {
        self.passed_inventory = Some(names.into_iter().map(str::to_owned).collect());
        self
    }

    /// How many tests the suite must execute, which is just how many it was
    /// recorded running. Absent a recording there is no expectation to state.
    pub(crate) fn expected_executed(&self) -> Option<usize> {
        self.passed_inventory.as_ref().map(Vec::len)
    }

    fn to_json(&self) -> Value {
        json!({
            "requiredTests": self.required_tests,
            "expectedIgnored": self.expected_ignored,
            "expectedSkipped": self.expected_skipped,
            "expectedExecuted": self.expected_executed(),
            "passedInventoryRecorded": self.passed_inventory.is_some(),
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

/// The host triples a scope covers, or every modeled host when there is no
/// scope.
///
/// Built by narrowing a full set of expectations, so this and the per-host
/// outcomes a suite carries cannot disagree about which hosts a scope means.
pub(crate) fn modeled_hosts(scope: Option<ModeledHostScope>) -> Vec<&'static str> {
    let mut expectations = HostExpectations::uniform(());
    if let Some(scope) = scope {
        expectations.retain_scope(scope);
    }
    expectations
        .values()
        .into_iter()
        .filter_map(|(host, present)| present.map(|()| host))
        .collect()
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

    /// Like [`Self::map`], but tells the update which host it is filling in.
    fn map_hosts(mut self, update: impl Fn(&'static str, &mut T)) -> Self {
        for (host, value) in [
            ("aarch64-apple-darwin", &mut self.macos_aarch64),
            ("x86_64-unknown-linux-gnu", &mut self.linux_x86_64),
            ("x86_64-pc-windows-msvc", &mut self.windows_x86_64),
        ] {
            if let Some(value) = value {
                update(host, value);
            }
        }
        self
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct LibtestSuite {
    pub(crate) package: &'static str,
    pub(crate) target: CargoTestTarget,
    pub(crate) lib_runner: Option<&'static str>,
    pub(crate) expectations: HostExpectations<LibtestOutcome>,
}

impl LibtestSuite {
    pub(crate) fn new(
        package: &'static str,
        target: CargoTestTarget,
        required_tests: Vec<&'static str>,
    ) -> Self {
        Self::for_hosts(
            package,
            target,
            HostExpectations::uniform(LibtestOutcome::new(required_tests)),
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
            lib_runner: None,
            expectations,
        }
    }

    pub(crate) const fn with_lib_runner(mut self, lib_runner: Option<&'static str>) -> Self {
        self.lib_runner = lib_runner;
        self
    }

    pub(crate) fn with_expected_ignored(mut self, tests: Vec<&'static str>) -> Self {
        self.expectations = self.expectations.map(|outcome| {
            outcome.expected_ignored.clone_from(&tests);
        });
        self
    }

    /// Fills each applicable host's expectation from the recorded inventory.
    ///
    /// The lookup is passed in rather than called here: the inventory files are
    /// step-catalog data, and this module sits underneath the catalog.
    pub(crate) fn with_recorded_inventory(
        mut self,
        lookup: impl Fn(&'static str, &str, &'static str) -> Option<Vec<String>>,
    ) -> Self {
        let package = self.package;
        let target_key = self.target.descriptor();
        self.expectations = self.expectations.map_hosts(|host, outcome| {
            outcome.passed_inventory = lookup(package, &target_key, host);
        });
        self
    }

    /// Records the same inventory on every applicable host.
    ///
    /// Test fixtures know their own name list outright, so they set it directly
    /// rather than routing through the checked-in files.
    #[cfg(test)]
    pub(crate) fn with_passed_inventory(mut self, names: Vec<&'static str>) -> Self {
        let names = names.into_iter().map(str::to_owned).collect::<Vec<_>>();
        self.expectations = self.expectations.map(|outcome| {
            outcome.passed_inventory = Some(names.clone());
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
            "expectedExecuted": selected.and_then(LibtestOutcome::expected_executed),
            "passedInventoryRecorded": selected.map(|outcome| outcome.passed_inventory.is_some()),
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
                total.checked_add(suite.current_outcome()?.expected_executed()?)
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
