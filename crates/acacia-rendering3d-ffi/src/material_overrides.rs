//! The exports over a renderer entity's `MaterialOverrides`. Each runs the
//! checks its Rust script twin runs, against the renderer, material and set
//! the script sees: what it wrote earlier in the same dispatch included.

use acacia_core::engine::asset_id_from_bytes;
use acacia_core::{Entity, TextureRef};
use acacia_ecs::World;
use acacia_ffi_abi::{ArgError, In, Out, copy_exact, out_slice, slice};
use acacia_render::material::MaterialPropertyKind;
use acacia_render3d::engine::{
    MaterialBindingLayouts, MaterialOverrideValue, MaterialOverrideWrite, PropertyCheck, apply_clear, apply_clear_all,
    apply_set, check_set_texture, check_set_uniform, material_property_key_from_bits, override_value, property_check,
    renderer_material,
};
use acacia_render3d::{
    BillboardRenderer, Decal, MaterialId, MaterialOverrideError, MaterialOverrides, MaterialPropertyKey, MeshRenderer,
};
use acacia_scripting_core::conversions::texture_ref;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{observed_overlay_value, with_alive_entity, write_overlaid_or_enqueue};
use acacia_scripting_core::script_commands::{is_deferred, overlay_observe_value};
use acacia_scripting_core::types::FfiTextureRef;
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use acacia_scripting_ffi::domain_commands::push_domain_command;

use crate::commands::Render3dCommand;
use crate::overlays::{PendingBillboardRenderer, PendingDecal, PendingMeshRenderer};

mod project;
pub use project::{acacia_project_material_get_texture, acacia_project_material_get_uniform};

const OVERLAY_KEY: &str = "acacia.materialoverrides";
const MISSING: &str = "the renderer has no MaterialOverrides: the app installs no 3D renderer";

/// Record `error` and give the status a script gets for it.
fn refuse(error: MaterialOverrideError) -> StatusCode {
    set_last_error(&error.to_string());
    match error {
        MaterialOverrideError::MissingRenderer => StatusCode::ComponentNotFound,
        MaterialOverrideError::MissingMaterialLayouts => StatusCode::InternalError,
        _ => StatusCode::InvalidArgument,
    }
}

/// The material of the one renderer `entity` carries, as the script sees it.
fn observed_material(world: &World, entity: Entity) -> Result<MaterialId, StatusCode> {
    let mesh = observed_overlay_value::<PendingMeshRenderer>(entity, "acacia.mesh_renderer")
        .and_then(|pending| pending.material)
        .map(|material| MeshRenderer::default().with_material(MaterialId(asset_id_from_bytes(material))));
    let billboard = observed_overlay_value::<PendingBillboardRenderer>(entity, "acacia.billboard_renderer")
        .map(|pending| BillboardRenderer::default().with_material(MaterialId(asset_id_from_bytes(pending.material))));
    let decal = observed_overlay_value::<PendingDecal>(entity, "acacia.decal")
        .map(|pending| Decal::default().with_material(asset_id_from_bytes(pending.material)));
    renderer_material(
        mesh.as_ref().or(world.get_component::<MeshRenderer>(entity).as_deref()),
        billboard
            .as_ref()
            .or(world.get_component::<BillboardRenderer>(entity).as_deref()),
        decal.as_ref().or(world.get_component::<Decal>(entity).as_deref()),
    )
    .map_err(refuse)
}

/// Check the key `bits` as a property of `kind` of the material `entity`
/// draws.
fn observed_property(
    world: &World,
    entity: Entity,
    bits: u64,
    kind: MaterialPropertyKind,
) -> Result<PropertyCheck, StatusCode> {
    let material = observed_material(world, entity)?;
    let layouts = world
        .get_resource::<MaterialBindingLayouts>()
        .ok_or_else(|| refuse(MaterialOverrideError::MissingMaterialLayouts))?;
    property_check(&layouts, material, material_property_key_from_bits(bits), kind).map_err(refuse)
}

/// Run `read` on the set `entity` carries as the script sees it. A renderer
/// added earlier in the dispatch has none in the world yet, and starts with an
/// empty one.
fn read_overrides<T>(world: &World, entity: Entity, read: impl FnOnce(&MaterialOverrides) -> T) -> T {
    let observe = |pending: Option<&MaterialOverrides>| match pending {
        Some(pending) => read(pending),
        None => match world.get_component::<MaterialOverrides>(entity) {
            Some(set) => read(&set),
            None => read(&MaterialOverrides::default()),
        },
    };
    if is_deferred() {
        overlay_observe_value(entity, OVERLAY_KEY, observe)
    } else {
        observe(None)
    }
}

/// The override of `kind` the script set for the key `bits`, if any.
fn observed_value(
    world: &World,
    entity: Entity,
    bits: u64,
    kind: MaterialPropertyKind,
) -> Result<Option<MaterialOverrideValue>, StatusCode> {
    let property = observed_property(world, entity, bits, kind)?;
    read_overrides(world, entity, |overrides| {
        override_value(overrides, property, material_property_key_from_bits(bits), kind)
    })
    .map_err(refuse)
}

/// One checked change of an entity's `MaterialOverrides`.
#[derive(Clone, Copy, Debug)]
pub enum MaterialOverrideEdit {
    Set(MaterialOverrideWrite),
    Clear(MaterialPropertyKey),
    ClearAll,
}

impl MaterialOverrideEdit {
    pub(crate) fn apply(self, overrides: &mut MaterialOverrides) {
        match self {
            Self::Set(write) => apply_set(overrides, write),
            Self::Clear(key) => apply_clear(overrides, key),
            Self::ClearAll => apply_clear_all(overrides),
        }
    }
}

/// Check one change against the set `entity` carries as the script sees it,
/// then make it. A dispatch defers it to the queue the renderer writes go
/// to, so it lands after the renderer it was set on.
fn edit_set(
    entity: FfiEntity,
    check: impl FnOnce(&World, Entity, &MaterialOverrides) -> Result<MaterialOverrideEdit, StatusCode>,
) -> StatusCode {
    let checked = with_alive_entity(Entity::from(entity), |world, entity| {
        let mut pending = read_overrides(world, entity, MaterialOverrides::clone);
        let edit = check(world, entity, &pending)?;
        edit.apply(&mut pending);
        Ok((edit, pending))
    });
    let (edit, pending) = match checked {
        Ok(checked) => checked,
        Err(status) => return status,
    };
    write_overlaid_or_enqueue(
        entity,
        OVERLAY_KEY,
        pending,
        |entity| push_domain_command(Render3dCommand::EditMaterialOverrides { entity, edit }),
        |world, entity| {
            let Some(mut overrides) = world.get_component_mut::<MaterialOverrides>(entity) else {
                set_last_error(MISSING);
                return StatusCode::ComponentNotFound;
            };
            edit.apply(&mut overrides);
            StatusCode::Ok
        },
    )
}

/// The kind byte and word count of a uniform call.
fn uniform_kind(kind: u8, word_count: usize) -> Result<MaterialPropertyKind, StatusCode> {
    let Some((kind, expected)) =
        MaterialPropertyKind::from_u8(kind).and_then(|kind| Some((kind, kind.uniform_word_count()?)))
    else {
        set_last_error("kind: not a uniform material property kind");
        return Err(StatusCode::InvalidArgument);
    };
    if word_count != expected {
        set_last_error("word_count: not the word count of the property kind");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(kind)
}

/// # Safety
///
/// `words` points to `word_count` readable `u32` values, or `word_count` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_material_overrides_set_uniform(
    entity: FfiEntity,
    key: u64,
    kind: u8,
    words: *const u32,
    word_count: usize,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let kind = match uniform_kind(kind, word_count) {
            Ok(kind) => kind,
            Err(status) => return status,
        };
        // SAFETY: the caller passes `words` as `word_count` readable u32 values.
        let words = match unsafe { slice(words, word_count) } {
            Ok(words) => words,
            Err(err) => return report("words", err),
        };
        if kind == MaterialPropertyKind::Bool && words[0] > 1 {
            set_last_error("words: a bool is 0 or 1");
            return StatusCode::InvalidArgument;
        }
        let mut packed = [0; 4];
        packed[..words.len()].copy_from_slice(words);

        edit_set(entity, |world, entity, current| {
            let property = observed_property(world, entity, key, kind)?;
            check_set_uniform(current, property, material_property_key_from_bits(key), kind, packed)
                .map(MaterialOverrideEdit::Set)
                .map_err(refuse)
        })
    })
}

/// `out_present` is 1 and the value is written when an override is set, and 0
/// when the material's own value is drawn.
///
/// # Safety
///
/// `out_words` points to `word_count` writable `u32` slots, or `word_count` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_material_overrides_get_uniform(
    entity: FfiEntity,
    key: u64,
    kind: u8,
    out_words: *mut u32,
    word_count: usize,
    out_present: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let kind = match uniform_kind(kind, word_count) {
            Ok(kind) => kind,
            Err(status) => return status,
        };
        // SAFETY: the caller passes `out_words` as `word_count` writable u32 slots.
        let out_words = match unsafe { out_slice(out_words, word_count) } {
            Ok(out) => out,
            Err(err) => return report("out_words", err),
        };
        if out_present.is_null() {
            return report("out_present", ArgError::Null { len: None });
        }
        let value = with_alive_entity(Entity::from(entity), |world, entity| {
            observed_value(world, entity, key, kind)
        });
        match value {
            Ok(Some(MaterialOverrideValue::Uniform { words, .. })) => {
                let _ = copy_exact(out_words, &words[..word_count]);
                out_present.write(1);
            }
            Ok(_) => {
                out_present.write(0);
            }
            Err(status) => return status,
        }
        StatusCode::Ok
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_material_overrides_set_texture(
    entity: FfiEntity,
    key: u64,
    texture: In<'_, FfiTextureRef>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let texture: TextureRef = match texture_ref("texture", texture) {
            Ok(texture) => texture,
            Err(status) => return status,
        };
        edit_set(entity, |world, entity, current| {
            let property = observed_property(world, entity, key, MaterialPropertyKind::Texture)?;
            check_set_texture(current, property, material_property_key_from_bits(key), texture)
                .map(MaterialOverrideEdit::Set)
                .map_err(refuse)
        })
    })
}

/// `out_present` is 1 when an override is set. It is 0, and `out_texture`
/// the empty reference, when the material's own texture is drawn.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_material_overrides_get_texture(
    entity: FfiEntity,
    key: u64,
    out_texture: Out<'_, FfiTextureRef>,
    out_present: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        for (name, null) in [
            ("out_texture", out_texture.is_null()),
            ("out_present", out_present.is_null()),
        ] {
            if null {
                return report(name, ArgError::Null { len: None });
            }
        }
        let value = with_alive_entity(Entity::from(entity), |world, entity| {
            observed_value(world, entity, key, MaterialPropertyKind::Texture)
        });
        let texture = match value {
            Ok(Some(MaterialOverrideValue::Texture(texture))) => Some(texture),
            Ok(_) => None,
            Err(status) => return status,
        };
        out_present.write(u8::from(texture.is_some()));
        out_texture.write(FfiTextureRef::from(texture.unwrap_or_default()));
        StatusCode::Ok
    })
}

/// Clearing a key that is not set does nothing.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_material_overrides_clear(entity: FfiEntity, key: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear(
            entity,
            MaterialOverrideEdit::Clear(material_property_key_from_bits(key)),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_material_overrides_clear_all(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| clear(entity, MaterialOverrideEdit::ClearAll))
}

/// Make the clearing `edit` to the set of `entity`, which needs a renderer.
fn clear(entity: FfiEntity, edit: MaterialOverrideEdit) -> StatusCode {
    edit_set(entity, |world, entity, _| {
        observed_material(world, entity)?;
        Ok(edit)
    })
}

#[cfg(test)]
#[path = "tests/material_overrides/mod.rs"]
mod tests;
