//! Inline CSS style declaration read, write, and removal (`CssStyleDeclaration`).

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::UICommandError;
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{Declaration, DeclarationTarget};

use crate::MountedUIInstance;
use crate::components::UIElement;
use crate::presentation::element_of;

fn matches_property_name(decl: &Declaration, property: &str) -> bool {
    if property.starts_with("--") {
        return decl.value.custom_property() == Some(property);
    }
    if decl.value.written_as().eq_ignore_ascii_case(property) {
        return true;
    }
    decl.longhand()
        .and_then(acacia_ui_style::property::registry::longhand_css_name)
        .is_some_and(|name| name.eq_ignore_ascii_case(property))
}

fn targets_overlap(existing: &Declaration, incoming: &Declaration) -> bool {
    match (existing.target(), incoming.target()) {
        (DeclarationTarget::Longhand(a), DeclarationTarget::Longhand(b)) => a == b,
        (DeclarationTarget::Custom(a), DeclarationTarget::Custom(b)) => a == b,
        (DeclarationTarget::MaterialProperty(a), DeclarationTarget::MaterialProperty(b)) => a == b,
        _ => false,
    }
}

/// Read the value of one inline CSS property on `element`, or `""` when absent.
pub fn get_inline_style_property(
    world: &World,
    state: &MountedUIInstance,
    element: Entity,
    property: &str,
) -> Result<String, UICommandError> {
    let node = element_of(world, state, element)?;
    let trimmed = property.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let Some(el) = world.get::<UIElement>(node) else {
        return Err(UICommandError::UnknownElement);
    };
    let found = el
        .inline_declarations()
        .iter()
        .rev()
        .find(|decl| matches_property_name(decl, trimmed))
        .map(|decl| decl.value.css().to_owned())
        .unwrap_or_default();
    Ok(found)
}

/// Set one inline CSS property on `element`. An empty `value` removes the
/// property, matching CSSOM `CSSStyleDeclaration.setProperty`.
pub fn set_inline_style_property(
    world: &mut World,
    state: &mut MountedUIInstance,
    element: Entity,
    property: &str,
    value: &str,
) -> Result<bool, UICommandError> {
    let node = element_of(world, state, element)?;
    let trimmed_prop = property.trim();
    if trimmed_prop.is_empty() {
        return Ok(false);
    }
    let trimmed_val = value.trim();
    if trimmed_val.is_empty() {
        let removed = remove_inline_style_property(world, state, node, trimmed_prop)?;
        return Ok(!removed.is_empty());
    }
    let parsed = acacia_ui_style::parse_inline_style(&format!("{trimmed_prop}: {trimmed_val}"));
    if parsed.is_empty() {
        return Ok(false);
    }
    let changed = {
        let Some(mut el) = world.get_component_mut::<UIElement>(node) else {
            return Err(UICommandError::UnknownElement);
        };
        let mut decls = el
            .inline_style
            .clone()
            .unwrap_or_else(|| el.authored_inline_style.clone());
        decls.retain(|existing| !parsed.iter().any(|incoming| targets_overlap(existing, incoming)));
        decls.extend(parsed);
        if decls.as_slice() == el.inline_declarations() {
            false
        } else {
            el.inline_style = Some(decls);
            el.style_attribute = std::sync::OnceLock::new();
            true
        }
    };
    if changed {
        state.structural_readers.input_changed(node);
        state.mark_dirty_slot(world, node, DirtyFlags::STYLE_DIRTY);
    }
    Ok(changed)
}

/// Remove one inline CSS property from `element` and return its previous value
/// (or `""` if absent).
pub fn remove_inline_style_property(
    world: &mut World,
    state: &mut MountedUIInstance,
    element: Entity,
    property: &str,
) -> Result<String, UICommandError> {
    let node = element_of(world, state, element)?;
    let trimmed = property.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let previous = get_inline_style_property(world, state, node, trimmed)?;
    let changed = {
        let Some(mut el) = world.get_component_mut::<UIElement>(node) else {
            return Err(UICommandError::UnknownElement);
        };
        let mut decls = el
            .inline_style
            .clone()
            .unwrap_or_else(|| el.authored_inline_style.clone());
        let before = decls.len();
        decls.retain(|decl| !matches_property_name(decl, trimmed));
        if decls.len() == before {
            false
        } else {
            el.inline_style = Some(decls);
            el.style_attribute = std::sync::OnceLock::new();
            true
        }
    };
    if changed {
        state.structural_readers.input_changed(node);
        state.mark_dirty_slot(world, node, DirtyFlags::STYLE_DIRTY);
    }
    Ok(previous)
}
