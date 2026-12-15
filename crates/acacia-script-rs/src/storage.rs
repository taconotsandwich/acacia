//! Script instances live in typed ECS columns identified by dynamic component ids.

use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::alloc::{Layout, LayoutError};

use acacia_ecs::{ComponentTypeId, World};
use acacia_script_fields::native_script_fields::{
    NativeScriptFieldReader, NativeScriptFieldReaders, NativeScriptReadError,
};

use crate::ScriptTypeId;
use crate::mask::Callback;
use crate::registry::NativeScriptRegistry;
use crate::registry::records::{CallbackThunk, RegisterColumnFn};
use crate::transitions::ColumnTransitions;

/// Why [`register_script_components`] could not register a script's column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptStorageError {
    /// A script's recorded `size`/`align` do not form a valid [`Layout`]. The
    /// derive macro sources these from `size_of`/`align_of`, so this only fires
    /// for a corrupt or hostile manifest that slipped past registration.
    InvalidLayout {
        /// The offending script's name.
        script: String,
        /// The recorded element size.
        size: usize,
        /// The recorded element alignment.
        align: usize,
    },
}

impl core::fmt::Display for ScriptStorageError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidLayout { script, size, align } => write!(
                f,
                "script `{script}` has an invalid blob layout (size={size}, align={align})"
            ),
        }
    }
}

impl core::error::Error for ScriptStorageError {}

pub fn register_script_components(
    world: &mut World,
    registry: &mut NativeScriptRegistry,
) -> Result<usize, ScriptStorageError> {
    // Stage the work while borrowing `registry` immutably (validating layouts up
    // front), then mint ids and mutate both world and registry with the borrow
    // released. This also keeps the whole pass all-or-nothing on a bad layout.
    let mut pending: Vec<Pending> = Vec::new();
    for entry in registry.iter() {
        if entry.component_type_id().is_some() {
            continue;
        }
        Layout::from_size_align(entry.size(), entry.align()).map_err(|_: LayoutError| {
            ScriptStorageError::InvalidLayout {
                script: entry.name().as_str().to_owned(),
                size: entry.size(),
                align: entry.align(),
            }
        })?;
        pending.push(Pending {
            script: entry.type_id(),
            name: entry.name().as_str().to_owned(),
            register_column: entry.register_column(),
            on_enable: entry.callback(Callback::OnEnable),
            on_disable: entry.callback(Callback::OnDisable),
            field_access: entry.field_access(),
            has_fields: !entry.fields().is_empty(),
            former_names: entry
                .fields()
                .iter()
                .filter(|field| !field.former_names.is_empty())
                .map(|field| {
                    let former = field.former_names.iter().map(|&name| name.to_owned());
                    (field.name.clone(), former.collect())
                })
                .collect(),
        });
    }

    let registered = pending.len();
    crate::behavior::Behaviors::register(world);
    for item in pending {
        // The host owns id issuance; plugin code never runs the id statics.
        let id = ComponentTypeId::next_dynamic();

        // `register_by_id` needs a `&'static str`. The registered set of script
        // types is bounded and lives for the process, so leaking each name once
        // is the honest way to satisfy that (no per-frame allocation).
        let name: &'static str = Box::leak(item.name.into_boxed_str());

        (item.register_column)(world, id, name);
        crate::behavior::lifecycle::install_owner(world, id);
        crate::transitions::register_column(
            world,
            id,
            ColumnTransitions {
                name,
                on_enable: item.on_enable,
                on_disable: item.on_disable,
            },
        );

        // The id was just minted for a type we read out of this very registry,
        // so the assignment cannot miss.
        registry
            .assign_component_type_id(item.script, id)
            .expect("script type was iterated from this registry");
        if world.get_resource::<NativeScriptFieldReaders>().is_none() {
            world.insert_resource(NativeScriptFieldReaders::default());
        }
        world.resource_mut::<NativeScriptFieldReaders>().0.insert(
            id,
            NativeScriptFieldReader {
                name: name.to_owned(),
                former_names: item.former_names,
                capture: Arc::new(move |world, entity, component| match item.field_access {
                    Some(access) => (access.capture)(world, entity, component).map_err(|error| {
                        NativeScriptReadError::CaptureFailed(format!("native field capture failed: {error:?}"))
                    }),
                    None if !item.has_fields => Ok(Vec::new()),
                    None => Err(NativeScriptReadError::MissingCapture),
                }),
            },
        );
    }

    Ok(registered)
}

/// One staged registration: everything needed to register a column, captured
/// while the registry borrow is still live.
struct Pending {
    script: ScriptTypeId,
    name: String,
    register_column: RegisterColumnFn,
    on_enable: Option<CallbackThunk>,
    on_disable: Option<CallbackThunk>,
    field_access: Option<crate::ScriptFieldAccess>,
    has_fields: bool,
    former_names: Vec<(String, Vec<String>)>,
}

#[cfg(test)]
#[path = "tests/storage/mod.rs"]
mod tests;
