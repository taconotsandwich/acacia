use std::collections::BTreeSet;

use super::super::program::Compiler;
use super::{Build, Call, CargoCommandSelection, Reader};

impl Reader<'_> {
    /// Facts belong to the original Cargo selection, not the singleton slice
    /// used to label each output. Unknown configuration retains source union.
    /// A build script leaves the links known but not the `cfg` gates.
    pub(super) fn compiler(
        &self,
        cargo: &CargoCommandSelection<'_>,
        package: &str,
        build: &Build,
        test: bool,
        call: &Call<'_>,
    ) -> Compiler {
        let mut compiler = Compiler { test, features: None };
        let Build::Cargo { packages, env, .. } = build else {
            return compiler;
        };
        let [(owner, enabled)] = packages.as_slice() else {
            return compiler;
        };
        let member = &self.analysis.workspace.members[package];
        if owner != package
            || enabled.iter().any(|name| name.starts_with('?') || name.contains('/'))
            || !call.configs.is_empty()
            || env.iter().any(|value| {
                !value
                    .strip_prefix('-')
                    .is_some_and(|name| call.env.get(name) == Some(&None))
            })
        {
            return compiler;
        }
        let original = self.packages(cargo).ok();
        let alone = original
            .as_deref()
            .is_some_and(|selected| matches!(selected, [owner] if owner == package));
        let available = self.inventory.packages[package]
            .features
            .keys()
            .cloned()
            .collect::<BTreeSet<_>>();
        compiler.features = self.analysis.workspace.program.features(
            package,
            enabled,
            &available,
            alone && member.feature_absence,
            !member.build_script,
        );
        compiler
    }
}
