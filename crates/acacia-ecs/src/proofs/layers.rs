use super::{CollisionFilter, RenderLayers};

fn filter() -> CollisionFilter {
    CollisionFilter {
        membership: kani::any(),
        mask: kani::any(),
    }
}

fn shares_bit(left: u32, right: u32) -> bool {
    (0..32).any(|bit| (left >> bit) % 2 == 1 && (right >> bit) % 2 == 1)
}

#[kani::proof]
fn contact_symmetry() {
    let a = filter();
    let b = filter();
    assert_eq!(a.allows(b), b.allows(a));
    let query_mask = kani::any();
    let other_mask = CollisionFilter {
        mask: kani::any(),
        ..a
    };
    assert_eq!(
        a.matches_query(query_mask),
        other_mask.matches_query(query_mask)
    );
    kani::cover!(true, "proof input is reachable");
}

#[kani::proof]
#[kani::unwind(33)]
fn contact_requires_both_permissions() {
    let a = filter();
    let b = filter();
    assert_eq!(
        a.allows(b),
        shares_bit(a.membership, b.mask) && shares_bit(b.membership, a.mask)
    );
    kani::cover!(true, "proof input is reachable");
}

#[kani::proof]
#[kani::unwind(33)]
fn query_and_render_membership() {
    let target = filter();
    let mask = kani::any();
    let expected = shares_bit(target.membership, mask);
    assert_eq!(target.matches_query(mask), expected);
    assert_eq!(RenderLayers(target.membership).intersects(mask), expected);
    assert!(!target.matches_query(0));
    assert_eq!(target.matches_query(u32::MAX), target.membership != 0);
    kani::cover!(true, "proof input is reachable");
}

#[kani::proof]
fn render_edits_preserve_other_bits() {
    let initial: u32 = kani::any();
    let bit: u32 = kani::any();
    let observed: u32 = kani::any();
    kani::assume(bit < 32 && observed < 32);
    let mut layers = RenderLayers(initial);
    layers.add(bit);
    assert!(layers.contains(bit));
    assert_eq!(
        layers.contains(observed),
        observed == bit || RenderLayers(initial).contains(observed)
    );
    let added = layers;
    layers.add(bit);
    assert_eq!(layers, added);
    layers.remove(bit);
    assert!(!layers.contains(bit));
    assert_eq!(
        layers.contains(observed),
        observed != bit && RenderLayers(initial).contains(observed)
    );
    let removed = layers;
    layers.remove(bit);
    assert_eq!(layers, removed);
    kani::cover!(true, "proof input is reachable");
}
