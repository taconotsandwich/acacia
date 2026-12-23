//! Transform propagation shared by the 2D and 3D hierarchies.
//!
//! Starts from changed local transforms and parent assignments. Clean roots
//! and unrelated child links are not visited. A node whose parent carries no
//! transform is a root.
//!
//! Most changed nodes sit under ancestors that did not change: a root, or a
//! body under a scene root. Those are propagated in one pass over each
//! table's changed rows, straight from its change trackers, so they are
//! neither located nor ordered. Nodes under a changed ancestor, and the
//! subtrees below nodes that pass changed, go through the depth-first walk.

use alloc::vec::Vec;

use core::ops::Range;

use acacia_core::{ArchetypeId, ComponentTypeId, Entity};
use hashbrown::{HashMap, HashSet};

use crate::change_detection::{ChangeCursor, ChangeRead, ChangeReader, ComponentChangeTrackers};
use crate::hierarchy::{Children, Parent};
use crate::transform_depth::sort_entities_by_hierarchy_depth;
use crate::world::World;

/// One dimension's local and world transform pair.
pub(crate) trait TransformSpace {
    type Local: Copy + Send + Sync + 'static;
    type Global: Copy + PartialEq + Send + Sync + 'static;

    /// The world transform of a node with no transformed parent.
    fn root(local: &Self::Local) -> Self::Global;
    /// A child's world transform under its parent's.
    fn combine(parent: &Self::Global, local: &Self::Local) -> Self::Global;
    /// The reader that remembers which changes were already propagated.
    fn changes(world: &World) -> ChangeReader;
    fn advance(world: &mut World, cursor: ChangeCursor);
}

#[derive(Clone, Copy)]
struct Ids {
    local: ComponentTypeId,
    global: ComponentTypeId,
    parent: ComponentTypeId,
    children: ComponentTypeId,
}

impl Ids {
    fn of<S: TransformSpace>() -> Self {
        Self {
            local: ComponentTypeId::of::<S::Local>(),
            global: ComponentTypeId::of::<S::Global>(),
            parent: ComponentTypeId::of::<Parent>(),
            children: ComponentTypeId::of::<Children>(),
        }
    }
}

/// Whether the next propagation starts from `entity`: its local transform or
/// its parent changed since the last one.
pub(crate) fn changed_since_propagation<S: TransformSpace>(world: &World, entity: Entity) -> bool {
    node_changed::<S>(world, Ids::of::<S>(), world.change_read(&S::changes(world)), entity)
}

pub(crate) fn propagate<S: TransformSpace>(world: &mut World) {
    let read = world.change_read(&S::changes(world));
    let ids = Ids::of::<S>();
    let mut pass = TablePass::default();
    propagate_tables::<S>(world, ids, read, &mut pass);

    let mut walk = Walk::default();
    for (entity, global) in pass.descend {
        propagate_children::<S>(world, ids, entity, global, &mut walk);
    }
    // The walks above already reached every deferred node below a node that
    // changed; only the rest need ordering.
    let mut deferred = pass.deferred;
    deferred.retain(|entity| !walk.propagated.contains(entity));
    sort_entities_by_hierarchy_depth(world, &mut deferred, ids.parent);
    for entity in deferred {
        propagate_node::<S>(world, ids, entity, &mut walk);
    }
    S::advance(world, read.through());
}

/// How a child of some node is placed.
#[derive(Clone, Copy)]
enum Placement<G> {
    /// The node has no transform, so the child is a root.
    Root,
    /// Under the node's final world transform.
    Under(G),
    /// The node has a transform that was never propagated; the child waits.
    Pending,
    /// The node or one of its transformed ancestors changed, so its world
    /// transform is not final yet.
    Deferred,
}

/// What the table pass collects as it goes.
struct TablePass<G> {
    /// How each parent seen so far places its children.
    parents: HashMap<Entity, Placement<G>>,
    rows: Vec<usize>,
    writes: Vec<(usize, G)>,
    /// Nodes that have no world transform yet.
    additions: Vec<(Entity, G)>,
    /// Changed nodes under a changed ancestor, for the depth-first walk.
    deferred: Vec<Entity>,
    /// Nodes whose world transform changed and that have children, with
    /// that transform.
    descend: Vec<(Entity, G)>,
    /// Ancestors met while placing a parent not seen yet.
    chain: Vec<Entity>,
}

impl<G> Default for TablePass<G> {
    fn default() -> Self {
        Self {
            parents: HashMap::new(),
            rows: Vec::new(),
            writes: Vec::new(),
            additions: Vec::new(),
            deferred: Vec::new(),
            descend: Vec::new(),
            chain: Vec::new(),
        }
    }
}

/// Below this many rows in tables whose nodes have parents, the table pass
/// stays on the calling thread. A root only copies its local transform,
/// which costs less than waking the pool; composing under a parent pays for
/// it.
#[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
const PARALLEL_ROWS: usize = 8192;
/// The most table rows one piece of the table pass covers.
const PIECE_ROWS: usize = 4096;
/// Changed world transforms by table: each table once, in id order.
#[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
type TableWrites<G> = Vec<(ArchetypeId, Vec<(usize, G)>)>;

/// A range of one table's rows, scanned and computed as one piece.
struct Piece {
    archetype: ArchetypeId,
    rows: Range<usize>,
}

/// Propagate every changed node whose transformed ancestors did not change,
/// piece by piece over the tables holding local transforms.
fn propagate_tables<S: TransformSpace>(world: &mut World, ids: Ids, read: ChangeRead, pass: &mut TablePass<S::Global>) {
    let mut pieces = Vec::new();
    let mut parented_rows = 0;
    for &archetype in world.archetypes().active_ids() {
        let table = world.archetypes().get(archetype);
        if !table.has_component(ids.local) {
            continue;
        }
        if table.has_component(ids.parent) {
            parented_rows += table.len();
        }
        for first in (0..table.len()).step_by(PIECE_ROWS) {
            pieces.push(Piece {
                archetype,
                rows: first..(first + PIECE_ROWS).min(table.len()),
            });
        }
    }

    #[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
    let pooled = parented_rows >= PARALLEL_ROWS;
    #[cfg(not(all(feature = "parallel", not(target_arch = "wasm32"))))]
    let pooled = {
        let _ = parented_rows;
        false
    };
    if pooled {
        #[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
        propagate_pieces_pooled::<S>(world, ids, read, &pieces, pass);
    } else {
        for piece in &pieces {
            pass.writes.clear();
            propagate_piece::<S>(world, ids, read, piece, pass);
            if !pass.writes.is_empty() {
                world.write_table_rows(piece.archetype, ids.global, &pass.writes);
            }
        }
    }
    // Adding a world transform moves the node's row, so it follows the
    // writes.
    for (entity, global) in pass.additions.drain(..) {
        world.add_component(entity, global);
    }
}

/// Compute every piece across the worker pool, each with its own parent
/// answers, then write the changed world transforms one table per worker.
#[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
fn propagate_pieces_pooled<S: TransformSpace>(
    world: &mut World,
    ids: Ids,
    read: ChangeRead,
    pieces: &[Piece],
    pass: &mut TablePass<S::Global>,
) {
    use rayon::prelude::*;
    let shared: &World = world;
    let found: Vec<TablePass<S::Global>> = pieces
        .par_iter()
        .map(|piece| {
            let mut found = TablePass::default();
            propagate_piece::<S>(shared, ids, read, piece, &mut found);
            found
        })
        .collect();
    let mut tables: TableWrites<S::Global> = Vec::new();
    for (piece, found) in pieces.iter().zip(found) {
        if !found.writes.is_empty() {
            match tables.last_mut() {
                Some((archetype, rows)) if *archetype == piece.archetype => {
                    rows.extend(found.writes);
                }
                _ => tables.push((piece.archetype, found.writes)),
            }
        }
        pass.additions.extend(found.additions);
        pass.deferred.extend(found.deferred);
        pass.descend.extend(found.descend);
    }
    if !tables.is_empty() {
        world.write_tables_rows(ids.global, &tables);
    }
}

fn propagate_piece<S: TransformSpace>(
    world: &World,
    ids: Ids,
    read: ChangeRead,
    piece: &Piece,
    pass: &mut TablePass<S::Global>,
) {
    let TablePass {
        parents,
        rows,
        writes,
        additions,
        deferred,
        descend,
        chain,
    } = pass;
    let archetype = piece.archetype;
    let table = world.archetypes().get(archetype);
    let Some(local_changes) = table.change_trackers(ids.local) else {
        return;
    };
    rows.clear();
    for chunk in within(local_changes.candidate_chunks(read), &piece.rows) {
        rows.extend(chunk.filter(|&row| row_changed(local_changes, row, read)));
    }
    let parent_changes = table.change_trackers(ids.parent);
    if let Some(parent_changes) = parent_changes {
        for chunk in within(parent_changes.candidate_chunks(read), &piece.rows) {
            rows.extend(
                chunk.filter(|&row| row_changed(parent_changes, row, read) && !row_changed(local_changes, row, read)),
            );
        }
    }
    if rows.is_empty() {
        return;
    }

    let locals = table
        .typed_slice_by_id::<S::Local>(ids.local)
        .expect("a table tracking local transforms stores them");
    let globals = table.typed_slice_by_id::<S::Global>(ids.global);
    let parent_column = table.typed_slice_by_id::<Parent>(ids.parent);
    let has_children = table.has_component(ids.children);
    // A row's placement depends only on its parent, and consecutive rows
    // usually share one, as bodies under a scene root do.
    let mut last: Option<(Entity, Placement<S::Global>)> = None;
    for &row in rows.iter() {
        let placement = match &parent_column {
            None => Placement::Root,
            Some(column) => {
                let parent = column[row].0;
                match last {
                    Some((seen, placement)) if seen == parent => placement,
                    _ => {
                        // A changed parent in this table, as in a moved
                        // chain or skeleton, is not final; its rows'
                        // changes are at hand.
                        let parent_moved = world.entity_location(parent).is_some_and(|(parent_table, parent_row)| {
                            parent_table == archetype
                                && (row_changed(local_changes, parent_row, read)
                                    || parent_changes.is_some_and(|trackers| row_changed(trackers, parent_row, read)))
                        });
                        if parent_moved {
                            // In a moved chain every row has its own parent,
                            // so this answer is not kept.
                            Placement::Deferred
                        } else {
                            let placement = parent_placement::<S>(world, ids, read, parent, parents, chain);
                            last = Some((parent, placement));
                            placement
                        }
                    }
                }
            }
        };
        let local = &locals[row];
        let global = match placement {
            Placement::Root => S::root(local),
            Placement::Under(parent) => S::combine(&parent, local),
            Placement::Pending => continue,
            Placement::Deferred => {
                deferred.push(table.entity_at(row));
                continue;
            }
        };
        if globals.as_ref().is_some_and(|globals| globals[row] == global) {
            continue;
        }
        match globals {
            Some(_) => writes.push((row, global)),
            None => additions.push((table.entity_at(row), global)),
        }
        if has_children {
            descend.push((table.entity_at(row), global));
        }
    }
}

/// The parts of change chunks that fall inside `rows`.
fn within<'a>(
    chunks: impl Iterator<Item = Range<usize>> + 'a,
    rows: &'a Range<usize>,
) -> impl Iterator<Item = Range<usize>> + 'a {
    chunks
        .skip_while(|chunk| chunk.end <= rows.start)
        .take_while(|chunk| chunk.start < rows.end)
        .map(|chunk| chunk.start.max(rows.start)..chunk.end.min(rows.end))
}

fn row_changed(trackers: &ComponentChangeTrackers, row: usize, read: ChangeRead) -> bool {
    let change = trackers.get(row);
    read.contains(change.added) || read.contains(change.changed)
}

/// How a child of `parent` is placed, walking up through transformed
/// ancestors not seen yet. Each node's answer is kept for its other children.
fn parent_placement<S: TransformSpace>(
    world: &World,
    ids: Ids,
    read: ChangeRead,
    parent: Entity,
    cache: &mut HashMap<Entity, Placement<S::Global>>,
    chain: &mut Vec<Entity>,
) -> Placement<S::Global> {
    if let Some(&placement) = cache.get(&parent) {
        return placement;
    }
    chain.clear();
    let mut current = parent;
    let mut above_deferred = false;
    // A parent cycle is longer than the live entities; leave it to the walk.
    let longest = world.alive_count() as usize;
    loop {
        if let Some(&placement) = cache.get(&current) {
            above_deferred = matches!(placement, Placement::Deferred);
            break;
        }
        if world.get_component_by_id::<S::Local>(current, ids.local).is_none() {
            cache.insert(current, Placement::Root);
            break;
        }
        if chain.len() > longest {
            above_deferred = true;
            break;
        }
        chain.push(current);
        match world
            .get_component_by_id::<Parent>(current, ids.parent)
            .map(|parent| parent.0)
        {
            Some(next) => current = next,
            None => break,
        }
    }
    while let Some(node) = chain.pop() {
        let deferred = above_deferred || node_changed::<S>(world, ids, read, node);
        let placement = if deferred {
            Placement::Deferred
        } else {
            match world.get_component_by_id::<S::Global>(node, ids.global) {
                Some(global) => Placement::Under(*global),
                None => Placement::Pending,
            }
        };
        cache.insert(node, placement);
        above_deferred = deferred;
    }
    cache[&parent]
}

fn node_changed<S: TransformSpace>(world: &World, ids: Ids, read: ChangeRead, entity: Entity) -> bool {
    [ids.local, ids.parent].into_iter().any(|component| {
        world
            .component_change_by_id(entity, component, read)
            .is_some_and(|change| change.added || change.changed)
    })
}

/// Propagate one changed node from its `Parent`, then its subtree if its
/// world transform changed.
fn propagate_node<S: TransformSpace>(world: &mut World, ids: Ids, entity: Entity, walk: &mut Walk<S::Global>) {
    if !world.is_alive(entity) || walk.propagated.contains(&entity) {
        return;
    }
    let Some(local) = world
        .get_component_by_id::<S::Local>(entity, ids.local)
        .map(|value| *value)
    else {
        return;
    };
    let parent = world
        .get_component_by_id::<Parent>(entity, ids.parent)
        .map(|parent| parent.0);
    let global = match parent {
        None => S::root(&local),
        Some(parent) => match world
            .get_component_by_id::<S::Global>(parent, ids.global)
            .map(|value| *value)
        {
            Some(parent_global) => S::combine(&parent_global, &local),
            // The parent's own transform is not propagated yet.
            None if world.get_component_by_id::<S::Local>(parent, ids.local).is_some() => {
                return;
            }
            // A parent without a transform (a general node) leaves this node
            // a transform root.
            None => S::root(&local),
        },
    };

    walk.propagated.insert(entity);
    if write_if_changed::<S>(world, ids, entity, global) {
        propagate_children::<S>(world, ids, entity, global, walk);
    }
}

/// What the depth-first walk keeps from one family to the next. A family is
/// a node whose world transform changed and the children it lists.
struct Walk<G> {
    /// Nodes already propagated in this pass. The first family to list a
    /// node places it.
    propagated: HashSet<Entity>,
    /// Nodes whose children are still to compute, with their new world
    /// transforms, the next one on top.
    families: Vec<(Entity, G)>,
    /// The current family's children, with their tables and rows.
    located: Vec<(ArchetypeId, usize, Entity)>,
    writes: Vec<(usize, G)>,
    /// Children that have no world transform yet.
    additions: Vec<(Entity, G)>,
    /// Children whose world transform changed and that have children.
    below: Vec<(Entity, G)>,
}

impl<G> Default for Walk<G> {
    fn default() -> Self {
        Self {
            propagated: HashSet::new(),
            families: Vec::new(),
            located: Vec::new(),
            writes: Vec::new(),
            additions: Vec::new(),
            below: Vec::new(),
        }
    }
}

/// Recompute the subtree below `entity`, whose world transform just became
/// `global`, a family at a time: the children are located, then composed
/// and written table by table, under one change cursor per table.
fn propagate_children<S: TransformSpace>(
    world: &mut World,
    ids: Ids,
    entity: Entity,
    global: S::Global,
    walk: &mut Walk<S::Global>,
) {
    walk.families.push((entity, global));
    while let Some((parent, parent_global)) = walk.families.pop() {
        locate_children(world, ids.children, parent, walk);
        // Each child depends only on its parent and itself, so siblings are
        // taken by table, in whatever order.
        walk.located.sort_unstable_by_key(|&(archetype, _, _)| archetype.0);
        for siblings in walk.located.chunk_by(|a, b| a.0 == b.0) {
            let archetype = siblings[0].0;
            compose_children::<S>(
                world,
                ids,
                siblings,
                parent_global,
                &mut walk.writes,
                &mut walk.additions,
                &mut walk.below,
            );
            if !walk.writes.is_empty() {
                world.write_table_rows(archetype, ids.global, &walk.writes);
                walk.writes.clear();
            }
        }
        // Adding a world transform moves the node's row, so it follows the
        // writes to the rows located above.
        for (child, global) in walk.additions.drain(..) {
            world.add_component(child, global);
        }
        walk.families.extend(walk.below.drain(..).rev());
    }
}

/// Find where `parent`'s live children are stored, skipping and claiming
/// those already propagated.
fn locate_children<G>(world: &World, children: ComponentTypeId, parent: Entity, walk: &mut Walk<G>) {
    walk.located.clear();
    let Some(list) = world.get_component_by_id::<Children>(parent, children) else {
        return;
    };
    // A wide family would otherwise regrow both a child at a time.
    walk.located.reserve(list.0.len());
    walk.propagated.reserve(list.0.len());
    for &child in list.0.iter() {
        if let Some((archetype, row)) = world.entity_location(child)
            && walk.propagated.insert(child)
        {
            walk.located.push((archetype, row, child));
        }
    }
}

/// Compose `siblings`, located in one table, under their parent's world
/// transform, collecting the rows whose world transform changed. Children
/// without a local transform are skipped.
fn compose_children<S: TransformSpace>(
    world: &World,
    ids: Ids,
    siblings: &[(ArchetypeId, usize, Entity)],
    parent_global: S::Global,
    writes: &mut Vec<(usize, S::Global)>,
    additions: &mut Vec<(Entity, S::Global)>,
    below: &mut Vec<(Entity, S::Global)>,
) {
    let table = world.archetypes().get(siblings[0].0);
    let Some(locals) = table.typed_slice_by_id::<S::Local>(ids.local) else {
        return;
    };
    let globals = table.typed_slice_by_id::<S::Global>(ids.global);
    let has_children = table.has_component(ids.children);
    writes.reserve(siblings.len());
    for &(_, row, child) in siblings {
        let global = S::combine(&parent_global, &locals[row]);
        match &globals {
            Some(globals) if globals[row] == global => continue,
            Some(_) => writes.push((row, global)),
            None => additions.push((child, global)),
        }
        if has_children {
            below.push((child, global));
        }
    }
}

fn write_if_changed<S: TransformSpace>(world: &mut World, ids: Ids, entity: Entity, global: S::Global) -> bool {
    let existing = world
        .get_component_by_id::<S::Global>(entity, ids.global)
        .map(|existing| *existing == global);
    match existing {
        Some(true) => false,
        Some(false) => {
            *world
                .get_component_mut_by_id::<S::Global>(entity, ids.global)
                .expect("world transform was read above") = global;
            true
        }
        None => {
            world.add_component(entity, global);
            true
        }
    }
}
