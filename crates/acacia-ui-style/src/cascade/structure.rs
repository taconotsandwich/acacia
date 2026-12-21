use acacia_core::Entity;

use crate::{DomAccess, PseudoElement, Stylesheet};
/// Individual selector answers that depend on child lists or sibling order.
/// Kept separately even within a grouped rule: a changed matching specificity
/// can change the cascade while the rule still matches.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StructuralMatches(Vec<[usize; 3]>);

pub fn structural_matches(dom: &dyn DomAccess, stylesheets: &[Stylesheet], node: Entity) -> StructuralMatches {
    let mut matched = Vec::new();
    let picker_owner = dom.select_picker_owner(node);
    for (sheet, stylesheet) in super::user_agent::ua_stylesheets()
        .into_iter()
        .chain(stylesheets)
        .enumerate()
    {
        for (rule, selector) in stylesheet.rules.structural_candidates(dom, node) {
            let candidate = &stylesheet.rules[rule].selectors[selector];
            if candidate.pseudo_element() != Some(PseudoElement::Picker) && candidate.matches_owner(dom, node) {
                matched.push([sheet, rule, selector]);
            }
        }
        if let Some(owner) = picker_owner {
            for (rule, selector) in stylesheet.rules.structural_candidates(dom, owner) {
                let candidate = &stylesheet.rules[rule].selectors[selector];
                if candidate.matches_picker(dom, owner, node) {
                    matched.push([sheet, rule, selector]);
                }
            }
        }
    }
    StructuralMatches(matched)
}
