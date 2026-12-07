use std::{ffi::OsString, process::Command};

const NATIVE_BUILD_ENVIRONMENT: [&str; 22] = [
    "LD_LIBRARY_PATH",
    "LIBRARY_PATH",
    "C_INCLUDE_PATH",
    "CPLUS_INCLUDE_PATH",
    "LIBCLANG_PATH",
    "CLANG_RESOURCE_DIR",
    "BINDGEN_EXTRA_CLANG_ARGS",
    "CMAKE_PREFIX_PATH",
    "CMAKE_BUILD_PARALLEL_LEVEL",
    "CMAKE_GENERATOR",
    "MAKEFLAGS",
    "LLVM_ROOT",
    "LLVM_CONFIG",
    "CC",
    "CXX",
    "AR",
    "LD",
    "CFLAGS",
    "CXXFLAGS",
    "LDFLAGS",
    "BISON_PKGDATADIR",
    "M4",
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
