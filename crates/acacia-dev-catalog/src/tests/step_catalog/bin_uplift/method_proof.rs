use std::collections::BTreeSet;

use super::{Id, Program};

/// Standard macros whose expansion calls no method its tokens do not spell:
/// the method calls read from their tokens are every call they make.
const SPELLED_MACROS: [&str; 17] = [
    "vec",
    "format",
    "format_args",
    "print",
    "println",
    "eprint",
    "eprintln",
    "panic",
    "assert",
    "assert_eq",
    "assert_ne",
    "debug_assert",
    "debug_assert_eq",
    "debug_assert_ne",
    "unreachable",
    "todo",
    "unimplemented",
];

impl Program {
    /// An exact argument mismatch cannot call this receiver method. Unknown
    /// calls/signatures/expansions preserve every old same-name candidate.
    pub(super) fn method_arguments(&self, caller: Id, callee: Id, arities: &BTreeSet<Option<usize>>) -> bool {
        let source = self.item(caller);
        let target = self.item(callee);
        let Some(expected) = target.names.call_arity.filter(|_| target.receiver) else {
            return true;
        };
        if source.names.call_arity.is_none()
            || source.names.selected(&[], &BTreeSet::new(), None).iter().any(|names| {
                names.local_items
                    || names.method_syntax_unknown
                    || names.macros.iter().any(|path| {
                        !SPELLED_MACROS
                            .iter()
                            .any(|name| self.standard_macro(caller, path, name))
                    })
            })
        {
            return true;
        }
        arities.contains(&None) || arities.contains(&Some(expected))
    }
}
