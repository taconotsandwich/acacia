use std::{ffi::OsString, process::Command};

/// The native build variables the repo's local environment exports. Every other
/// compiler, linker or make variable stays out, as the ambient Cargo
/// configuration does.
const NATIVE_BUILD_ENVIRONMENT: [&str; 4] = [
    "LD_LIBRARY_PATH",
    "C_INCLUDE_PATH",
    "LIBCLANG_PATH",
    "BINDGEN_EXTRA_CLANG_ARGS",
];

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct RetainedBuildEnvironment {
    variables: Vec<(&'static str, OsString)>,
}

impl RetainedBuildEnvironment {
    pub(super) fn capture() -> Self {
        Self::capture_from(&|name| std::env::var_os(name))
    }

    pub(super) fn capture_from(lookup: &dyn Fn(&str) -> Option<OsString>) -> Self {
        let variables = NATIVE_BUILD_ENVIRONMENT
            .into_iter()
            .filter_map(|name| {
                lookup(name)
                    .filter(|value| !value.is_empty())
                    .map(|value| (name, value))
            })
            .collect();
        Self { variables }
    }

    pub(super) fn configure(&self, command: &mut Command) {
        for (name, value) in &self.variables {
            command.env(name, value);
        }
    }
}
