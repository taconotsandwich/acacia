//! The tree itself: what each gesture does to a path of child indexes, and how
//! the entries read as rows. Only the runtime's validation decides what saves, so
//! a gesture may leave a tree that does not.

use acacia_audio::SelectionMode;
use acacia_audio_event_model::playlist::PlaylistItem;

use acacia_audio_session_editor::document::Diagnostic;

use super::super::fields::error;

pub(super) const TREE: &str = "instrument.root";

pub(super) fn children_of(entry: &mut PlaylistItem) -> Option<&mut Vec<PlaylistItem>> {
    match entry {
        PlaylistItem::Group { children, .. } => Some(children),
        PlaylistItem::Segment { .. } => None,
    }
}

pub(super) fn entry_at<'a>(
    root: &'a mut PlaylistItem,
    path: &[usize],
) -> Option<&'a mut PlaylistItem> {
    path.iter()
        .try_fold(root, |entry, index| children_of(entry)?.get_mut(*index))
}

pub(super) fn children_at<'a>(
    root: &'a mut PlaylistItem,
    path: &[usize],
) -> Option<&'a mut Vec<PlaylistItem>> {
    children_of(entry_at(root, path)?)
}

pub(super) fn read_entry<'a>(root: &'a PlaylistItem, path: &[usize]) -> Option<&'a PlaylistItem> {
    path.iter().try_fold(root, |entry, index| match entry {
        PlaylistItem::Group { children, .. } => children.get(*index),
        PlaylistItem::Segment { .. } => None,
    })
}

/// As much of `path` as the tree still holds: an undo may have taken the rest.
pub(in crate::music) fn deepest(root: &PlaylistItem, path: &[usize]) -> Vec<usize> {
    let held = (0..=path.len())
        .rev()
        .find(|length| read_entry(root, &path[..*length]).is_some());
    path[..held.unwrap_or(0)].to_vec()
}

pub(super) fn segment(reference: &str) -> PlaylistItem {
    PlaylistItem::Segment {
        event: reference.trim().to_owned(),
        loop_count: 1,
        weight: 1.0,
    }
}

pub(super) fn sequence(children: Vec<PlaylistItem>) -> PlaylistItem {
    PlaylistItem::Group {
        selection: SelectionMode::Sequential,
        children,
        loop_count: 1,
        weight: 1.0,
    }
}

/// A new entry goes into a selected group, or after a selected segment. A root
/// that is one segment becomes a sequence for the new entry to follow it in.
pub(super) fn insert(
    root: &mut PlaylistItem,
    selected: &[usize],
    entry: PlaylistItem,
) -> Vec<usize> {
    if let Some(children) = children_at(root, selected) {
        children.push(entry);
        return [selected, &[children.len() - 1]].concat();
    }
    let Some((index, parent)) = selected.split_last() else {
        *root = sequence(vec![root.clone(), entry]);
        return vec![1];
    };
    if let Some(siblings) = children_at(root, parent) {
        siblings.insert(index + 1, entry);
    }
    [parent, &[index + 1]].concat()
}

/// The entry trades places with its neighbour. At either end nothing moves.
pub(super) fn shift(root: &mut PlaylistItem, selected: &[usize], down: bool) -> Vec<usize> {
    let Some((index, parent)) = selected.split_last() else {
        return Vec::new();
    };
    let Some(siblings) = children_at(root, parent) else {
        return selected.to_vec();
    };
    let target = if down {
        Some(index + 1)
    } else {
        index.checked_sub(1)
    };
    match target.filter(|target| *target < siblings.len()) {
        Some(target) => {
            siblings.swap(*index, target);
            [parent, &[target]].concat()
        }
        None => selected.to_vec(),
    }
}

/// The entry joins the end of the group just above it.
pub(super) fn nest(root: &mut PlaylistItem, selected: &[usize]) -> Result<Vec<usize>, Diagnostic> {
    let refused = || error(TREE, "Only an entry just below a group moves into it.");
    let (index, parent) = selected.split_last().ok_or_else(refused)?;
    let above = index.checked_sub(1).ok_or_else(refused)?;
    let siblings = children_at(root, parent).ok_or_else(refused)?;
    let entry = siblings.remove(*index);
    let children = siblings
        .get_mut(above)
        .and_then(children_of)
        .ok_or_else(refused)?;
    children.push(entry);
    Ok([parent, &[above, children.len() - 1]].concat())
}

/// The entry leaves its group for the place just after it. A group left with
/// nothing is the runtime's to refuse: it stands for its own loops and weight.
pub(super) fn unnest(
    root: &mut PlaylistItem,
    selected: &[usize],
) -> Result<Vec<usize>, Diagnostic> {
    let refused = || error(TREE, "Only an entry of a nested group moves out of it.");
    let [outer @ .., group, index] = selected else {
        return Err(refused());
    };
    let group_path = [outer, &[*group]].concat();
    let entry = children_at(root, &group_path)
        .ok_or_else(refused)?
        .remove(*index);
    children_at(root, outer)
        .ok_or_else(refused)?
        .insert(group + 1, entry);
    Ok([outer, &[group + 1]].concat())
}

/// A root has no siblings, so it stays. Whatever a group is left with is the
/// runtime's to refuse.
pub(super) fn remove(
    root: &mut PlaylistItem,
    selected: &[usize],
) -> Result<Vec<usize>, Diagnostic> {
    let refused = || error(TREE, "A playlist keeps its root. Remove what it holds.");
    let (index, parent) = selected.split_last().ok_or_else(refused)?;
    let siblings = children_at(root, parent).ok_or_else(refused)?;
    siblings.remove(*index);
    Ok(match siblings.len() {
        0 => parent.to_vec(),
        length => [parent, &[(*index).min(length - 1)]].concat(),
    })
}

pub(super) fn wrap(root: &mut PlaylistItem, selected: &[usize]) -> Vec<usize> {
    if let Some(entry) = entry_at(root, selected) {
        *entry = sequence(vec![entry.clone()]);
    }
    selected.to_vec()
}

/// What the group holds takes its place, and the group's loops and weight go
/// with it. The root is one entry, so only a group of one lets go of it.
pub(super) fn ungroup(
    root: &mut PlaylistItem,
    selected: &[usize],
) -> Result<Vec<usize>, Diagnostic> {
    let refused = || error(TREE, "Only a group lets go of what it holds.");
    let children = entry_at(root, selected)
        .and_then(children_of)
        .map(std::mem::take)
        .ok_or_else(refused)?;
    let Some((index, parent)) = selected.split_last() else {
        let [only] = <[PlaylistItem; 1]>::try_from(children)
            .map_err(|_| error(TREE, "The root is one entry: a group of one lets go of it."))?;
        *root = only;
        return Ok(Vec::new());
    };
    children_at(root, parent)
        .ok_or_else(refused)?
        .splice(*index..=*index, children);
    Ok(selected.to_vec())
}

pub(super) fn selection_word(selection: SelectionMode) -> &'static str {
    match selection {
        SelectionMode::Sequential => "sequential",
        SelectionMode::Shuffle => "shuffle",
        SelectionMode::Random => "random",
        SelectionMode::RandomNoRepeat => "random no repeat",
    }
}

/// What an entry is, in words and without its place in the tree.
pub(super) fn entry_text(entry: &PlaylistItem) -> String {
    let (what, loop_count, weight) = match entry {
        PlaylistItem::Segment {
            event,
            loop_count,
            weight,
        } if event.is_empty() => ("segment of no event".to_owned(), loop_count, weight),
        PlaylistItem::Segment {
            event,
            loop_count,
            weight,
        } => (event.clone(), loop_count, weight),
        PlaylistItem::Group {
            selection,
            children,
            loop_count,
            weight,
        } => (
            format!("{} group of {}", selection_word(*selection), children.len()),
            loop_count,
            weight,
        ),
    };
    let loops = match loop_count {
        1 => String::new(),
        0 => ", until stopped".to_owned(),
        count => format!(", {count} times"),
    };
    let weighs = if *weight == 1.0 {
        String::new()
    } else {
        format!(", weight {weight}")
    };
    format!("{what}{loops}{weighs}")
}

/// One row of the panel's list.
#[derive(Debug, PartialEq)]
pub(in crate::music) struct Row {
    pub(in crate::music) path: Vec<usize>,
    pub(in crate::music) label: String,
}

/// Every entry in reading order, whose index is its key in the list. A group's
/// children sit under it, each level marked so it reads in any font.
pub(in crate::music) fn tree_rows(root: &PlaylistItem) -> Vec<Row> {
    fn walk(entry: &PlaylistItem, path: &mut Vec<usize>, rows: &mut Vec<Row>) {
        rows.push(Row {
            path: path.clone(),
            label: format!("{}{}", "|   ".repeat(path.len()), entry_text(entry)),
        });
        if let PlaylistItem::Group { children, .. } = entry {
            for (index, child) in children.iter().enumerate() {
                path.push(index);
                walk(child, path, rows);
                path.pop();
            }
        }
    }
    let mut rows = Vec::new();
    walk(root, &mut Vec::new(), &mut rows);
    rows
}
