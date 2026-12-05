use std::path::PathBuf;

use super::BuildContext;

pub(super) fn script_build_cache_dir(context: &BuildContext) -> PathBuf {
    context.cache_dir.join(if context.test_host.is_some() {
        "project-tests"
    } else {
        "scripts"
    })
}
