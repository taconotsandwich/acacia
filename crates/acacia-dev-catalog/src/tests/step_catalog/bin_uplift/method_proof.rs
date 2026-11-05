use std::collections::BTreeSet;

use super::{Id, Program};

impl Program {
    /// An exact argument mismatch cannot call this receiver method. Unknown
    /// calls/signatures/expansions preserve every old same-name candidate.
    pub(super) fn method_arguments(
        &self,
        caller: Id,
        callee: Id,
        arities: &BTreeSet<Option<usize>>,
    ) -> bool {
        let source = self.item(caller);
        let target = self.item(callee);
        let Some(expected) = target.names.call_arity.filter(|_| target.receiver) else {
            return true;
        };
        if source.names.call_arity.is_none()
            || source
                .names
                .selected(&[], &BTreeSet::new(), None)
                .iter()
                .any(|names| {
                    names.local_items
                        || names.method_syntax_unknown
                        || names
                            .macros
                            .iter()
                            .any(|path| !self.standard_macro(caller, path, "vec"))
                })
        {
            return true;
        }
        arities.contains(&None) || arities.contains(&Some(expected))
    }
}
