//! The `MaterialOverrides` calls of a Rust script. Each runs the checks and
//! writes the C ABI exports behind its C# twin run, and reaches the world
//! only through the script context. A write lands at once; one made before
//! the renderer's material loads is judged when it loads.
//!
//! A declared script declares `call_read(MaterialOverrides)` to call the
//! getters, and `call_write(MaterialOverrides)` to call the setters and
//! clears too: [`CallAccess`] says what they reach. Every call reads the
//! renderer entity's `MeshRenderer`, `BillboardRenderer` and `Decal`, the
//! [`MaterialBindingLayouts`] and its [`MaterialOverrides`]; a setter or a
//! clear writes the `MaterialOverrides`.

use acacia_core::{Color, Entity, TextureRef, Vector2, Vector3, Vector4};
use acacia_render::material::MaterialPropertyKind;
use acacia_script_host::access::{CallAccess, layout_claim};
use acacia_script_host::ctx::ScriptCtx;
use acacia_script_host::registry::records::{
    CLAIM_AXIS_COMPONENT_READ, CLAIM_AXIS_COMPONENT_WRITE, CLAIM_AXIS_RESOURCE_READ, LayoutClaim,
};

use super::{MaterialOverrideError, MaterialOverrides, MaterialPropertyKey};
use crate::components::{BillboardRenderer, MaterialId, MeshRenderer};
use crate::decal::Decal;
use crate::engine::{self, MaterialBindingLayouts, MaterialOverrideValue, MaterialOverrideWrite, PropertyCheck};

impl CallAccess for MaterialOverrides {
    const READ: &'static [LayoutClaim] = &[
        layout_claim::<MaterialOverrides>("MaterialOverrides", CLAIM_AXIS_COMPONENT_READ),
        layout_claim::<MeshRenderer>("MeshRenderer", CLAIM_AXIS_COMPONENT_READ),
        layout_claim::<BillboardRenderer>("BillboardRenderer", CLAIM_AXIS_COMPONENT_READ),
        layout_claim::<Decal>("Decal", CLAIM_AXIS_COMPONENT_READ),
        layout_claim::<MaterialBindingLayouts>("MaterialBindingLayouts", CLAIM_AXIS_RESOURCE_READ),
    ];
    const WRITE: &'static [LayoutClaim] = &[layout_claim::<MaterialOverrides>(
        "MaterialOverrides",
        CLAIM_AXIS_COMPONENT_WRITE,
    )];
}

fn float_words(values: &[f32]) -> [u32; 4] {
    let mut words = [0; 4];
    for (word, value) in words.iter_mut().zip(values) {
        *word = value.to_bits();
    }
    words
}

fn word_floats<const N: usize>(words: [u32; 4]) -> [f32; N] {
    std::array::from_fn(|index| f32::from_bits(words[index]))
}

impl MaterialOverrides {
    /// Draw `value` for the float property `key` of `renderer`'s material.
    pub fn set_float(
        ctx: &mut ScriptCtx<'_>,
        renderer: Entity,
        key: MaterialPropertyKey,
        value: f32,
    ) -> Result<(), MaterialOverrideError> {
        set_uniform(ctx, renderer, key, MaterialPropertyKind::Float, float_words(&[value]))
    }

    /// Draw `value` for the vec2 property `key` of `renderer`'s material.
    pub fn set_vector2(
        ctx: &mut ScriptCtx<'_>,
        renderer: Entity,
        key: MaterialPropertyKey,
        value: Vector2,
    ) -> Result<(), MaterialOverrideError> {
        set_uniform(
            ctx,
            renderer,
            key,
            MaterialPropertyKind::Vec2,
            float_words(&value.to_array()),
        )
    }

    /// Draw `value` for the vec3 property `key` of `renderer`'s material.
    pub fn set_vector3(
        ctx: &mut ScriptCtx<'_>,
        renderer: Entity,
        key: MaterialPropertyKey,
        value: Vector3,
    ) -> Result<(), MaterialOverrideError> {
        set_uniform(
            ctx,
            renderer,
            key,
            MaterialPropertyKind::Vec3,
            float_words(&value.to_array()),
        )
    }

    /// Draw `value` for the vec4 property `key` of `renderer`'s material. The
    /// shader reads it as it is.
    pub fn set_vector4(
        ctx: &mut ScriptCtx<'_>,
        renderer: Entity,
        key: MaterialPropertyKey,
        value: Vector4,
    ) -> Result<(), MaterialOverrideError> {
        set_uniform(
            ctx,
            renderer,
            key,
            MaterialPropertyKind::Vec4,
            float_words(&value.to_array()),
        )
    }

    /// Draw `value`, in sRGB, for the color property `key` of `renderer`'s
    /// material. The shader reads it as linear light.
    pub fn set_color(
        ctx: &mut ScriptCtx<'_>,
        renderer: Entity,
        key: MaterialPropertyKey,
        value: Color,
    ) -> Result<(), MaterialOverrideError> {
        set_uniform(
            ctx,
            renderer,
            key,
            MaterialPropertyKind::Color,
            float_words(&[value.r(), value.g(), value.b(), value.a()]),
        )
    }

    /// Draw `value` for the int property `key` of `renderer`'s material.
    pub fn set_int(
        ctx: &mut ScriptCtx<'_>,
        renderer: Entity,
        key: MaterialPropertyKey,
        value: i32,
    ) -> Result<(), MaterialOverrideError> {
        set_uniform(ctx, renderer, key, MaterialPropertyKind::Int, [value as u32, 0, 0, 0])
    }

    /// Draw `value` for the uint property `key` of `renderer`'s material.
    pub fn set_uint(
        ctx: &mut ScriptCtx<'_>,
        renderer: Entity,
        key: MaterialPropertyKey,
        value: u32,
    ) -> Result<(), MaterialOverrideError> {
        set_uniform(ctx, renderer, key, MaterialPropertyKind::UInt, [value, 0, 0, 0])
    }

    /// Draw `value` for the bool property `key` of `renderer`'s material.
    pub fn set_bool(
        ctx: &mut ScriptCtx<'_>,
        renderer: Entity,
        key: MaterialPropertyKey,
        value: bool,
    ) -> Result<(), MaterialOverrideError> {
        set_uniform(
            ctx,
            renderer,
            key,
            MaterialPropertyKind::Bool,
            [u32::from(value), 0, 0, 0],
        )
    }

    /// Draw `texture` for the texture property `key` of `renderer`'s material.
    pub fn set_texture(
        ctx: &mut ScriptCtx<'_>,
        renderer: Entity,
        key: MaterialPropertyKey,
        texture: TextureRef,
    ) -> Result<(), MaterialOverrideError> {
        write(
            ctx,
            renderer,
            key,
            MaterialPropertyKind::Texture,
            |current, property| engine::check_set_texture(current, property, key, texture),
        )
    }

    /// The float set for `key`, or `None` when the material's own value is drawn.
    pub fn get_float(
        ctx: &ScriptCtx<'_>,
        renderer: Entity,
        key: MaterialPropertyKey,
    ) -> Result<Option<f32>, MaterialOverrideError> {
        get_uniform(ctx, renderer, key, MaterialPropertyKind::Float)
            .map(|words| words.map(|words| word_floats::<1>(words)[0]))
    }

    /// The vec2 set for `key`, or `None` when the material's own value is drawn.
    pub fn get_vector2(
        ctx: &ScriptCtx<'_>,
        renderer: Entity,
        key: MaterialPropertyKey,
    ) -> Result<Option<Vector2>, MaterialOverrideError> {
        get_uniform(ctx, renderer, key, MaterialPropertyKind::Vec2)
            .map(|words| words.map(|words| Vector2::from_array(word_floats(words))))
    }

    /// The vec3 set for `key`, or `None` when the material's own value is drawn.
    pub fn get_vector3(
        ctx: &ScriptCtx<'_>,
        renderer: Entity,
        key: MaterialPropertyKey,
    ) -> Result<Option<Vector3>, MaterialOverrideError> {
        get_uniform(ctx, renderer, key, MaterialPropertyKind::Vec3)
            .map(|words| words.map(|words| Vector3::from_array(word_floats(words))))
    }

    /// The vec4 set for `key`, or `None` when the material's own value is drawn.
    pub fn get_vector4(
        ctx: &ScriptCtx<'_>,
        renderer: Entity,
        key: MaterialPropertyKey,
    ) -> Result<Option<Vector4>, MaterialOverrideError> {
        get_uniform(ctx, renderer, key, MaterialPropertyKind::Vec4)
            .map(|words| words.map(|words| Vector4::from_array(word_floats(words))))
    }

    /// The color set for `key`, or `None` when the material's own value is drawn.
    pub fn get_color(
        ctx: &ScriptCtx<'_>,
        renderer: Entity,
        key: MaterialPropertyKey,
    ) -> Result<Option<Color>, MaterialOverrideError> {
        get_uniform(ctx, renderer, key, MaterialPropertyKind::Color).map(|words| {
            words.map(|words| {
                let [r, g, b, a] = word_floats(words);
                acacia_core::engine::color(r, g, b, a)
            })
        })
    }

    /// The int set for `key`, or `None` when the material's own value is drawn.
    pub fn get_int(
        ctx: &ScriptCtx<'_>,
        renderer: Entity,
        key: MaterialPropertyKey,
    ) -> Result<Option<i32>, MaterialOverrideError> {
        get_uniform(ctx, renderer, key, MaterialPropertyKind::Int).map(|words| words.map(|words| words[0] as i32))
    }

    /// The uint set for `key`, or `None` when the material's own value is drawn.
    pub fn get_uint(
        ctx: &ScriptCtx<'_>,
        renderer: Entity,
        key: MaterialPropertyKey,
    ) -> Result<Option<u32>, MaterialOverrideError> {
        get_uniform(ctx, renderer, key, MaterialPropertyKind::UInt).map(|words| words.map(|words| words[0]))
    }

    /// The bool set for `key`, or `None` when the material's own value is drawn.
    pub fn get_bool(
        ctx: &ScriptCtx<'_>,
        renderer: Entity,
        key: MaterialPropertyKey,
    ) -> Result<Option<bool>, MaterialOverrideError> {
        get_uniform(ctx, renderer, key, MaterialPropertyKind::Bool).map(|words| words.map(|words| words[0] != 0))
    }

    /// The texture set for `key`, or `None` when the material's own texture is drawn.
    pub fn get_texture(
        ctx: &ScriptCtx<'_>,
        renderer: Entity,
        key: MaterialPropertyKey,
    ) -> Result<Option<TextureRef>, MaterialOverrideError> {
        Ok(
            read(ctx, renderer, key, MaterialPropertyKind::Texture)?.and_then(|value| match value {
                MaterialOverrideValue::Texture(texture) => Some(texture),
                MaterialOverrideValue::Uniform { .. } => None,
            }),
        )
    }

    /// Draw the material's own value for `key` again. Clearing a key that
    /// is not set does nothing.
    pub fn clear(
        ctx: &mut ScriptCtx<'_>,
        renderer: Entity,
        key: MaterialPropertyKey,
    ) -> Result<(), MaterialOverrideError> {
        renderer_material(ctx, renderer)?;
        let overrides = overrides_mut(ctx, renderer)?;
        engine::apply_clear(overrides, key);
        Ok(())
    }

    /// Draw the material's own value for every key again.
    pub fn clear_all(ctx: &mut ScriptCtx<'_>, renderer: Entity) -> Result<(), MaterialOverrideError> {
        renderer_material(ctx, renderer)?;
        let overrides = overrides_mut(ctx, renderer)?;
        engine::apply_clear_all(overrides);
        Ok(())
    }
}

fn renderer_material(ctx: &ScriptCtx<'_>, renderer: Entity) -> Result<MaterialId, MaterialOverrideError> {
    let mesh = ctx.get_on::<MeshRenderer>(renderer);
    let billboard = ctx.get_on::<BillboardRenderer>(renderer);
    let decal = ctx.get_on::<Decal>(renderer);
    engine::renderer_material(mesh.as_deref(), billboard.as_deref(), decal.as_deref())
}

fn property(
    ctx: &ScriptCtx<'_>,
    renderer: Entity,
    key: MaterialPropertyKey,
    kind: MaterialPropertyKind,
) -> Result<PropertyCheck, MaterialOverrideError> {
    let material = renderer_material(ctx, renderer)?;
    let layouts = ctx
        .resource::<MaterialBindingLayouts>()
        .ok_or(MaterialOverrideError::MissingMaterialLayouts)?;
    engine::property_check(&layouts, material, key, kind)
}

fn overrides_mut<'a>(
    ctx: &'a mut ScriptCtx<'_>,
    renderer: Entity,
) -> Result<&'a mut MaterialOverrides, MaterialOverrideError> {
    ctx.get_on_mut::<MaterialOverrides>(renderer)
        .ok_or(MaterialOverrideError::MissingRenderer)
}

fn write(
    ctx: &mut ScriptCtx<'_>,
    renderer: Entity,
    key: MaterialPropertyKey,
    kind: MaterialPropertyKind,
    check: impl FnOnce(&MaterialOverrides, PropertyCheck) -> Result<MaterialOverrideWrite, MaterialOverrideError>,
) -> Result<(), MaterialOverrideError> {
    let property = property(ctx, renderer, key, kind)?;
    let overrides = overrides_mut(ctx, renderer)?;
    let write = check(overrides, property)?;
    engine::apply_set(overrides, write);
    Ok(())
}

fn set_uniform(
    ctx: &mut ScriptCtx<'_>,
    renderer: Entity,
    key: MaterialPropertyKey,
    kind: MaterialPropertyKind,
    words: [u32; 4],
) -> Result<(), MaterialOverrideError> {
    write(ctx, renderer, key, kind, |current, property| {
        engine::check_set_uniform(current, property, key, kind, words)
    })
}

fn read(
    ctx: &ScriptCtx<'_>,
    renderer: Entity,
    key: MaterialPropertyKey,
    kind: MaterialPropertyKind,
) -> Result<Option<MaterialOverrideValue>, MaterialOverrideError> {
    let property = property(ctx, renderer, key, kind)?;
    let overrides = ctx
        .get_on::<MaterialOverrides>(renderer)
        .ok_or(MaterialOverrideError::MissingRenderer)?;
    engine::override_value(&overrides, property, key, kind)
}

fn get_uniform(
    ctx: &ScriptCtx<'_>,
    renderer: Entity,
    key: MaterialPropertyKey,
    kind: MaterialPropertyKind,
) -> Result<Option<[u32; 4]>, MaterialOverrideError> {
    Ok(read(ctx, renderer, key, kind)?.and_then(|value| match value {
        MaterialOverrideValue::Uniform { words, .. } => Some(words),
        MaterialOverrideValue::Texture(_) => None,
    }))
}
