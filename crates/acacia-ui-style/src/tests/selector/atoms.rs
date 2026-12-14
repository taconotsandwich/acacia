//! The owned atoms a parsed selector keeps its names in.

use std::borrow::Borrow;

use super::*;

#[test]
fn a_namespace_atom_lends_and_writes_the_text_it_was_made_from() {
    let svg = "http://www.w3.org/2000/svg";
    let atom = AtomNs::from(svg);
    let lent: &str = atom.borrow();
    assert_eq!(lent, svg);
    assert_eq!(atom.to_css_string(), svg);
    assert_eq!(
        atom.precomputed_hash(),
        AtomNs::from(lent).precomputed_hash(),
        "the text it lends hashes as the atom does"
    );
}

#[test]
fn distinct_namespace_atoms_have_distinct_non_zero_precomputed_hashes() {
    let svg = AtomNs::from("http://www.w3.org/2000/svg");
    let xhtml = AtomNs::from("http://www.w3.org/1999/xhtml");
    let empty = AtomNs::default();

    assert_ne!(svg.precomputed_hash(), 0);
    assert_ne!(empty.precomputed_hash(), 0);
    assert_ne!(svg.precomputed_hash(), xhtml.precomputed_hash());
}
