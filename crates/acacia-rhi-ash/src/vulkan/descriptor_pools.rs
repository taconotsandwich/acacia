#[cfg(debug_assertions)]
use std::collections::HashMap;
#[cfg(debug_assertions)]
use std::thread::ThreadId;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use acacia_rhi::{BindGroupLifetime, RhiResult};
use ash::vk;

use super::{
    device::{DeviceOwner, lock},
    error::resource_error,
};

pub(super) const DESCRIPTOR_RING_FRAMES: usize = 3;
const SETS_PER_TRANSIENT_POOL: u32 = 256;
const SETS_PER_PERSISTENT_POOL: u32 = 256;
const MAX_CLEAN_DESCRIPTOR_POOLS: usize = 6;
#[cfg(debug_assertions)]
const MAX_TRANSIENT_AGE: u64 = (DESCRIPTOR_RING_FRAMES * 2) as u64;

const TRANSIENT_POOL_CAPACITIES: [(vk::DescriptorType, u32); 7] = [
    (vk::DescriptorType::UNIFORM_BUFFER, 512),
    (vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC, 256),
    (vk::DescriptorType::STORAGE_BUFFER, 512),
    (vk::DescriptorType::STORAGE_BUFFER_DYNAMIC, 128),
    (vk::DescriptorType::SAMPLER, 256),
    (vk::DescriptorType::SAMPLED_IMAGE, 1024),
    (vk::DescriptorType::STORAGE_IMAGE, 256),
];

/// Sized so one persistent pool holds `SETS_PER_PERSISTENT_POOL` (256) PBR
/// material bind groups (`1 UBO + 10 SAMPLED_IMAGE + 4 SAMPLER`) at full set
/// occupancy.
const PERSISTENT_POOL_CAPACITIES: [(vk::DescriptorType, u32); 7] = [
    (vk::DescriptorType::UNIFORM_BUFFER, 512),
    (vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC, 64),
    (vk::DescriptorType::STORAGE_BUFFER, 256),
    (vk::DescriptorType::STORAGE_BUFFER_DYNAMIC, 32),
    (vk::DescriptorType::SAMPLER, 1024),
    (vk::DescriptorType::SAMPLED_IMAGE, 2560),
    (vk::DescriptorType::STORAGE_IMAGE, 64),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum PoolKind {
    Transient,
    Persistent,
}

impl PoolKind {
    const fn max_sets(self) -> u32 {
        match self {
            Self::Transient => SETS_PER_TRANSIENT_POOL,
            Self::Persistent => SETS_PER_PERSISTENT_POOL,
        }
    }

    const fn base_capacities(self) -> &'static [(vk::DescriptorType, u32)] {
        match self {
            Self::Transient => &TRANSIENT_POOL_CAPACITIES,
            Self::Persistent => &PERSISTENT_POOL_CAPACITIES,
        }
    }
}

struct SharedDescriptorPool {
    raw: vk::DescriptorPool,
    kind: PoolKind,
    max_sets: u32,
    capacities: Vec<vk::DescriptorPoolSize>,
    used_capacities: Vec<vk::DescriptorPoolSize>,
    live_sets: u32,
    allocated_sets: u32,
    allocated_since_reset: bool,
}

impl SharedDescriptorPool {
    fn new(raw: vk::DescriptorPool, kind: PoolKind, capacities: Vec<vk::DescriptorPoolSize>) -> Self {
        let used_capacities = capacities
            .iter()
            .map(|size| vk::DescriptorPoolSize {
                ty: size.ty,
                descriptor_count: 0,
            })
            .collect();
        Self {
            raw,
            kind,
            max_sets: kind.max_sets(),
            capacities,
            used_capacities,
            live_sets: 0,
            allocated_sets: 0,
            allocated_since_reset: false,
        }
    }

    fn has_remaining_sets(&self) -> bool {
        self.allocated_sets < self.max_sets
    }

    fn can_fit(&self, required: &[vk::DescriptorPoolSize]) -> bool {
        if !self.has_remaining_sets() {
            return false;
        }
        required.iter().all(|req| {
            self.capacities
                .iter()
                .zip(self.used_capacities.iter())
                .any(|(cap, used)| {
                    cap.ty == req.ty
                        && used.descriptor_count.saturating_add(req.descriptor_count) <= cap.descriptor_count
                })
        })
    }

    fn record_allocation(&mut self, required: &[vk::DescriptorPoolSize]) {
        self.live_sets += 1;
        self.allocated_sets = self.allocated_sets.saturating_add(1);
        self.allocated_since_reset = true;
        for req in required {
            if let Some(used) = self.used_capacities.iter_mut().find(|entry| entry.ty == req.ty) {
                used.descriptor_count = used.descriptor_count.saturating_add(req.descriptor_count);
            }
        }
    }

    fn record_release(&mut self) {
        debug_assert!(self.live_sets > 0, "descriptor pool live_sets underflow");
        self.live_sets -= 1;
    }

    fn reset_tracking(&mut self) {
        self.allocated_sets = 0;
        self.allocated_since_reset = false;
        for used in &mut self.used_capacities {
            used.descriptor_count = 0;
        }
    }
}

#[cfg(debug_assertions)]
struct TrackedTransient {
    label: Option<String>,
    creator_thread: ThreadId,
    created_thread_submissions: u64,
}

#[cfg(debug_assertions)]
struct StaleTransient {
    label: Option<String>,
    age: u64,
}

struct DescriptorAllocatorState {
    pools: Vec<Option<SharedDescriptorPool>>,
    ring: [Option<usize>; DESCRIPTOR_RING_FRAMES],
    ring_cursor: usize,
    persistent_pools: VecDeque<usize>,
    clean_transient_pools: Vec<usize>,
    clean_persistent_pools: Vec<usize>,
    shutting_down: bool,
    #[cfg(debug_assertions)]
    submitted_submissions: HashMap<ThreadId, u64>,
    #[cfg(debug_assertions)]
    completed_submissions: HashMap<ThreadId, u64>,
    #[cfg(debug_assertions)]
    next_transient_id: u64,
    #[cfg(debug_assertions)]
    live_transients: HashMap<u64, TrackedTransient>,
    #[cfg(test)]
    pools_created: usize,
    #[cfg(test)]
    pool_resets: usize,
}

impl Default for DescriptorAllocatorState {
    fn default() -> Self {
        Self {
            pools: Vec::new(),
            ring: [None; DESCRIPTOR_RING_FRAMES],
            ring_cursor: 0,
            persistent_pools: VecDeque::new(),
            clean_transient_pools: Vec::new(),
            clean_persistent_pools: Vec::new(),
            shutting_down: false,
            #[cfg(debug_assertions)]
            submitted_submissions: HashMap::new(),
            #[cfg(debug_assertions)]
            completed_submissions: HashMap::new(),
            #[cfg(debug_assertions)]
            next_transient_id: 0,
            #[cfg(debug_assertions)]
            live_transients: HashMap::new(),
            #[cfg(test)]
            pools_created: 0,
            #[cfg(test)]
            pool_resets: 0,
        }
    }
}

#[cfg(debug_assertions)]
impl DescriptorAllocatorState {
    fn track_transient(&mut self, label: Option<&str>) -> u64 {
        self.next_transient_id = self.next_transient_id.wrapping_add(1).max(1);
        let id = self.next_transient_id;
        let creator_thread = std::thread::current().id();
        // Anchor to submitted (not completed) count so earlier in-flight
        // submissions completing cannot age a bind group created after them.
        let created_thread_submissions = self.submitted_submissions.get(&creator_thread).copied().unwrap_or(0);
        self.live_transients.insert(
            id,
            TrackedTransient {
                label: label.map(str::to_owned),
                creator_thread,
                created_thread_submissions,
            },
        );
        id
    }

    fn find_stale_transient(&self, thread: ThreadId) -> Option<StaleTransient> {
        let completed = self.completed_submissions.get(&thread).copied().unwrap_or(0);
        let mut stale: Option<StaleTransient> = None;
        for entry in self.live_transients.values() {
            if entry.creator_thread != thread {
                continue;
            }
            let age = completed.saturating_sub(entry.created_thread_submissions);
            if age >= MAX_TRANSIENT_AGE && stale.as_ref().is_none_or(|best| age > best.age) {
                stale = Some(StaleTransient {
                    label: entry.label.clone(),
                    age,
                });
            }
        }
        stale
    }
}

/// Allocates descriptor sets from shared multi-set pools without
/// `FREE_DESCRIPTOR_SET`, resetting each pool in O(1) once all of its sets
/// drop. Callers declare [`BindGroupLifetime`] explicitly: transient sets
/// cycle through a per-frame ring and persistent sets use dedicated pools
/// sized for cached engine bind groups.
///
/// Stores no reference to `DeviceOwner` so a freshly opened device keeps a
/// unique owner `Arc`; each `DescriptorAllocation` retains the `DeviceOwner`
/// used when releasing or destroying its pool.
#[derive(Default)]
pub(super) struct DescriptorAllocator {
    state: Mutex<DescriptorAllocatorState>,
}

pub(super) struct DescriptorAllocation {
    pub set: vk::DescriptorSet,
    pool_index: usize,
    #[cfg(debug_assertions)]
    transient_id: Option<u64>,
    allocator: Arc<DescriptorAllocator>,
    owner: Arc<DeviceOwner>,
}

impl Drop for DescriptorAllocation {
    fn drop(&mut self) {
        self.allocator.release(
            &self.owner,
            self.pool_index,
            #[cfg(debug_assertions)]
            self.transient_id,
        );
    }
}

impl DescriptorAllocator {
    pub(super) fn allocate(
        self: &Arc<Self>,
        owner: &Arc<DeviceOwner>,
        layout: vk::DescriptorSetLayout,
        required: &[vk::DescriptorPoolSize],
        lifetime: BindGroupLifetime,
        label: Option<&str>,
    ) -> RhiResult<DescriptorAllocation> {
        #[cfg(not(debug_assertions))]
        let _ = label;
        let mut state = lock(&self.state);
        match lifetime {
            BindGroupLifetime::Persistent => self.allocate_persistent(owner, &mut state, layout, required),
            BindGroupLifetime::Transient => self.allocate_transient(
                owner,
                &mut state,
                layout,
                required,
                #[cfg(debug_assertions)]
                label,
            ),
        }
    }

    fn allocate_persistent(
        self: &Arc<Self>,
        owner: &Arc<DeviceOwner>,
        state: &mut DescriptorAllocatorState,
        layout: vk::DescriptorSetLayout,
        required: &[vk::DescriptorPoolSize],
    ) -> RhiResult<DescriptorAllocation> {
        let count = state.persistent_pools.len();
        for _ in 0..count {
            let Some(index) = state.persistent_pools.pop_front() else {
                break;
            };
            if !pool_can_fit(&state.pools[index], required) {
                if pool_has_remaining_sets(&state.pools[index]) {
                    state.persistent_pools.push_back(index);
                }
                continue;
            }
            match self.try_allocate_from(owner, state, index, layout, required) {
                Ok(set) => {
                    if pool_has_remaining_sets(&state.pools[index]) {
                        state.persistent_pools.push_front(index);
                    }
                    return Ok(self.wrap_allocation(
                        owner,
                        index,
                        set,
                        #[cfg(debug_assertions)]
                        None,
                    ));
                }
                Err(error) if is_pool_exhausted(error) => {}
                Err(error) => {
                    state.persistent_pools.push_back(index);
                    return Err(resource_error("failed to allocate a Vulkan descriptor set", error));
                }
            }
        }
        let (index, set) = self.allocate_from_clean_or_new(owner, state, PoolKind::Persistent, layout, required)?;
        if pool_has_remaining_sets(&state.pools[index]) {
            state.persistent_pools.push_front(index);
        }
        Ok(self.wrap_allocation(
            owner,
            index,
            set,
            #[cfg(debug_assertions)]
            None,
        ))
    }

    fn allocate_transient(
        self: &Arc<Self>,
        owner: &Arc<DeviceOwner>,
        state: &mut DescriptorAllocatorState,
        layout: vk::DescriptorSetLayout,
        required: &[vk::DescriptorPoolSize],
        #[cfg(debug_assertions)] label: Option<&str>,
    ) -> RhiResult<DescriptorAllocation> {
        let cursor = state.ring_cursor;
        if let Some(index) = state.ring[cursor] {
            if pool_can_fit(&state.pools[index], required) {
                match self.try_allocate_from(owner, state, index, layout, required) {
                    Ok(set) => {
                        #[cfg(debug_assertions)]
                        let tracked = Some(state.track_transient(label));
                        return Ok(self.wrap_allocation(
                            owner,
                            index,
                            set,
                            #[cfg(debug_assertions)]
                            tracked,
                        ));
                    }
                    Err(error) if is_pool_exhausted(error) => {
                        self.retire_ring_slot(owner, state, cursor, index);
                    }
                    Err(error) => return Err(resource_error("failed to allocate a Vulkan descriptor set", error)),
                }
            } else {
                self.retire_ring_slot(owner, state, cursor, index);
            }
        }
        let (index, set) = self.allocate_from_clean_or_new(owner, state, PoolKind::Transient, layout, required)?;
        state.ring[cursor] = Some(index);
        #[cfg(debug_assertions)]
        let tracked = Some(state.track_transient(label));
        Ok(self.wrap_allocation(
            owner,
            index,
            set,
            #[cfg(debug_assertions)]
            tracked,
        ))
    }

    fn allocate_from_clean_or_new(
        &self,
        owner: &DeviceOwner,
        state: &mut DescriptorAllocatorState,
        kind: PoolKind,
        layout: vk::DescriptorSetLayout,
        required: &[vk::DescriptorPoolSize],
    ) -> RhiResult<(usize, vk::DescriptorSet)> {
        let clean_pos = {
            let clean = match kind {
                PoolKind::Transient => &state.clean_transient_pools,
                PoolKind::Persistent => &state.clean_persistent_pools,
            };
            clean
                .iter()
                .position(|&index| pool_supports(&state.pools[index], required))
        };
        if let Some(clean_pos) = clean_pos {
            let index = match kind {
                PoolKind::Transient => state.clean_transient_pools.swap_remove(clean_pos),
                PoolKind::Persistent => state.clean_persistent_pools.swap_remove(clean_pos),
            };
            match self.try_allocate_from(owner, state, index, layout, required) {
                Ok(set) => return Ok((index, set)),
                Err(error) => {
                    match kind {
                        PoolKind::Transient => state.clean_transient_pools.push(index),
                        PoolKind::Persistent => state.clean_persistent_pools.push(index),
                    }
                    return Err(resource_error("failed to allocate a Vulkan descriptor set", error));
                }
            }
        }
        let index = self.create_pool(owner, state, kind, required)?;
        match self.try_allocate_from(owner, state, index, layout, required) {
            Ok(set) => Ok((index, set)),
            Err(error) => {
                self.destroy_pool_slot(owner, state, index);
                Err(resource_error("failed to allocate a Vulkan descriptor set", error))
            }
        }
    }

    fn wrap_allocation(
        self: &Arc<Self>,
        owner: &Arc<DeviceOwner>,
        pool_index: usize,
        set: vk::DescriptorSet,
        #[cfg(debug_assertions)] transient_id: Option<u64>,
    ) -> DescriptorAllocation {
        DescriptorAllocation {
            set,
            pool_index,
            #[cfg(debug_assertions)]
            transient_id,
            allocator: Arc::clone(self),
            owner: Arc::clone(owner),
        }
    }

    pub fn advance_frame(&self, owner: &DeviceOwner) {
        let mut state = lock(&self.state);
        self.advance_ring_slot(owner, &mut state);
    }

    fn advance_ring_slot(&self, owner: &DeviceOwner, state: &mut DescriptorAllocatorState) {
        state.ring_cursor = (state.ring_cursor + 1) % DESCRIPTOR_RING_FRAMES;
        let cursor = state.ring_cursor;
        if let Some(index) = state.ring[cursor] {
            let live_sets = state.pools[index].as_ref().map_or(0, |pool| pool.live_sets);
            if live_sets == 0 {
                let needs_reset = state.pools[index]
                    .as_ref()
                    .is_some_and(|pool| pool.allocated_since_reset);
                if needs_reset && !self.reset_pool(owner, state, index) {
                    self.destroy_pool_slot(owner, state, index);
                    state.ring[cursor] = state.clean_transient_pools.pop();
                }
            } else {
                state.ring[cursor] = state.clean_transient_pools.pop();
            }
        } else {
            state.ring[cursor] = state.clean_transient_pools.pop();
        }
    }

    #[cfg(debug_assertions)]
    pub(super) fn note_submitted_submission(&self, submitter: ThreadId) {
        let mut state = lock(&self.state);
        let counter = state.submitted_submissions.entry(submitter).or_insert(0);
        *counter = counter.saturating_add(1);
    }

    #[cfg(debug_assertions)]
    pub(super) fn note_completed_submission(&self, submitter: ThreadId) {
        let mut state = lock(&self.state);
        let counter = state.completed_submissions.entry(submitter).or_insert(0);
        *counter = counter.saturating_add(1);
    }

    #[cfg(debug_assertions)]
    pub(super) fn check_stale_transients(&self) {
        let thread = std::thread::current().id();
        let stale = lock(&self.state).find_stale_transient(thread);
        if let Some(stale) = stale {
            panic_stale_transient(stale);
        }
    }

    pub fn shutdown(&self, owner: &DeviceOwner) {
        let mut state = lock(&self.state);
        state.shutting_down = true;
        state.ring = [None; DESCRIPTOR_RING_FRAMES];
        state.persistent_pools.clear();
        state.clean_transient_pools.clear();
        state.clean_persistent_pools.clear();
        #[cfg(debug_assertions)]
        state.live_transients.clear();
        for index in 0..state.pools.len() {
            let empty = state.pools[index].as_ref().is_some_and(|pool| pool.live_sets == 0);
            if empty {
                self.destroy_pool_slot(owner, &mut state, index);
            }
        }
    }

    fn release(&self, owner: &DeviceOwner, pool_index: usize, #[cfg(debug_assertions)] transient_id: Option<u64>) {
        let mut state = lock(&self.state);
        #[cfg(debug_assertions)]
        if let Some(id) = transient_id {
            state.live_transients.remove(&id);
        }
        let Some(pool) = state.pools.get_mut(pool_index).and_then(Option::as_mut) else {
            return;
        };
        pool.record_release();
        if pool.live_sets > 0 {
            return;
        }
        let kind = pool.kind;
        if state.shutting_down {
            self.destroy_pool_slot(owner, &mut state, pool_index);
            return;
        }
        if kind == PoolKind::Persistent {
            state.persistent_pools.retain(|&index| index != pool_index);
        }
        if !self.reset_pool(owner, &mut state, pool_index) {
            for slot in &mut state.ring {
                if *slot == Some(pool_index) {
                    *slot = None;
                }
            }
            self.destroy_pool_slot(owner, &mut state, pool_index);
            return;
        }
        if kind == PoolKind::Transient && state.ring.contains(&Some(pool_index)) {
            return;
        }
        let clean = match kind {
            PoolKind::Transient => &mut state.clean_transient_pools,
            PoolKind::Persistent => &mut state.clean_persistent_pools,
        };
        if clean.len() < MAX_CLEAN_DESCRIPTOR_POOLS {
            clean.push(pool_index);
        } else {
            self.destroy_pool_slot(owner, &mut state, pool_index);
        }
    }

    fn create_pool(
        &self,
        owner: &DeviceOwner,
        state: &mut DescriptorAllocatorState,
        kind: PoolKind,
        required: &[vk::DescriptorPoolSize],
    ) -> RhiResult<usize> {
        let capacities = shared_pool_sizes(kind, required);
        let create_info = shared_pool_create_info(kind, &capacities);
        // SAFETY: capacities are finite non-zero counts covering required bindings and owner keeps
        // the logical device alive.
        let raw = unsafe { owner.raw().create_descriptor_pool(&create_info, None) }
            .map_err(|error| resource_error("failed to create a Vulkan descriptor pool", error))?;
        let pool = SharedDescriptorPool::new(raw, kind, capacities);
        #[cfg(test)]
        {
            state.pools_created += 1;
        }
        if let Some(slot) = state.pools.iter().position(Option::is_none) {
            state.pools[slot] = Some(pool);
            Ok(slot)
        } else {
            state.pools.push(Some(pool));
            Ok(state.pools.len() - 1)
        }
    }

    fn try_allocate_from(
        &self,
        owner: &DeviceOwner,
        state: &mut DescriptorAllocatorState,
        index: usize,
        layout: vk::DescriptorSetLayout,
        required: &[vk::DescriptorPoolSize],
    ) -> Result<vk::DescriptorSet, vk::Result> {
        let pool = state.pools[index]
            .as_mut()
            .expect("indexed descriptor pool slot is populated");
        if !pool.can_fit(required) {
            return Err(vk::Result::ERROR_OUT_OF_POOL_MEMORY);
        }
        let layouts = [layout];
        let allocate_info = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(pool.raw)
            .set_layouts(&layouts);
        // SAFETY: pool and layout belong to this device; the allocator mutex serializes pool access.
        let set = unsafe { owner.raw().allocate_descriptor_sets(&allocate_info) }?[0];
        pool.record_allocation(required);
        Ok(set)
    }

    fn reset_pool(&self, owner: &DeviceOwner, state: &mut DescriptorAllocatorState, index: usize) -> bool {
        let Some(pool) = state.pools[index].as_mut() else {
            return false;
        };
        // SAFETY: callers reset only when live_sets == 0 and while holding the allocator mutex.
        let ok = unsafe {
            owner
                .raw()
                .reset_descriptor_pool(pool.raw, vk::DescriptorPoolResetFlags::empty())
        }
        .is_ok();
        if ok {
            pool.reset_tracking();
            #[cfg(test)]
            {
                state.pool_resets += 1;
            }
        }
        ok
    }

    fn retire_ring_slot(&self, owner: &DeviceOwner, state: &mut DescriptorAllocatorState, cursor: usize, index: usize) {
        let (live_sets, needs_reset) = state.pools[index]
            .as_ref()
            .map_or((0, false), |pool| (pool.live_sets, pool.allocated_since_reset));
        state.ring[cursor] = None;
        if live_sets > 0 {
            return;
        }
        let clean_ready = !needs_reset || self.reset_pool(owner, state, index);
        if clean_ready && state.clean_transient_pools.len() < MAX_CLEAN_DESCRIPTOR_POOLS {
            state.clean_transient_pools.push(index);
        } else {
            self.destroy_pool_slot(owner, state, index);
        }
    }

    fn destroy_pool_slot(&self, owner: &DeviceOwner, state: &mut DescriptorAllocatorState, index: usize) {
        if let Some(pool) = state.pools[index].take() {
            // SAFETY: callers destroy a pool only with live_sets == 0 or after failed allocation.
            unsafe { owner.raw().destroy_descriptor_pool(pool.raw, None) };
        }
    }

    #[cfg(test)]
    pub fn pools_created(&self) -> usize {
        lock(&self.state).pools_created
    }

    #[cfg(test)]
    pub fn pool_resets(&self) -> usize {
        lock(&self.state).pool_resets
    }

    #[cfg(test)]
    pub fn live_pools(&self) -> usize {
        lock(&self.state).pools.iter().filter(|slot| slot.is_some()).count()
    }

    #[cfg(test)]
    pub fn live_persistent_pools(&self) -> usize {
        lock(&self.state)
            .pools
            .iter()
            .flatten()
            .filter(|pool| pool.kind == PoolKind::Persistent)
            .count()
    }

    #[cfg(test)]
    pub fn live_transient_pools(&self) -> usize {
        lock(&self.state)
            .pools
            .iter()
            .flatten()
            .filter(|pool| pool.kind == PoolKind::Transient)
            .count()
    }
}

#[cfg(debug_assertions)]
fn panic_stale_transient(stale: StaleTransient) -> ! {
    let name = stale.label.as_deref().unwrap_or("<unlabeled>");
    panic!(
        "transient bind group {name:?} is still alive after {} completed submissions (limit {MAX_TRANSIENT_AGE}); \
         mark it BindGroupLifetime::Persistent if it is kept across frames",
        stale.age
    );
}

fn shared_pool_create_info(kind: PoolKind, capacities: &[vk::DescriptorPoolSize]) -> vk::DescriptorPoolCreateInfo<'_> {
    vk::DescriptorPoolCreateInfo::default()
        .flags(vk::DescriptorPoolCreateFlags::empty())
        .max_sets(kind.max_sets())
        .pool_sizes(capacities)
}

fn shared_pool_sizes(kind: PoolKind, required: &[vk::DescriptorPoolSize]) -> Vec<vk::DescriptorPoolSize> {
    let mut sizes: Vec<vk::DescriptorPoolSize> = kind
        .base_capacities()
        .iter()
        .map(|&(ty, descriptor_count)| vk::DescriptorPoolSize { ty, descriptor_count })
        .collect();
    for req in required {
        if let Some(existing) = sizes.iter_mut().find(|size| size.ty == req.ty) {
            existing.descriptor_count = existing.descriptor_count.max(req.descriptor_count);
        } else {
            sizes.push(*req);
        }
    }
    sizes.sort_unstable_by_key(|size| size.ty.as_raw());
    sizes
}

fn pool_supports(pool: &Option<SharedDescriptorPool>, required: &[vk::DescriptorPoolSize]) -> bool {
    let Some(pool) = pool.as_ref() else {
        return false;
    };
    required.iter().all(|req| {
        pool.capacities
            .iter()
            .any(|cap| cap.ty == req.ty && cap.descriptor_count >= req.descriptor_count)
    })
}

fn pool_can_fit(pool: &Option<SharedDescriptorPool>, required: &[vk::DescriptorPoolSize]) -> bool {
    pool.as_ref().is_some_and(|pool| pool.can_fit(required))
}

fn pool_has_remaining_sets(pool: &Option<SharedDescriptorPool>) -> bool {
    pool.as_ref().is_some_and(SharedDescriptorPool::has_remaining_sets)
}

fn is_pool_exhausted(error: vk::Result) -> bool {
    matches!(
        error,
        vk::Result::ERROR_OUT_OF_POOL_MEMORY | vk::Result::ERROR_FRAGMENTED_POOL
    )
}

#[cfg(test)]
#[path = "../tests/vulkan/descriptor_pools/mod.rs"]
mod tests;
