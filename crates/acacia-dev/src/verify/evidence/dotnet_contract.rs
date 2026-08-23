use serde_json::{json, Value};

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

    pub(crate) fn project_name(&self) -> Option<&str> {
        self.project
            .rsplit('/')
            .next()?
            .strip_suffix(".csproj")
            .filter(|name| !name.is_empty())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct DotnetTestTarget {
    pub(crate) command: DotnetTestCommand,
}

impl DotnetTestTarget {
    pub(super) fn descriptor(&self) -> String {
        format!("command={:?}", self.command)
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
        })
    }
}
