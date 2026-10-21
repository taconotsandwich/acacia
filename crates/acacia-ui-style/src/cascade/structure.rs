use crate::{DomAccess, Stylesheet};

/// Individual selector answers that depend on child lists or sibling order.
/// Kept separately even within a grouped rule: a changed matching specificity
/// can change the cascade while the rule still matches.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StructuralMatches(Vec<[usize; 3]>);

pub fn structural_matches(
    dom: &dyn DomAccess,
    stylesheets: &[Stylesheet],
    node: u32,
) -> StructuralMatches {
    let mut matched = Vec::new();
    for (sheet, stylesheet) in std::iter::once(&*super::UA_STYLESHEET)
        .chain(stylesheets)
        .enumerate()
    {
        for (rule, selector) in stylesheet.rules.structural_candidates(dom, node) {
            let candidate = &stylesheet.rules[rule].selectors[selector];
            if candidate.matches_pseudo(dom, node, candidate.pseudo_element()) {
                matched.push([sheet, rule, selector]);
            }
        }
    }
    StructuralMatches(matched)
}
