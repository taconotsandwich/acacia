use super::*;
use std::collections::VecDeque;

impl Program {
    /// The items reachable from `entries` within `calls` calls in a binary
    /// linking `links`, with `cfg(test)` enabled only for `test`, each with
    /// the item that first reaches it, an entry
    /// with itself. A literal-dispatching `match` follows only the arms
    /// `words` selects, when it selects any. An associated item of a
    /// workspace type is reached only once some reached item names that
    /// type, or a type that holds it: a run holds a value of a type only
    /// once code it runs makes one, spells it or takes it.
    pub(in super::super) fn reach(
        &self,
        entries: impl IntoIterator<Item = Id>,
        words: &[String],
        links: &BTreeSet<usize>,
        test: Option<usize>,
        features: Option<&Features>,
        calls: usize,
    ) -> BTreeMap<Id, Id> {
        let mut reached = BTreeMap::new();
        let mut live = vec![false; self.fields.len()];
        let mut waiting = vec![Vec::new(); self.fields.len()];
        let mut scheduled = BTreeSet::new();
        let mut queue = entries
            .into_iter()
            .filter(|id| scheduled.insert(*id))
            .map(|id| (id, id, 0))
            .collect::<VecDeque<_>>();
        while let Some((id, from, depth)) = queue.pop_front() {
            if reached.contains_key(&id) || !self.admitted(id, test) {
                continue;
            }
            reached.insert(id, from);
            let mut types = self.item_types(id, words, test, features);
            while let Some(at) = types.pop() {
                if !std::mem::replace(&mut live[at], true) {
                    queue.extend(std::mem::take(&mut waiting[at]));
                    types.extend(&self.fields[at]);
                }
            }
            if depth == calls {
                continue;
            }
            for &callee in self.callees(id, words, test, features).iter() {
                if !links.contains(&callee.0) || !scheduled.insert(callee) {
                    continue;
                }
                match self.needs(callee) {
                    Some(at) if !live[at] => waiting[at].push((callee, id, depth + 1)),
                    _ => queue.push_back((callee, id, depth + 1)),
                }
            }
        }
        reached
    }
}
