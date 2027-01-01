use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use acacia_ecs::schedule::maximum_frontier_width;

use crate::depth_resolve::{DepthResolve, plan_depth_resolves};
use crate::error::RenderGraphError;
use crate::graph::RhiRenderGraph;
use crate::pass::PassId;
use crate::resource::{VirtualResourceDesc, VirtualResourceId};

/// Result of compiling a render graph: topologically sorted pass order,
/// live pass set (after dead pass elimination), and resource lifetimes.
#[derive(Debug)]
pub struct CompiledGraph {
    /// Passes in execution order (topologically sorted, dead passes removed).
    pub pass_order: Vec<PassId>,
    pub(crate) recording_schedule: RecordingSchedule,
    /// Set of passes that survived dead pass elimination.
    pub live_passes: HashSet<PassId>,
    /// Lifetime of each live resource (indices into `pass_order`).
    pub resource_lifetimes: HashMap<VirtualResourceId, ResourceLifetime>,
    /// The multisampled depths, and the motion drawn against them, resolved
    /// before a pass samples them, in pass order.
    pub(crate) depth_resolves: Vec<DepthResolve>,
}

#[derive(Debug)]
pub(crate) struct RecordingSchedule {
    pub(crate) initial_dependencies: Vec<u32>,
    pub(crate) dependents: Vec<Vec<usize>>,
    pub(crate) maximum_frontier_width: usize,
}

/// The range of pass_order indices during which a resource is alive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceLifetime {
    /// Index in pass_order where the resource is first written.
    pub first_use: usize,
    /// Index in pass_order where the resource is last used -- read OR
    /// written. A writer can follow the last reader (write-after-read, e.g.
    /// `hdr` re-written by the transmissive pass after the scene-color
    /// snapshot sampled it), so this spans both edge sets.
    pub last_use: usize,
}

const COMPILED_GRAPH_CACHE_CAPACITY: usize = 8;

impl RhiRenderGraph {
    /// Compile the graph with strict orphan-writer validation.
    pub fn compile(&self) -> Result<CompiledGraph, RenderGraphError> {
        self.compile_inner()
    }

    pub(crate) fn compile_cached(&mut self) -> Result<Arc<CompiledGraph>, RenderGraphError> {
        let signature = self.compile_signature();
        if let Some(index) = self
            .compiled_cache
            .iter()
            .position(|entry| entry.signature == signature)
        {
            let entry = self.compiled_cache.remove(index);
            let compiled = Arc::clone(&entry.compiled);
            self.compiled_cache.push(entry);
            return Ok(compiled);
        }

        let compiled = Arc::new(self.compile()?);
        if self.compiled_cache.len() == COMPILED_GRAPH_CACHE_CAPACITY {
            self.compiled_cache.remove(0);
        }
        self.compiled_cache.push(crate::graph::CompiledGraphCache {
            signature,
            compiled: Arc::clone(&compiled),
        });
        Ok(compiled)
    }

    fn compile_inner(&self) -> Result<CompiledGraph, RenderGraphError> {
        let output = match self.output {
            _ if self.frame_scoped => None,
            Some(output) => Some(output),
            None => return Err(RenderGraphError::NoOutput),
        };

        // Step 1: Build adjacency (writer -> reader edges) and in-degree counts
        let pass_count = self.passes.len();
        let mut adjacency: Vec<Vec<usize>> = vec![Vec::new(); pass_count];
        let mut in_degree: Vec<u32> = vec![0; pass_count];

        // a) Chain edges between consecutive writers of the same resource.
        for resource in &self.resources {
            for pair in resource.writers.windows(2) {
                let (prev, next) = (pair[0], pair[1]);
                add_dependency(&mut adjacency, &mut in_degree, prev, next);
            }
        }

        // b) Latest prior writer-to-reader edges for explicit reads.
        //
        // Resources can be written more than once for overdraw-style output
        // chains. A pass that reads an imported target before a later writer
        // must not depend on that later writer, or the writer chain and read
        // edge form a false cycle.
        for resource in &self.resources {
            for &reader in &resource.readers {
                let reader_index = reader.0 as usize;
                if let Some(&writer) = resource
                    .writers
                    .iter()
                    .rev()
                    .find(|writer| writer.0 as usize != reader_index && writer.0 < reader.0)
                {
                    add_dependency(&mut adjacency, &mut in_degree, writer, PassId(reader_index as u32));
                }
            }
        }

        // c) A later writer waits for every reader since the previous writer.
        // This write-after-read edge is what makes parallel recording safe:
        // registration order defines the resource version seen by a reader,
        // and a later overwrite cannot enter the same recording batch.
        for resource in &self.resources {
            for (writer_index, &writer) in resource.writers.iter().enumerate() {
                let previous_writer = writer_index.checked_sub(1).map(|index| resource.writers[index]);
                for &reader in &resource.readers {
                    let follows_previous = previous_writer.is_none_or(|previous| reader.0 > previous.0);
                    if follows_previous && reader.0 < writer.0 {
                        add_dependency(&mut adjacency, &mut in_degree, reader, writer);
                    }
                }
            }
        }

        // d) Untracked resource accesses remain in declaration order.
        for (index, pass) in self.passes.iter().enumerate() {
            if !pass.has_side_effects {
                continue;
            }
            let effect = PassId(index as u32);
            for before in 0..index {
                add_dependency(&mut adjacency, &mut in_degree, PassId(before as u32), effect);
            }
            for after in (index + 1)..pass_count {
                add_dependency(&mut adjacency, &mut in_degree, effect, PassId(after as u32));
            }
        }

        // Step 2: Kahn's algorithm for topological sort
        let topo_order = topological_sort(&adjacency, &in_degree, pass_count)?;

        // Step 3: Dead pass elimination -- BFS backward from live roots
        let live_passes = match output {
            Some(output) => dead_pass_elimination(self, output),
            None => (0..pass_count as u32).map(PassId).collect(),
        };

        // Step 3.5: Validate all resources read by live passes have writers or are imported
        for &pass_id in &live_passes {
            let pass = &self.passes[pass_id.0 as usize];
            for res_id in pass.all_reads() {
                let resource = &self.resources[res_id.0 as usize];
                if resource.writer.is_none()
                    && !matches!(
                        resource.desc,
                        VirtualResourceDesc::ImportedTexture { .. }
                            | VirtualResourceDesc::ImportedBuffer { .. }
                            | VirtualResourceDesc::ImportedGpuBuffer { .. }
                            | VirtualResourceDesc::PendingRuntimeRenderTexture { .. }
                            | VirtualResourceDesc::PendingComputeBuffer { .. }
                    )
                {
                    return Err(RenderGraphError::ResourceNotWritten(resource.name.clone()));
                }
            }
        }

        // Step 3.6: A registered pass that
        // would be eliminated must have a non-output resource write that no
        // pass reads -- surface the dangling resource by name.
        if let Some(orphan) = output.and_then(|output| find_orphan_writer(self, &live_passes, output)) {
            return Err(orphan);
        }

        // Step 4: Filter topo order to live passes only
        let pass_order: Vec<PassId> = topo_order.into_iter().filter(|id| live_passes.contains(id)).collect();

        // Step 4.5: Keep the live dependency graph instead of reducing it to
        // barrier-separated levels. The executor can start each pass as soon
        // as that pass's own prerequisites finish.
        let recording_schedule = build_recording_schedule(&adjacency, &live_passes, &pass_order);

        // Step 5: Compute resource lifetimes
        let resource_lifetimes = compute_resource_lifetimes(self, &pass_order);

        // Step 6: Resolve each multisampled depth a pass samples.
        let depth_resolves = plan_depth_resolves(self, &pass_order);

        Ok(CompiledGraph {
            pass_order,
            recording_schedule,
            live_passes,
            resource_lifetimes,
            depth_resolves,
        })
    }

    fn compile_signature(&self) -> u64 {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.output.hash(&mut hasher);
        // Which depths need a resolve depends on the sample count.
        self.sample_count.hash(&mut hasher);

        self.passes.len().hash(&mut hasher);
        for pass in &self.passes {
            pass.name.hash(&mut hasher);
            pass.has_side_effects.hash(&mut hasher);
            match pass.kind {
                crate::pass::PassKind::Render => 0u8.hash(&mut hasher),
                crate::pass::PassKind::Compute => 1u8.hash(&mut hasher),
            }
            pass.color_outputs.hash(&mut hasher);
            pass.depth_output.hash(&mut hasher);
            pass.reads.hash(&mut hasher);
            pass.sampled.hash(&mut hasher);
            pass.sampled_multisampled.hash(&mut hasher);
            pass.kept.hash(&mut hasher);
            pass.buffer_writes.hash(&mut hasher);
            pass.buffer_reads.hash(&mut hasher);
        }

        self.frame_scoped.hash(&mut hasher);
        self.kept.hash(&mut hasher);
        self.kept_aliases.hash(&mut hasher);
        self.resources.len().hash(&mut hasher);
        for resource in &self.resources {
            resource.name.hash(&mut hasher);
            resource.packed_alpha.hash(&mut hasher);
            resource.packed_color.hash(&mut hasher);
            resource.writer.hash(&mut hasher);
            resource.writers.hash(&mut hasher);
            resource.readers.hash(&mut hasher);
            match &resource.desc {
                VirtualResourceDesc::Texture {
                    format,
                    sizing,
                    dimension,
                    depth_or_array_layers,
                    mip_levels,
                    sample_count,
                    default_clear_color,
                } => {
                    0u8.hash(&mut hasher);
                    format.hash(&mut hasher);
                    match sizing {
                        crate::resource::ResourceSizing::ViewportRelative(scale) => {
                            0u8.hash(&mut hasher);
                            scale.to_bits().hash(&mut hasher);
                        }
                        crate::resource::ResourceSizing::Fixed { width, height } => {
                            1u8.hash(&mut hasher);
                            width.hash(&mut hasher);
                            height.hash(&mut hasher);
                        }
                        crate::resource::ResourceSizing::OutputRelative(scale) => {
                            2u8.hash(&mut hasher);
                            scale.to_bits().hash(&mut hasher);
                        }
                        crate::resource::ResourceSizing::Matching { resource: id, scale } => {
                            3u8.hash(&mut hasher);
                            id.hash(&mut hasher);
                            scale.to_bits().hash(&mut hasher);
                        }
                    }
                    dimension.hash(&mut hasher);
                    depth_or_array_layers.hash(&mut hasher);
                    mip_levels.hash(&mut hasher);
                    sample_count.hash(&mut hasher);
                    default_clear_color
                        .map(|c| (c.r.to_bits(), c.g.to_bits(), c.b.to_bits(), c.a.to_bits()))
                        .hash(&mut hasher);
                }
                VirtualResourceDesc::Buffer { usage, size } => {
                    1u8.hash(&mut hasher);
                    usage.bits().hash(&mut hasher);
                    size.hash(&mut hasher);
                }
                VirtualResourceDesc::ImportedTexture { .. } => {
                    2u8.hash(&mut hasher);
                }
                VirtualResourceDesc::ImportedBuffer { .. } => {
                    3u8.hash(&mut hasher);
                }
                VirtualResourceDesc::ImportedGpuBuffer { .. } => {
                    4u8.hash(&mut hasher);
                }
                VirtualResourceDesc::PendingRuntimeRenderTexture { .. } => {
                    5u8.hash(&mut hasher);
                }
                VirtualResourceDesc::PendingComputeBuffer { .. } => {
                    6u8.hash(&mut hasher);
                }
            }
        }

        hasher.finish()
    }
}

fn add_dependency(adjacency: &mut [Vec<usize>], in_degree: &mut [u32], before: PassId, after: PassId) {
    let before = before.0 as usize;
    let after = after.0 as usize;
    if before == after || adjacency[before].contains(&after) {
        return;
    }
    adjacency[before].push(after);
    in_degree[after] += 1;
}

fn build_recording_schedule(
    adjacency: &[Vec<usize>],
    live_passes: &HashSet<PassId>,
    pass_order: &[PassId],
) -> RecordingSchedule {
    let mut order_index = vec![usize::MAX; adjacency.len()];
    for (index, pass) in pass_order.iter().enumerate() {
        order_index[pass.0 as usize] = index;
    }

    let mut initial_dependencies = vec![0_u32; pass_order.len()];
    let mut dependents = vec![Vec::new(); pass_order.len()];
    for &before in live_passes {
        let before_index = order_index[before.0 as usize];
        for &after in &adjacency[before.0 as usize] {
            if !live_passes.contains(&PassId(after as u32)) {
                continue;
            }
            let after_index = order_index[after];
            dependents[before_index].push(after_index);
            initial_dependencies[after_index] += 1;
        }
    }
    for after in &mut dependents {
        after.sort_unstable();
    }
    let maximum_frontier_width = maximum_frontier_width(&initial_dependencies, &dependents);
    RecordingSchedule {
        initial_dependencies,
        dependents,
        maximum_frontier_width,
    }
}

/// Kahn's algorithm: returns passes in topological order.
fn topological_sort(
    adjacency: &[Vec<usize>],
    in_degree: &[u32],
    pass_count: usize,
) -> Result<Vec<PassId>, RenderGraphError> {
    let mut in_degree = in_degree.to_vec();
    let mut queue = VecDeque::new();
    let mut order = Vec::with_capacity(pass_count);

    for (i, &deg) in in_degree.iter().enumerate() {
        if deg == 0 {
            queue.push_back(i);
        }
    }

    while let Some(node) = queue.pop_front() {
        order.push(PassId(node as u32));
        for &neighbor in &adjacency[node] {
            in_degree[neighbor] -= 1;
            if in_degree[neighbor] == 0 {
                queue.push_back(neighbor);
            }
        }
    }

    if order.len() != pass_count {
        return Err(RenderGraphError::CyclicDependency);
    }

    Ok(order)
}

/// BFS backward from the output and external effects to find all live passes.
fn dead_pass_elimination(graph: &RhiRenderGraph, output: VirtualResourceId) -> HashSet<PassId> {
    let output = &graph.resources[output.0 as usize];
    let kept_passes = graph
        .passes
        .iter()
        .enumerate()
        .filter(|(_, pass)| pass.kept)
        .map(|(index, _)| PassId(index as u32));
    let kept_texture_writers = graph
        .kept
        .iter()
        .filter_map(|name| graph.resource_names.get(name))
        .flat_map(|id| graph.resources[id.0 as usize].writers.iter().copied());
    let kept_alias_writers = graph
        .kept_aliases
        .iter()
        .flat_map(|(_, id)| graph.resources[id.0 as usize].writers.iter().copied());
    let side_effect_passes = graph
        .passes
        .iter()
        .enumerate()
        .filter(|(_, pass)| pass.has_side_effects)
        .map(|(index, _)| PassId(index as u32));
    // Seed: ALL writers of the output resource (overdraw chains need every
    // writer), the passes that read it (for imported resources written by
    // external code), the passes whose result leaves the graph, and the
    // passes with effects outside it.
    let seeds = output
        .writers
        .iter()
        .chain(&output.readers)
        .copied()
        .chain(kept_passes)
        .chain(kept_texture_writers)
        .chain(kept_alias_writers)
        .chain(side_effect_passes);

    let mut live = HashSet::new();
    let mut queue = VecDeque::new();
    for pass in seeds {
        if live.insert(pass) {
            queue.push_back(pass);
        }
    }

    while let Some(pass_id) = queue.pop_front() {
        let pass = &graph.passes[pass_id.0 as usize];
        // For each resource this pass reads, mark ALL writers as live
        for res_id in pass.all_reads() {
            let resource = &graph.resources[res_id.0 as usize];
            for &writer in &resource.writers {
                if live.insert(writer) {
                    queue.push_back(writer);
                }
            }
        }
    }

    live
}

/// Orphan-writer validation for the sole compile contract.
///
/// Returns `Some(OrphanWriter)` for the first eliminated pass whose write
/// produces a resource that no other pass reads. The returned error names the
/// pass and the orphaned resource so the caller can diagnose the registration
/// gap (e.g., "ssao_blur wrote ao_blurred but no lighting pass consumed it").
///
/// Passes that ARE in the live set, or that only write the graph's declared
/// output, are not reported -- those are intentional terminal writers.
///
/// Iteration order is deterministic: passes are inspected in registration
/// order (`PassId` ascending), and writes within a pass are inspected in
/// declaration order (`all_writes`). The end-of-chain orphan -- the last
/// writer in a dropped sub-graph -- is preferred because it is the resource
/// the user would expect a downstream pass to read.
fn find_orphan_writer(
    graph: &RhiRenderGraph,
    live_passes: &HashSet<PassId>,
    output: VirtualResourceId,
) -> Option<RenderGraphError> {
    let mut chosen: Option<(PassId, VirtualResourceId)> = None;

    for (pass_idx, pass) in graph.passes.iter().enumerate() {
        let pass_id = PassId(pass_idx as u32);
        if live_passes.contains(&pass_id) {
            continue;
        }
        for res_id in pass.all_writes() {
            if res_id == output {
                continue;
            }
            let resource = &graph.resources[res_id.0 as usize];
            if resource.readers.is_empty() {
                // Prefer the latest (highest PassId) orphan so the reported
                // dangling resource is the chain's final output -- the one
                // the missing consumer was expected to read.
                match chosen {
                    Some((prev_pass, _)) if prev_pass.0 >= pass_id.0 => {}
                    _ => chosen = Some((pass_id, res_id)),
                }
                break;
            }
        }
    }

    chosen.map(|(pass_id, res_id)| RenderGraphError::OrphanWriter {
        pass: graph.passes[pass_id.0 as usize].name.clone(),
        resource: graph.resources[res_id.0 as usize].name.clone(),
    })
}

/// Compute resource lifetimes as indices into the (pruned) pass_order.
fn compute_resource_lifetimes(
    graph: &RhiRenderGraph,
    pass_order: &[PassId],
) -> HashMap<VirtualResourceId, ResourceLifetime> {
    // PassId values are dense registration indices, so a vector reverse lookup
    // avoids hashing every resource writer/reader during graph compilation.
    let mut pass_index = vec![None; graph.passes.len()];
    for (index, &pass_id) in pass_order.iter().enumerate() {
        pass_index[pass_id.0 as usize] = Some(index);
    }

    let mut lifetimes = HashMap::new();

    for (res_idx, resource) in graph.resources.iter().enumerate() {
        let res_id = VirtualResourceId(res_idx as u32);

        // ALL writers matter, not just the most recent one: `first_use` is
        // the earliest live writer, and a writer can follow the last reader
        // (write-after-read, e.g. `hdr` re-written by the transmissive pass
        // after the scene-color snapshot sampled it), so `last_use` is the
        // max across writers AND readers. Releasing at the last read would
        // free the resource out from under its remaining writers.
        let writer_indices = || resource.writers.iter().filter_map(|pid| pass_index[pid.0 as usize]);
        let first_writer_idx = writer_indices().min();
        let last_writer_idx = writer_indices().max();

        let max_reader_idx = resource
            .readers
            .iter()
            .filter_map(|pid| pass_index[pid.0 as usize])
            .max();

        // Only track lifetimes for resources used by live passes
        match (first_writer_idx, max_reader_idx) {
            (Some(first), reader_idx) => {
                // Written (and possibly read; a write-only resource such as
                // the graph output lives through its last writer).
                let last = last_writer_idx.unwrap_or(first).max(reader_idx.unwrap_or(first));
                lifetimes.insert(
                    res_id,
                    ResourceLifetime {
                        first_use: first,
                        last_use: last,
                    },
                );
            }
            (None, Some(last)) => {
                // Imported resource read by live passes
                lifetimes.insert(
                    res_id,
                    ResourceLifetime {
                        first_use: 0,
                        last_use: last,
                    },
                );
            }
            (None, None) => {
                // Dead resource, no lifetime
            }
        }
    }

    lifetimes
}

#[cfg(test)]
#[path = "tests/compile/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/compile/volumes.rs"]
mod volume_tests;
