use super::hierarchy::HierarchyRow;
use crate::state::DropPosition;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeDrop {
    pub source_id: String,
    pub target_id: String,
    pub position: DropPosition,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TreeDrag {
    project: String,
    document: String,
    source: String,
    rows: Vec<(String, i32)>,
}

impl TreeDrag {
    pub(crate) fn capture(
        project: &str,
        document: &str,
        source: &str,
        rows: &[HierarchyRow],
    ) -> Option<Self> {
        rows.iter().any(|row| row.id == source).then(|| Self {
            project: project.to_owned(),
            document: document.to_owned(),
            source: source.to_owned(),
            rows: identities(rows),
        })
    }

    pub(crate) fn resolve(
        self,
        project: &str,
        document: &str,
        rows: &[HierarchyRow],
        index: i32,
        position: DropPosition,
    ) -> Option<TreeDrop> {
        if self.project != project || self.document != document || self.rows != identities(rows) {
            return None;
        }
        let target = rows.get(usize::try_from(index).ok()?)?;
        Some(TreeDrop {
            source_id: self.source,
            target_id: target.id.clone(),
            position,
        })
    }
}

fn identities(rows: &[HierarchyRow]) -> Vec<(String, i32)> {
    rows.iter().map(|row| (row.id.clone(), row.depth)).collect()
}
