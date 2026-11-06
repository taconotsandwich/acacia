use super::read_utf8;
use acacia_ecs::{ActivityPolicyKind, TagMatch, TagQuery, TagQueryMode, TagRegistry, Tags, World};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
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
    TagQuery::from_names(&registry, names, mode, matching).map_err(invalid)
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
/// The UTF-8 input must be readable for `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_node_tags_change(
    entity: FfiEntity,
    ptr: *const u8,
    len: i32,
    operation: u8,
) -> StatusCode {
    if operation > 2 {
        return invalid("invalid tag change operation");
    }
    let names = match unsafe { read_utf8(ptr, len, "tags") } {
        Ok(value) => value,
        Err(error) => return error,
    };
    write_world(|world| {
        let entity = entity.into();
        let pending =
            script_commands::is_deferred() && script_commands::is_pending_node_root(world, entity);
        if !pending {
            if let Err(error) = target(world, entity) {
                return error;
            }
        }
        let query = match parse_query(world, &names, 1, 0) {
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
}

/// Read canonical tag names separated by newlines. i32::MIN indicates an error.
/// # Safety
/// `out` must be writable for `capacity` bytes, or null for a sizing request.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_node_tags_get(
    entity: FfiEntity,
    out: *mut u8,
    capacity: i32,
) -> i32 {
    if capacity < 0 {
        invalid("invalid tag buffer length");
        return i32::MIN;
    }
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
            .map(|tag| {
                registry
                    .name(tag)
                    .ok_or_else(|| invalid("unregistered tag ID"))
            })
            .collect::<Result<Vec<_>, _>>();
        let Ok(names) = names else {
            return i32::MIN;
        };
        let encoded = names.join("\n");
        let Ok(len) = i32::try_from(encoded.len()) else {
            invalid("tag output is too large");
            return i32::MIN;
        };
        if out.is_null() || capacity < len {
            return -len;
        }
        if len > 0 {
            unsafe {
                std::ptr::copy_nonoverlapping(encoded.as_ptr(), out, len as usize);
            }
        }
        len
    })
    .unwrap_or_else(|| {
        missing_world();
        i32::MIN
    })
}

/// Evaluate an explicit exact/descendant Any/All/None query; -1 indicates an error.
/// # Safety
/// The UTF-8 input must be readable for `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_node_tags_match(
    entity: FfiEntity,
    ptr: *const u8,
    len: i32,
    mode: u8,
    matching: u8,
) -> i32 {
    let names = match unsafe { read_utf8(ptr, len, "tags") } {
        Ok(value) => value,
        Err(_) => return -1,
    };
    read_world(|world| {
        let entity = entity.into();
        if target(world, entity).is_err() {
            return -1;
        }
        let query = match parse_query(world, &names, mode, matching) {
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
}

fn scan(
    world: &World,
    queries: &[TagQuery],
    activity: ActivityPolicyKind,
    stride: usize,
    out: &mut [FfiEntity],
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
                out[index * stride + count] = entity.into();
            }
            counts[index] = counts[index].saturating_add(1);
        }
    }
}

/// Search nodes with an explicit tag query and activity policy; -1 indicates an error.
/// # Safety
/// Input and output pointers must cover their lengths; null output counts matches only.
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
    if capacity < 0 {
        invalid("invalid tag output capacity");
        return -1;
    }
    let activity = match policy(activity) {
        Ok(value) => value,
        Err(_) => return -1,
    };
    let names = match unsafe { read_utf8(ptr, len, "tags") } {
        Ok(value) => value,
        Err(_) => return -1,
    };
    read_world(|world| {
        let query = match parse_query(world, &names, mode, matching) {
            Ok(query) => query,
            Err(_) => return -1,
        };
        let output = if out.is_null() || capacity == 0 {
            &mut []
        } else {
            unsafe { std::slice::from_raw_parts_mut(out, capacity as usize) }
        };
        let mut counts = [0];
        scan(world, &[query], activity, output.len(), output, &mut counts);
        counts[0]
    })
    .unwrap_or_else(|| {
        missing_world();
        -1
    })
}

/// Evaluate several tag queries in one node scan, using fixed-stride output slots.
/// # Safety
/// Input spans must be readable, counts writable for `count`, and output writable for `count * stride`.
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
    if count == 0 {
        return StatusCode::Ok;
    }
    if len < 0 || stride < 0 || offsets.is_null() || lengths.is_null() || counts.is_null() {
        return invalid("invalid tag batch input");
    }
    let Some(output_len) = count
        .checked_mul(stride as usize)
        .filter(|len| *len <= isize::MAX as usize / std::mem::size_of::<FfiEntity>())
    else {
        return invalid("tag batch output overflow");
    };
    if output_len > 0 && out.is_null() {
        return invalid("null tag batch output");
    }
    if count > isize::MAX as usize / std::mem::size_of::<i32>() {
        return invalid("tag batch count overflow");
    }
    let encoded = match unsafe { read_utf8(bytes, len, "tag batch") } {
        Ok(value) => value,
        Err(error) => return error,
    };
    let activity = match policy(activity) {
        Ok(value) => value,
        Err(error) => return error,
    };
    let offsets = unsafe { std::slice::from_raw_parts(offsets, count) };
    let lengths = unsafe { std::slice::from_raw_parts(lengths, count) };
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
        let counts = unsafe { std::slice::from_raw_parts_mut(counts, count) };
        let out = if output_len == 0 {
            &mut []
        } else {
            unsafe { std::slice::from_raw_parts_mut(out, output_len) }
        };
        counts.fill(0);
        scan(world, &queries, activity, stride as usize, out, counts);
        StatusCode::Ok
    })
    .unwrap_or_else(missing_world)
}
