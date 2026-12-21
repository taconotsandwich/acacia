//! Queries whether an authored `!important` rule currently governs a target
//! property on an element so CSS `@keyframes` yields to `Author !important`.

use acacia_core::Entity;
use acacia_ui_api::UIPropertyId;

use crate::cascade::StyleContext;
use crate::parser::Stylesheet;
use crate::selector::DomAccess;
use crate::specified::{Declaration, DeclarationTarget};

fn declaration_targets_property(
    declaration: &Declaration,
    property: Option<UIPropertyId>,
    material_property: Option<&str>,
) -> bool {
    if !declaration.important {
        return false;
    }
    match declaration.target() {
        DeclarationTarget::Longhand(id) => property == Some(*id),
        DeclarationTarget::MaterialProperty(name) => material_property == Some(name.as_str()),
        DeclarationTarget::Custom(_) => false,
    }
}

/// Whether `node_index` matches any `Author !important` rule or inline
/// `style="... !important"` declaration targeting the specified property.
pub fn has_important_author_declaration(
    dom: &dyn DomAccess,
    node_index: Entity,
    stylesheets: &[Stylesheet],
    scope: StyleContext<'_>,
    property: Option<UIPropertyId>,
    material_property: Option<&str>,
) -> bool {
    if dom
        .inline_declarations(node_index)
        .iter()
        .any(|d| declaration_targets_property(d, property, material_property))
    {
        return true;
    }
    for stylesheet in stylesheets {
        for (rule_index, selector_index) in stylesheet.rules.candidates(dom, node_index) {
            let rule = &stylesheet.rules[rule_index];
            if !rule.applies_in(scope.media) || !rule.applies_to(scope.containers, node_index) {
                continue;
            }
            if !rule
                .declarations
                .iter()
                .any(|d| declaration_targets_property(d, property, material_property))
            {
                continue;
            }
            if rule.selectors[selector_index].matches_pseudo(dom, node_index, None) {
                return true;
            }
        }
    }
    false
}
