use std::collections::BTreeSet;

use super::{
    AddressSpace, BackendId, DeviceClass, Fact, FactQuality, GRAPHICS_FEATURE_NAMES,
    GraphicsFeatures,
};

#[test]
fn graphics_feature_names_cover_every_declared_bit_exactly_once() {
    let mut covered = GraphicsFeatures::empty();
    for (feature, _) in GRAPHICS_FEATURE_NAMES {
        assert_eq!(feature.bits().count_ones(), 1);
        assert!(!covered.intersects(feature));
        covered |= feature;
    }
    assert_eq!(covered, GraphicsFeatures::all());
}

#[test]
fn backend_ids_are_stable_and_nonzero() {
    let ids = [BackendId::WGPU, BackendId::METAL, BackendId::VULKAN];
    for id in ids {
        assert_ne!(id.get(), 0);
    }
    let distinct = ids.iter().map(|id| id.get()).collect::<BTreeSet<_>>();
    assert_eq!(distinct.len(), ids.len());
}

#[test]
fn topology_dimensions_are_independent() {
    let class = DeviceClass::External;
    let address_space = Fact::exact(AddressSpace::Unified);
    assert_eq!(class, DeviceClass::External);
    assert_eq!(address_space.value(), Some(&AddressSpace::Unified));
    assert_eq!(address_space.quality(), FactQuality::Exact);
}

#[test]
fn unavailable_facts_do_not_fabricate_values() {
    let fact = Fact::<AddressSpace>::unavailable();
    assert_eq!(fact.value(), None);
    assert_eq!(fact.quality(), FactQuality::Unavailable);
}
