use serde_json::{json, Value};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct DotnetTestIdentity {
    pub(crate) name: &'static str,
    pub(crate) cases: DotnetCaseContract,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum DotnetCaseContract {
    Fact,
    ExactTheory(Vec<&'static str>),
}

impl DotnetTestIdentity {
    pub(crate) const fn fact(name: &'static str) -> Self {
        Self {
            name,
            cases: DotnetCaseContract::Fact,
        }
    }

    pub(crate) fn theory(name: &'static str, expected_displays: Vec<&'static str>) -> Self {
        Self {
            name,
            cases: DotnetCaseContract::ExactTheory(expected_displays),
        }
    }

    pub(super) fn expected_displays(&self) -> Vec<&'static str> {
        match &self.cases {
            DotnetCaseContract::Fact => vec![self.name],
            DotnetCaseContract::ExactTheory(displays) => displays.clone(),
        }
    }

    pub(super) fn expected_cases(&self) -> usize {
        match &self.cases {
            DotnetCaseContract::Fact => 1,
            DotnetCaseContract::ExactTheory(displays) => displays.len(),
        }
    }

    pub(super) fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "caseKind": match &self.cases {
                DotnetCaseContract::Fact => "fact",
                DotnetCaseContract::ExactTheory(_) => "exact-theory",
            },
            "expectedDisplays": self.expected_displays(),
            "expectedCases": self.expected_cases(),
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct DotnetTrxArtifact {
    pub(crate) results_directory: &'static str,
    pub(crate) logger_argument: &'static str,
    pub(crate) path: &'static str,
}

impl DotnetTrxArtifact {
    pub(crate) const fn new(results_directory: &'static str, path: &'static str) -> Self {
        Self {
            results_directory,
            logger_argument: "trx;LogFileName=results.trx",
            path,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct DotnetTestCommand {
    pub(crate) project: &'static str,
    pub(crate) filter: Option<&'static str>,
    pub(crate) artifacts_path: Option<&'static str>,
    pub(crate) properties: Vec<&'static str>,
    pub(crate) trx: DotnetTrxArtifact,
}

impl DotnetTestCommand {
    pub(crate) fn new(
        project: &'static str,
        filter: Option<&'static str>,
        artifacts_path: Option<&'static str>,
        properties: Vec<&'static str>,
        trx: DotnetTrxArtifact,
    ) -> Self {
        Self {
            project,
            filter,
            artifacts_path,
            properties,
            trx,
        }
    }

    pub(crate) fn args(&self) -> Vec<&'static str> {
        let mut args = vec!["test", self.project, "--nologo"];
        if let Some(path) = self.artifacts_path {
            args.extend(["--artifacts-path", path]);
        }
        if let Some(filter) = self.filter {
            args.extend(["--filter", filter]);
        }
        args.extend(self.properties.iter().copied());
        args.push("-p:VSTestNoBuild=false");
        args.push(match self.filter {
            Some(
                "FullyQualifiedName~ManagedNetworkImports_KeepWorldAndNativeLibrariesSeparated|FullyQualifiedName~Browser_",
            ) => "-p:VSTestTestCaseFilter=FullyQualifiedName~ManagedNetworkImports_KeepWorldAndNativeLibrariesSeparated|FullyQualifiedName~Browser_",
            None => "-p:VSTestTestCaseFilter=",
            Some(_) => "-p:VSTestTestCaseFilter=<unsupported>",
        });
        args.extend(["--logger", "console;verbosity=detailed"]);
        args.extend([
            "--results-directory",
            self.trx.results_directory,
            "--logger",
            self.trx.logger_argument,
        ]);
        args
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct DotnetTestTarget {
    pub(crate) command: DotnetTestCommand,
    pub(crate) required_tests: Vec<DotnetTestIdentity>,
    pub(crate) expected_executed: usize,
    pub(crate) passed_inventory_digest: Option<&'static str>,
}

impl DotnetTestTarget {
    pub(super) fn descriptor(&self) -> String {
        format!(
            "command={:?}:required={:?}:expected={}:passed-inventory={:?}",
            self.command, self.required_tests, self.expected_executed, self.passed_inventory_digest
        )
    }

    pub(super) fn to_json(&self) -> Value {
        json!({
            "kind": "dotnet-test-target",
            "commandArgs": self.command.args(),
            "project": self.command.project,
            "filter": self.command.filter,
            "artifactsPath": self.command.artifacts_path,
            "properties": self.command.properties,
            "trxPath": self.command.trx.path,
            "requiredTests": self.required_tests.iter().map(DotnetTestIdentity::to_json).collect::<Vec<_>>(),
            "expectedExecuted": self.expected_executed,
            "passedInventoryDigest": self.passed_inventory_digest,
        })
    }
}
