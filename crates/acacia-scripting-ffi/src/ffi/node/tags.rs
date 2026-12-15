use std::mem::MaybeUninit;

use acacia_ecs::{ActivityPolicyKind, TagMatch, TagQuery, TagQueryMode, TagRegistry, Tags, World};
use acacia_scripting_core::abi::{copy_exact, out_slice, query_out_slice, slice, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::report;
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, StatusCode};

fn invalid(message: impl AsRef<str>) -> StatusCode {
    set_last_error(message.as_ref());
    StatusCode::InvalidArgument
}

fn target(world: &World, entity: acacia_core::Entity) -> Result<(), StatusCode> {
    if !world.is_alive(entity) {
        set_last_error("node is not alive");
        return Err(StatusCode::EntityDead);
    }
    if !acacia_node::is_node_entity(world, entity) {
        return Err(invalid("entity is not a node"));
    }
    Ok(())
}

fn parse_query(world: &World, names: &str, mode: u8, matching: u8) -> Result<TagQuery, StatusCode> {
    let mode = match mode {
        0 => TagQueryMode::Any,
        1 => TagQueryMode::All,
        2 => TagQueryMode::None,
        _ => return Err(invalid("invalid tag query mode")),
    };
    let matching = match matching {
        0 => TagMatch::Exact,
        1 => TagMatch::Descendants,
        _ => return Err(invalid("invalid tag matching mode")),
    };
    let registry = world
        .get_resource::<TagRegistry>()
        .ok_or_else(|| invalid("tag registry is not installed"))?;
    let names = if names.is_empty() {
        Vec::new()
    } else {
        names.split('\n').collect()
    };
    TagQuery::from_names(&registry, names, mode, matching).map_err(|error| invalid(error.to_string()))
}

pub(super) fn policy(value: u8) -> Result<ActivityPolicyKind, StatusCode> {
    match value {
        0 => Ok(ActivityPolicyKind::Active),
        1 => Ok(ActivityPolicyKind::IncludeInactive),
        _ => Err(invalid("invalid activity policy")),
    }
}

fn missing_world() -> StatusCode {
    set_last_error("no world pointer set");
    StatusCode::InternalError
}

fn change_tags(world: &mut World, entity: acacia_core::Entity, changes: Tags, operation: u8) {
    let mut tags = world
        .get_component::<Tags>(entity)
        .map(|tags| tags.clone())
        .unwrap_or_default();
    match operation {
        0 => tags = changes,
        1 => {
            for tag in changes.iter() {
                tags.insert(tag);
            }
        }
        2 => {
            for tag in changes.iter() {
                tags.remove(tag);
            }
        }
        _ => unreachable!(),
    }
    Tags::register(world);
    if world.get_component::<Tags>(entity).as_deref() != Some(&tags) {
        world.add_component(entity, tags);
    }
}

/// Replace, add, or remove registered tags. Names are separated by newlines.
/// # Safety
/// `ptr` points to `len` readable bytes, or `len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_node_tags_change(
    entity: FfiEntity,
    ptr: *const u8,
    len: i32,
    operation: u8,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if operation > 2 {
            return invalid("invalid tag change operation");
        }
        // SAFETY: C# passes `ptr` as `len` readable bytes.
        let names = match unsafe { utf8(ptr, len) } {
            Ok(names) => names,
            Err(err) => return report("ptr", err),
        };
        write_world(|world| {
            let entity = entity.into();
            let pending = script_commands::is_deferred() && script_commands::is_pending_node_root(world, entity);
            if !pending && let Err(error) = target(world, entity) {
                return error;
            }
            let query = match parse_query(world, names, 1, 0) {
                Ok(query) => query,
                Err(error) => return error,
            };
            if pending {
                script_commands::push_world_command(move |world| {
                    if acacia_node::is_node_entity(world, entity) {
                        change_tags(world, entity, query.tags, operation);
                    }
                });
            } else {
                change_tags(world, entity, query.tags, operation);
            }
            StatusCode::Ok
        })
        .unwrap_or_else(missing_world)
    })
}

/// Read canonical tag names separated by newlines. i32::MIN indicates an error.
/// # Safety
/// `out` points to `capacity` writable bytes, or is null for a sizing request.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_node_tags_get(entity: FfiEntity, out: *mut u8, capacity: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `out` as `capacity` writable bytes, or null to query the length.
        let out = match unsafe { query_out_slice(out, capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("out", err);
                return i32::MIN;
            }
        };
        read_world(|world| {
            let entity = entity.into();
            if target(world, entity).is_err() {
                return i32::MIN;
            }
            let Some(registry) = world.get_resource::<TagRegistry>() else {
                invalid("tag registry is not installed");
                return i32::MIN;
            };
            let tags = world.get_component::<Tags>(entity);
            let names = tags
                .as_deref()
                .unwrap_or(&Tags::default())
                .iter()
                .map(|tag| registry.name(tag).ok_or_else(|| invalid("unregistered tag ID")))
                .collect::<Result<Vec<_>, _>>();
            let Ok(names) = names else {
                return i32::MIN;
            };
            let encoded = names.join("\n");
            let Ok(len) = i32::try_from(encoded.len()) else {
                invalid("tag output is too large");
                return i32::MIN;
            };
            if copy_exact(out, encoded.as_bytes()).is_complete() {
                len
            } else {
                -len
            }
        })
        .unwrap_or_else(|| {
            missing_world();
            i32::MIN
        })
    })
}

/// Evaluate an explicit exact/descendant Any/All/None query; -1 indicates an error.
/// # Safety
/// `ptr` points to `len` readable bytes, or `len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_node_tags_match(
    entity: FfiEntity,
    ptr: *const u8,
    len: i32,
    mode: u8,
    matching: u8,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `ptr` as `len` readable bytes.
        let names = match unsafe { utf8(ptr, len) } {
            Ok(names) => names,
            Err(err) => {
                report("ptr", err);
                return -1;
            }
        };
        read_world(|world| {
            let entity = entity.into();
            if target(world, entity).is_err() {
                return -1;
            }
            let query = match parse_query(world, names, mode, matching) {
                Ok(query) => query,
                Err(_) => return -1,
            };
            let registry = world.resource::<TagRegistry>();
            let tags = world.get_component::<Tags>(entity);
            i32::from(query.matches(tags.as_deref().unwrap_or(&Tags::default()), &registry))
        })
        .unwrap_or_else(|| {
            missing_world();
            -1
        })
    })
}

fn scan(
    world: &World,
    queries: &[TagQuery],
    activity: ActivityPolicyKind,
    stride: usize,
    out: &mut [MaybeUninit<FfiEntity>],
    counts: &mut [i32],
) {
    let registry = world.resource::<TagRegistry>();
    let active_only = activity == ActivityPolicyKind::Active;
    for entity in world.entities() {
        if active_only && !world.is_active_in_hierarchy(entity) {
            continue;
        }
        if !acacia_node::is_node_entity(world, entity) {
            continue;
        }
        let tags = world.get_component::<Tags>(entity);
        for (index, query) in queries.iter().enumerate() {
            if !query.matches(tags.as_deref().unwrap_or(&Tags::default()), &registry) {
                continue;
            }
            let count = counts[index] as usize;
            if count < stride {
                out[index * stride + count].write(entity.into());
            }
            counts[index] = counts[index].saturating_add(1);
        }
    }
}

/// Search nodes with an explicit tag query and activity policy; -1 indicates an error.
/// # Safety
/// `ptr` points to `len` readable bytes, or `len` is 0. `out` points to
/// `capacity` writable entity slots, or is null to count matches only.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_node_find_tags(
    ptr: *const u8,
    len: i32,
    mode: u8,
    matching: u8,
    activity: u8,
    out: *mut FfiEntity,
    capacity: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `out` as `capacity` writable entity slots, or null to count matches.
        let out = match unsafe { query_out_slice(out, capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("out", err);
                return -1;
            }
        };
        let activity = match policy(activity) {
            Ok(value) => value,
            Err(_) => return -1,
        };
        // SAFETY: C# passes `ptr` as `len` readable bytes.
        let names = match unsafe { utf8(ptr, len) } {
            Ok(names) => names,
            Err(err) => {
                report("ptr", err);
                return -1;
            }
        };
        read_world(|world| {
            let query = match parse_query(world, names, mode, matching) {
                Ok(query) => query,
                Err(_) => return -1,
            };
            let mut counts = [0];
            scan(world, &[query], activity, out.len(), out, &mut counts);
            counts[0]
        })
        .unwrap_or_else(|| {
            missing_world();
            -1
        })
    })
}

/// Evaluate several tag queries in one node scan, using fixed-stride output slots.
/// # Safety
/// `bytes` points to `len` readable bytes, or `len` is 0. `offsets` and
/// `lengths` point to `count` readable values and `counts` to `count` writable
/// slots. `out` points to `count * stride` writable entity slots, or that
/// product is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_node_find_tags_batch(
    bytes: *const u8,
    len: i32,
    offsets: *const i32,
    lengths: *const i32,
    mode: u8,
    matching: u8,
    activity: u8,
    out: *mut FfiEntity,
    counts: *mut i32,
    stride: i32,
    count: usize,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if count == 0 {
            return StatusCode::Ok;
        }
        if stride < 0 {
            return invalid("invalid tag batch input");
        }
        let Some(output_len) = count.checked_mul(stride as usize) else {
            return invalid("tag batch output overflow");
        };
        // SAFETY: C# passes `bytes` as `len` readable bytes.
        let encoded = match unsafe { utf8(bytes, len) } {
            Ok(encoded) => encoded,
            Err(err) => return report("bytes", err),
        };
        // SAFETY: C# passes `offsets` as `count` readable span offsets.
        let offsets = match unsafe { slice(offsets, count) } {
            Ok(offsets) => offsets,
            Err(err) => return report("offsets", err),
        };
        // SAFETY: C# passes `lengths` as `count` readable span lengths.
        let lengths = match unsafe { slice(lengths, count) } {
            Ok(lengths) => lengths,
            Err(err) => return report("lengths", err),
        };
        // SAFETY: C# passes `out` as `count * stride` writable entity slots.
        let out = match unsafe { out_slice(out, output_len) } {
            Ok(out) => out,
            Err(err) => return report("out", err),
        };
        // SAFETY: C# passes `counts` as `count` writable match counts.
        let counts = match unsafe { out_slice(counts, count) } {
            Ok(counts) => counts,
            Err(err) => return report("counts", err),
        };
        let activity = match policy(activity) {
            Ok(value) => value,
            Err(error) => return error,
        };
        let mut names = Vec::with_capacity(count);
        for (&offset, &length) in offsets.iter().zip(lengths) {
            if offset < 0 || length < 0 {
                return invalid("negative tag batch span");
            }
            let Some(end) = (offset as usize).checked_add(length as usize) else {
                return invalid("tag batch span overflow");
            };
            let Some(name) = encoded.get(offset as usize..end) else {
                return invalid("invalid tag batch span");
            };
            names.push(name);
        }
        read_world(|world| {
            let queries = names
                .iter()
                .map(|name| parse_query(world, name, mode, matching))
                .collect::<Result<Vec<_>, _>>();
            let queries = match queries {
                Ok(queries) => queries,
                Err(error) => return error,
            };
            let mut totals = vec![0; count];
            scan(world, &queries, activity, stride as usize, out, &mut totals);
            counts.write_copy_of_slice(&totals);
            StatusCode::Ok
        })
        .unwrap_or_else(missing_world)
    })
}
