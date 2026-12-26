use std::collections::BTreeSet;

use super::super::names::process_syntax::Uses;
use super::super::source::Kind;
use super::{Id, Program};

const ALLOWED_PS_COLUMNS: [&str; 5] = ["pid=", "ppid=", "pgid=", "state=", "command="];

/// Only an exact read-only `/bin/ps` process-table query with listed column
/// selectors inspects processes without running commands or touching paths.
fn read_only_ps(words: &[String]) -> bool {
    let [all, format, columns] = words else {
        return false;
    };
    all == "-Aww"
        && format == "-o"
        && !columns.is_empty()
        && columns.split(',').all(|column| ALLOWED_PS_COLUMNS.contains(&column))
}

impl Program {
    /// Source inspection is not a witness that nearby model data is executed.
    /// Unknown actions or command escapes retain the existing overapproximation.
    pub(in super::super) fn only_inspects(&self, id: Id, test: Option<usize>) -> bool {
        let item = self.item(id);
        let Some(function) = &item.names.process else {
            return false;
        };
        let all = item.names.selected(&[], &BTreeSet::new(), None);
        let spawns = all.iter().flat_map(|names| &names.spawns).collect::<Vec<_>>();
        !spawns.is_empty()
            && spawns.len() == function.inspections.len()
            && spawns
                .iter()
                .all(|program| matches!(program.as_str(), "just" | "/bin/ps"))
            && function.inspections.iter().all(|inspection| {
                self.standard_api(id, &inspection.owner, &["std", "process", "Command"])
                    && match inspection.program.as_str() {
                        "just" => {
                            inspection
                                .path_owners
                                .iter()
                                .all(|owner| self.standard_api(id, owner, &["std", "path", "Path"]))
                                && super::super::just::read_only_dump(&inspection.words)
                        }
                        "/bin/ps" => inspection.path_owners.is_empty() && read_only_ps(&inspection.words),
                        _ => false,
                    }
                    && self.command_preserved(id, &inspection.uses, test, &mut BTreeSet::new())
            })
    }

    fn command_preserved(
        &self,
        id: Id,
        uses: &Uses,
        test: Option<usize>,
        visiting: &mut BTreeSet<(Id, usize)>,
    ) -> bool {
        if !uses.complete()
            || !self.inspection_macros(id)
            || (uses.process_group
                && !self.standard_api(
                    id,
                    &["CommandExt".to_owned()],
                    &["std", "os", "unix", "process", "CommandExt"],
                ))
            || (uses.creation_flags
                && !["CommandExt", "_"].iter().any(|name| {
                    self.standard_api(
                        id,
                        &[(*name).to_owned()],
                        &["std", "os", "windows", "process", "CommandExt"],
                    )
                }))
        {
            return false;
        }
        uses.calls.iter().all(|(path, parameter)| {
            if !self.lexically_unshadowed(id, path) {
                return false;
            }
            let callees = self
                .path(id.0, self.item(id), path)
                .into_iter()
                .filter(|callee| self.admitted(*callee, test))
                .collect::<Vec<_>>();
            !callees.is_empty()
                && callees.into_iter().all(|callee| {
                    let item = self.item(callee);
                    // A helper in a crate this one links reads the same way.
                    if (callee.0 != id.0 && !self.links(id.0).contains(&callee.0))
                        || item.kind != Kind::Fn
                        || !visiting.insert((callee, *parameter))
                    {
                        return false;
                    }
                    let result = item.names.process.as_ref().is_some_and(|function| {
                        function
                            .parameters
                            .iter()
                            .find(|(at, _, _)| at == parameter)
                            .is_some_and(|(_, owner, uses)| {
                                self.standard_api(callee, owner, &["std", "process", "Command"])
                                    && self.command_preserved(callee, uses, test, visiting)
                            })
                    });
                    visiting.remove(&(callee, *parameter));
                    result
                })
        })
    }

    /// Unknown macro expansion cannot prove command preservation. The actual
    /// inspector uses only std's formatter; it creates a String, not an alias.
    fn inspection_macros(&self, id: Id) -> bool {
        self.item(id)
            .names
            .selected(&[], &BTreeSet::new(), None)
            .iter()
            .flat_map(|names| &names.macros)
            .all(|path| self.standard_macro(id, path, "format"))
    }
}
