use super::*;

#[test]
fn choose_debug_target_prefers_pin_then_hierarchy_then_first() {
    let a = Uuid::from_u128(1);
    let b = Uuid::from_u128(2);
    let c = Uuid::from_u128(3);
    let other = Uuid::from_u128(99);
    let targets = [a, b, c];

    assert_eq!(choose_debug_target(&targets, Some(c), &[b]), Some(c));
    assert_eq!(choose_debug_target(&targets, Some(other), &[b]), Some(b));
    assert_eq!(choose_debug_target(&targets, None, &[other, b, a]), Some(b));
    assert_eq!(choose_debug_target(&targets, None, &[other]), Some(a));
    assert_eq!(choose_debug_target(&[], Some(a), &[a]), None);
}

#[test]
fn status_names_match_wire_spelling() {
    assert_eq!(GraphLiveStatus::Inactive.as_str(), "inactive");
    assert_eq!(GraphLiveStatus::Active.as_str(), "active");
    assert_eq!(GraphLiveStatus::Succeeded.as_str(), "succeeded");
    assert_eq!(GraphLiveStatus::Failed.as_str(), "failed");
}

struct OwnedLiveAdapter {
    domain: String,
    inspection: String,
}

impl DynamicGraphLiveAdapter for OwnedLiveAdapter {
    fn graph_domain(&self) -> &str {
        &self.domain
    }

    fn inspection_domain(&self) -> &str {
        &self.inspection
    }

    fn map_snapshot(
        &self,
        _context: &GraphLiveContext<'_>,
        _snapshot: &InspectionSnapshot,
    ) -> Result<GraphLiveReading, String> {
        Ok(GraphLiveReading::default())
    }
}

#[test]
fn dynamic_live_adapter_registry_resolves_overrides_and_clears() {
    let mut registry = GraphLiveAdapterRegistry::new();
    assert!(registry.is_empty());
    assert!(!registry.has_adapter("test.dynamic.live"));

    let first = Arc::new(OwnedLiveAdapter {
        domain: "test.dynamic.live".to_string(),
        inspection: "inspect.first".to_string(),
    });
    assert!(registry.register(first).is_none());
    assert_eq!(registry.len(), 1);
    assert!(registry.has_adapter("test.dynamic.live"));
    assert_eq!(
        registry
            .adapter_for_domain("test.dynamic.live")
            .unwrap()
            .inspection_domain(),
        "inspect.first"
    );

    let second = Arc::new(OwnedLiveAdapter {
        domain: "test.dynamic.live".to_string(),
        inspection: "inspect.second".to_string(),
    });
    assert!(registry.register(second).is_some());
    assert_eq!(
        registry
            .adapter_for_domain("test.dynamic.live")
            .unwrap()
            .inspection_domain(),
        "inspect.second"
    );

    assert!(registry.remove("test.dynamic.live").is_some());
    assert!(!registry.has_adapter("test.dynamic.live"));

    registry.register(Arc::new(OwnedLiveAdapter {
        domain: "test.dynamic.live".to_string(),
        inspection: "inspect.third".to_string(),
    }));
    registry.clear();
    assert!(registry.is_empty());
    assert!(!registry.has_adapter("test.dynamic.live"));
}
