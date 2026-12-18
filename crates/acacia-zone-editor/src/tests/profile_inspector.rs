use super::*;
use crate::profile::schema::DiscoveredZoneSchema;
use acacia_core::SettingSchema;
use acacia_zone::{ZoneOverrideRegistry, ZoneResolveMode};

#[test]
fn build_fields_counts_builtin_native_and_managed_schemas() {
    let mut catalog = ZoneSchemaCatalog {
        registry: ZoneOverrideRegistry::new_authoring(),
        entries: Default::default(),
        diagnostics: Vec::new(),
    };
    catalog.entries.insert(
        "Core.Sample".to_string(),
        DiscoveredZoneSchema {
            owner: "acacia-core".to_string(),
            origin: ZoneSchemaOrigin::Builtin,
            schema: SettingSchema {
                type_name: "Core.Sample".to_string(),
                fields: Vec::new(),
            },
            resolve_mode: ZoneResolveMode::Ordered,
        },
    );
    let doc = ZoneProfileDocument::parse("type = \"acacia.zone.zoneprofile\"\n", &catalog).unwrap();
    let rows = build_fields(&doc, &catalog, None, &[]);
    let summary = rows.iter().find(|r| r.name == "Discovered Schemas").unwrap();
    assert_eq!(summary.value, "1 total (1 built-in, 0 native, 0 managed)");
}
