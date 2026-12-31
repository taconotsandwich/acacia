//! The three-way merge of `.acacia` node files. It compares what the files
//! say, node by node and key by key, and writes the result with the files' own
//! text, so comments, order and spelling stay as their authors left them.

mod document;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use uuid::Uuid;

use self::document::{Document, Key, Part, Parts, Statement};
use crate::file::NodeData;
use crate::load::format::parse_node_file;
use crate::load::remap::{bfs_index_order, tree_place};

/// Result of a three-way merge.
#[derive(Debug, Clone, PartialEq)]
pub enum MergeResult {
    /// The merged node file.
    Clean(String),
    /// The merged file with git's conflict markers around everything the two
    /// sides disagree on. The markers are not TOML, so the file does not load
    /// until each is resolved.
    Conflict(String),
}

/// Merge the changes `ours` and `theirs` made to the node file `base`.
///
/// Each side's changes are taken where the other left the file alone. A
/// conflict is a value, comment or header both sides changed differently, or
/// something one side removed and the other changed or, for a node, put nodes
/// under. An array counts as one value, an array of tables too.
///
/// The nodes and tables keep `ours`' order, or `theirs` where only `theirs`
/// moved them.
///
/// An empty `base` is a file both sides added. The whole file is one conflict
/// when a version is not a valid node file, when the merged file would not be,
/// or when both sides moved nodes whose place in the file is their only order.
pub fn three_way_merge(base: &str, ours: &str, theirs: &str) -> MergeResult {
    merge_files(base, ours, theirs).unwrap_or_else(|| MergeResult::Conflict(conflict(ours, theirs)))
}

fn merge_files(base: &str, ours: &str, theirs: &str) -> Option<MergeResult> {
    let base = if base.trim().is_empty() {
        Version::default()
    } else {
        Version::read(base)?
    };
    let ours = Version::read(ours)?;
    let theirs = Version::read(theirs)?;
    if loses_sibling_order(&base, &ours, &theirs) {
        return None;
    }

    let mut merge = Merge {
        contested: contested_nodes(&base, &ours, &theirs),
        conflicted: false,
    };
    let mut text = merge.tables(&base.document.parts, &ours.document.parts, &theirs.document.parts);
    text.push_str(&merge.statements(
        Some(&base.document.closing),
        &ours.document.closing,
        &theirs.document.closing,
    ));
    if merge.conflicted {
        return Some(MergeResult::Conflict(text));
    }
    let merged = parse_node_file(&text).ok()?;
    // Two moves that are fine alone can put nodes under each other, which no
    // walk from the roots reaches.
    let all_reached = bfs_index_order(&merged.nodes, tree_place).len() == merged.nodes.len();
    all_reached.then_some(MergeResult::Clean(text))
}

/// One version of the file: its text in parts, and the nodes it describes.
#[derive(Default)]
struct Version {
    document: Document,
    nodes: Vec<NodeData>,
}

impl Version {
    fn read(text: &str) -> Option<Self> {
        Some(Self {
            nodes: parse_node_file(text).ok()?.nodes,
            document: Document::read(text)?,
        })
    }

    fn nodes_by_id(&self) -> BTreeMap<Uuid, &NodeData> {
        self.nodes.iter().map(|node| (node.id, node)).collect()
    }
}

struct Merge {
    /// The nodes one side removed that the other still needs.
    contested: BTreeSet<Uuid>,
    conflicted: bool,
}

impl Merge {
    fn tables(&mut self, base: &Parts, ours: &Parts, theirs: &Parts) -> String {
        let order = merged_order(base, ours, theirs);
        let [base, ours, theirs] = [base, ours, theirs].map(by_key);
        let mut text = String::new();
        for key in order {
            match (base.get(key), ours.get(key), theirs.get(key)) {
                (base, Some(ours), Some(theirs)) => text.push_str(&self.parts(base.copied(), ours, theirs)),
                (Some(base), Some(ours), None) if self.keeps(key, base, ours) => {
                    text.push_str(&self.conflict(&ours.text(), ""));
                }
                (Some(base), None, Some(theirs)) if self.keeps(key, base, theirs) => {
                    text.push_str(&self.conflict("", &theirs.text()));
                }
                (None, Some(added), None) | (None, None, Some(added)) => text.push_str(&added.text()),
                _ => {}
            }
        }
        text
    }

    /// Whether the side that still has a part the other removed has a claim
    /// to it.
    fn keeps(&self, key: &Key, base: &Part, kept: &Part) -> bool {
        !same_part(base, kept) || matches!(key, Key::Node(id) if self.contested.contains(id))
    }

    fn parts(&mut self, base: Option<&Part>, ours: &Part, theirs: &Part) -> String {
        match (ours, theirs) {
            (Part::Statement(ours), Part::Statement(theirs)) => {
                let base = match base {
                    Some(Part::Statement(base)) => Some(base),
                    _ => None,
                };
                self.statements(base, ours, theirs)
            }
            (Part::Table(ours), Part::Table(theirs)) => match base {
                Some(Part::Table(base)) => self.tables(base, ours, theirs),
                _ => self.tables(&Parts::new(), ours, theirs),
            },
            _ if base.is_some_and(|base| same_part(base, ours)) => theirs.text(),
            _ if base.is_some_and(|base| same_part(base, theirs)) => ours.text(),
            _ => self.conflict(&ours.text(), &theirs.text()),
        }
    }

    fn statements(&mut self, base: Option<&Statement>, ours: &Statement, theirs: &Statement) -> String {
        let nothing = Statement::default();
        let base = base.unwrap_or(&nothing);
        let comments = merged_text([&base.comments, &ours.comments, &theirs.comments], same_comments);
        let body = merged_text([&base.body, &ours.body, &theirs.body], same_value);
        let line_end = merged_text([&base.line_end, &ours.line_end, &theirs.line_end], same_comments);
        match (comments, body, line_end) {
            (Some(comments), Some(body), Some(line_end)) => [comments, body, line_end].concat(),
            (Some(comments), ..) => [comments, &self.conflict(&ours.line(), &theirs.line())].concat(),
            (None, ..) => self.conflict(&ours.text(), &theirs.text()),
        }
    }

    fn conflict(&mut self, ours: &str, theirs: &str) -> String {
        self.conflicted = true;
        conflict(ours, theirs)
    }
}

fn conflict(ours: &str, theirs: &str) -> String {
    let line_end = |text: &str| {
        if text.is_empty() || text.ends_with('\n') {
            ""
        } else {
            "\n"
        }
    };
    format!(
        "<<<<<<< ours\n{ours}{}=======\n{theirs}{}>>>>>>> theirs\n",
        line_end(ours),
        line_end(theirs)
    )
}

/// The text the merge keeps of one all three versions have, or `None` when the
/// sides changed it differently. A side that only spells it another way, as
/// `same` tells, has not changed it.
fn merged_text([base, ours, theirs]: [&str; 3], same: fn(&str, &str) -> bool) -> Option<&str> {
    if same(ours, theirs) {
        Some(if ours == base { theirs } else { ours })
    } else if same(base, ours) {
        Some(theirs)
    } else if same(base, theirs) {
        Some(ours)
    } else {
        None
    }
}

fn same_comments(a: &str, b: &str) -> bool {
    let lines = |text| str::lines(text).map(str::trim).filter(|line| !line.is_empty());
    lines(a).eq(lines(b))
}

fn same_value(a: &str, b: &str) -> bool {
    let value = |text| toml::from_str::<acacia_binary::Value>(text).ok();
    a == b || value(a).is_some_and(|a| value(b) == Some(a))
}

/// Whether two parts say the same, whatever their comments and order.
fn same_part(a: &Part, b: &Part) -> bool {
    match (a, b) {
        (Part::Statement(a), Part::Statement(b)) => same_value(&a.body, &b.body),
        (Part::Table(a), Part::Table(b)) => {
            let b = by_key(b);
            a.len() == b.len() && a.iter().all(|(key, a)| b.get(key).is_some_and(|b| same_part(a, b)))
        }
        _ => false,
    }
}

fn by_key(parts: &Parts) -> BTreeMap<&Key, &Part> {
    parts.iter().map(|(key, part)| (key, part)).collect()
}

/// Every key either side has. One side leads with its order, `ours` unless only
/// `theirs` moved what all three versions have. What the other side alone has
/// comes after the part it follows there.
fn merged_order<'a>(base: &'a Parts, ours: &'a Parts, theirs: &'a Parts) -> Vec<&'a Key> {
    let known = [base, ours, theirs].map(by_key);
    let [before, in_ours, in_theirs] = [base, ours, theirs].map(|parts| {
        let keys = parts.iter().map(|(key, _)| key);
        keys.filter(|key| known.iter().all(|known| known.contains_key(key)))
            .collect::<Vec<_>>()
    });
    let (lead, other) = if in_ours == before && in_theirs != before {
        (theirs, ours)
    } else {
        (ours, theirs)
    };

    let mut order: Vec<_> = lead.iter().map(|(key, _)| key).collect();
    let mut next = 0;
    for (key, _) in other {
        match order.iter().position(|placed| *placed == key) {
            Some(at) => next = at + 1,
            None => {
                order.insert(next, key);
                next += 1;
            }
        }
    }
    order.sort_by_key(|key| key.rank());
    order
}

/// The nodes one side removed and the other put work under: a node it added,
/// moved there, or changed while the first side removed that one as well.
/// Without them that work has no parent.
fn contested_nodes(base: &Version, ours: &Version, theirs: &Version) -> BTreeSet<Uuid> {
    let [base, ours, theirs] = [base, ours, theirs].map(Version::nodes_by_id);
    let mut contested = BTreeSet::new();
    for (side, other) in [(&ours, &theirs), (&theirs, &ours)] {
        let mut walked = BTreeSet::new();
        for (id, node) in side {
            let before = base.get(id);
            let placed = before.is_none_or(|before| before.parent != node.parent);
            let changed = before != Some(node);
            if !placed && !(changed && !other.contains_key(id)) {
                continue;
            }
            let mut above = node.parent;
            while let Some(parent) = above.filter(|parent| walked.insert(*parent)) {
                if !other.contains_key(&parent) {
                    contested.insert(parent);
                }
                above = side.get(&parent).and_then(|parent| parent.parent);
            }
        }
    }
    contested
}

/// Whether the merged order drops one that `theirs` gave to siblings with the
/// same `order`, which stand as the file lists them.
fn loses_sibling_order(base: &Version, ours: &Version, theirs: &Version) -> bool {
    let merged = merged_order(&base.document.parts, &ours.document.parts, &theirs.document.parts);
    let merged = merged.into_iter().filter_map(|key| match key {
        Key::Node(id) => Some(*id),
        _ => None,
    });
    let known = [base, ours, theirs].map(Version::nodes_by_id);
    let siblings = |ids: Vec<Uuid>| {
        let mut siblings = BTreeMap::<_, Vec<Uuid>>::new();
        for id in ids {
            if let [Some(_), Some(ours), Some(theirs)] = [0, 1, 2].map(|version: usize| known[version].get(&id)) {
                let place = (ours.parent, ours.order, theirs.parent, theirs.order);
                siblings.entry(place).or_default().push(id);
            }
        }
        siblings
    };
    let listed = |version: &Version| siblings(version.nodes.iter().map(|node| node.id).collect());
    let (before, wanted, merged) = (listed(base), listed(theirs), siblings(merged.collect()));
    wanted
        .iter()
        .any(|(place, wanted)| before[place] != *wanted && merged[place] != *wanted)
}

#[cfg(test)]
#[path = "tests/merge/mod.rs"]
mod tests;
