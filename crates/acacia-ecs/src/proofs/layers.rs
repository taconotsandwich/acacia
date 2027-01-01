use super::{CollisionFilter, PhysicsLayerMask, RenderLayers};

fn filter() -> CollisionFilter {
    CollisionFilter::new(kani::any::<u32>(), kani::any::<u32>())
}

fn shares_bit(left: u32, right: u32) -> bool {
    (0..32).any(|bit| (left >> bit) % 2 == 1 && (right >> bit) % 2 == 1)
}

#[kani::proof]
fn contact_symmetry() {
    let a = filter();
    let b = filter();
    assert_eq!(a.allows(b), b.allows(a));
    let query_mask = PhysicsLayerMask::new(kani::any());
    let other_mask = a.with_mask(kani::any::<u32>());
    assert_eq!(a.matches_query(query_mask), other_mask.matches_query(query_mask));
    kani::cover!(true, "proof input is reachable");
}

#[kani::proof]
#[kani::unwind(33)]
fn contact_requires_both_permissions() {
    let a = filter();
    let b = filter();
    assert_eq!(
        a.allows(b),
        shares_bit(a.membership.value(), b.mask.value()) && shares_bit(b.membership.value(), a.mask.value())
    );
    kani::cover!(true, "proof input is reachable");
}

#[kani::proof]
#[kani::unwind(33)]
fn query_and_render_membership() {
    let target = filter();
    let mask = PhysicsLayerMask::new(kani::any());
    let expected = shares_bit(target.membership.value(), mask.value());
    assert_eq!(target.matches_query(mask), expected);
    assert_eq!(
        RenderLayers(target.membership.value()).intersects(mask.value()),
        expected
    );
    assert!(!target.matches_query(PhysicsLayerMask::NONE));
    assert_eq!(
        target.matches_query(PhysicsLayerMask::ALL),
        target.membership != PhysicsLayerMask::NONE
    );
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
