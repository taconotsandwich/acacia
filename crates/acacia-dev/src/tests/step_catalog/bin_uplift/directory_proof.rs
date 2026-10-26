use super::super::names::Names;
use super::super::source::Kind;
use super::{Id, Program};
use std::collections::BTreeSet;

impl Program {
    /// Only omit a particular literal occurrence whose complete local role
    /// is standard directory construction. Cargo's literal frame is unchanged.
    pub(in super::super) fn directory_data(
        &self,
        id: Id,
        selected: &[&Names],
        test: Option<usize>,
    ) -> BTreeSet<String> {
        let item = self.item(id);
        if item.kind != Kind::Fn || !item.owners.is_empty() {
            return BTreeSet::new();
        }
        selected
            .iter()
            .flat_map(|names| &names.directories)
            .filter_map(|directory| {
                if !self.lexically_unshadowed(id, &directory.root) {
                    return None;
                }
                let roots = self
                    .path(id.0, self.item(id), &directory.root)
                    .into_iter()
                    .filter(|candidate| self.admitted(*candidate, test))
                    .collect::<Vec<_>>();
                let [root] = roots.as_slice() else {
                    return None;
                };
                let item = self.item(*root);
                if item.kind != Kind::Fn || !item.owners.is_empty() {
                    return None;
                }
                let returns = item.returns.as_ref()?;
                (self.standard_api(*root, returns, &["std", "path", "PathBuf"])
                    && self.standard_api(id, &directory.create, &["std", "fs", "create_dir_all"])
                    && self.registry_api(id, &directory.builder, "tempfile", &["Builder"]))
                .then(|| directory.literal.clone())
            })
            .collect()
    }
}
