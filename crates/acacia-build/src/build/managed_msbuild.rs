use std::path::PathBuf;

use super::BuildContext;

pub(super) fn script_build_cache_dir(context: &BuildContext) -> PathBuf {
    context.cache_dir.join(if context.test_host.is_some() {
        "project-tests"
    } else {
        "scripts"
    })
}

pub(super) fn msbuild_property_arg(name: &str, value: &str) -> String {
    format!("-p:{name}={}", msbuild_escape_property_value(value))
}

fn msbuild_escape_property_value(value: &str) -> String {
    value.replace('%', "%25").replace(';', "%3B")
}
