use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// Generic storage for component data that doesn't have a typed Rust representation.
/// Each component's data is stored as a TOML table keyed by component name.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DynamicComponents {
    data: HashMap<String, toml::map::Map<String, toml::Value>>,
}

#[allow(dead_code)]
impl DynamicComponents {
    pub fn register(world: &mut crate::World) -> acacia_core::ComponentTypeId {
        let id = world.register_clonable_component::<Self>("DynamicComponents");
        assert!(
            world
                .component_registry()
                .get(id)
                .unwrap()
                .clone_fn
                .is_some(),
            "DynamicComponents must be clonable from its first registration"
        );
        id
    }

    /// Check if a component with the given name is stored.
    pub fn has(&self, name: &str) -> bool {
        self.data.contains_key(name)
    }

    /// Get the TOML table for a component by name.
    pub fn get(&self, name: &str) -> Option<&toml::map::Map<String, toml::Value>> {
        self.data.get(name)
    }

    /// Get a mutable reference to a component's TOML table.
    pub fn get_mut(&mut self, name: &str) -> Option<&mut toml::map::Map<String, toml::Value>> {
        self.data.get_mut(name)
    }

    /// Set (insert or replace) a component's data.
    pub fn set(&mut self, name: String, table: toml::map::Map<String, toml::Value>) {
        self.data.insert(name, table);
    }

    /// Remove a component by name. Returns the removed data if present.
    pub fn remove(&mut self, name: &str) -> Option<toml::map::Map<String, toml::Value>> {
        self.data.remove(name)
    }

    /// Return an iterator over all stored component names.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.data.keys().map(|s| s.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_table(pairs: &[(&str, toml::Value)]) -> toml::map::Map<String, toml::Value> {
        let mut map = toml::map::Map::new();
        for (k, v) in pairs {
            map.insert((*k).to_string(), v.clone());
        }
        map
    }

    #[test]
    fn default_is_empty() {
        let dc = DynamicComponents::default();
        assert!(!dc.has("anything"));
        assert_eq!(dc.names().count(), 0);
    }

    #[test]
    fn set_and_get() {
        let mut dc = DynamicComponents::default();
        let table = make_table(&[("hp", toml::Value::Integer(100))]);
        dc.set("Health".into(), table.clone());

        assert!(dc.has("Health"));
        let got = dc.get("Health").expect("should exist");
        assert_eq!(got.get("hp").unwrap().as_integer(), Some(100));
    }

    #[test]
    fn get_returns_none_for_missing() {
        let dc = DynamicComponents::default();
        assert!(dc.get("Missing").is_none());
    }

    #[test]
    fn get_mut_modifies_in_place() {
        let mut dc = DynamicComponents::default();
        let table = make_table(&[("speed", toml::Value::Float(1.0))]);
        dc.set("Movement".into(), table);

        let entry = dc.get_mut("Movement").expect("should exist");
        entry.insert("speed".into(), toml::Value::Float(5.0));

        let got = dc.get("Movement").unwrap();
        assert_eq!(got.get("speed").unwrap().as_float(), Some(5.0));
    }

    #[test]
    fn get_mut_returns_none_for_missing() {
        let mut dc = DynamicComponents::default();
        assert!(dc.get_mut("Missing").is_none());
    }

    #[test]
    fn remove_returns_data_and_clears() {
        let mut dc = DynamicComponents::default();
        let table = make_table(&[("val", toml::Value::Boolean(true))]);
        dc.set("Flag".into(), table);

        let removed = dc.remove("Flag");
        assert!(removed.is_some());
        assert_eq!(removed.unwrap().get("val").unwrap().as_bool(), Some(true));
        assert!(!dc.has("Flag"));
    }

    #[test]
    fn remove_returns_none_for_missing() {
        let mut dc = DynamicComponents::default();
        assert!(dc.remove("Missing").is_none());
    }

    #[test]
    fn names_returns_all_stored_components() {
        let mut dc = DynamicComponents::default();
        dc.set("Alpha".into(), toml::map::Map::new());
        dc.set("Beta".into(), toml::map::Map::new());
        dc.set("Gamma".into(), toml::map::Map::new());

        let mut names: Vec<&str> = dc.names().collect();
        names.sort();
        assert_eq!(names, vec!["Alpha", "Beta", "Gamma"]);
    }

    #[test]
    fn set_replaces_existing() {
        let mut dc = DynamicComponents::default();
        let table1 = make_table(&[("x", toml::Value::Integer(1))]);
        let table2 = make_table(&[("x", toml::Value::Integer(2))]);

        dc.set("Comp".into(), table1);
        dc.set("Comp".into(), table2);

        let got = dc.get("Comp").unwrap();
        assert_eq!(got.get("x").unwrap().as_integer(), Some(2));
        assert_eq!(dc.names().count(), 1);
    }

    #[test]
    fn json_roundtrip() {
        let mut dc = DynamicComponents::default();
        dc.set(
            "Health".into(),
            make_table(&[
                ("hp", toml::Value::Integer(100)),
                ("name", toml::Value::String("hero".into())),
            ]),
        );
        dc.set(
            "Speed".into(),
            make_table(&[("value", toml::Value::Float(3.5))]),
        );

        let json = serde_json::to_string(&dc).expect("serialize to JSON");
        let restored: DynamicComponents =
            serde_json::from_str(&json).expect("deserialize from JSON");

        assert!(restored.has("Health"));
        assert!(restored.has("Speed"));
        assert_eq!(
            restored
                .get("Health")
                .unwrap()
                .get("hp")
                .unwrap()
                .as_integer(),
            Some(100)
        );
        assert_eq!(
            restored
                .get("Speed")
                .unwrap()
                .get("value")
                .unwrap()
                .as_float(),
            Some(3.5)
        );
    }

    #[test]
    fn toml_roundtrip() {
        let mut dc = DynamicComponents::default();
        dc.set(
            "Transform3D".into(),
            make_table(&[
                ("x", toml::Value::Float(1.0)),
                ("y", toml::Value::Float(2.0)),
                ("z", toml::Value::Float(3.0)),
            ]),
        );

        let toml_str = toml::to_string(&dc).expect("serialize to TOML");
        let restored: DynamicComponents = toml::from_str(&toml_str).expect("deserialize from TOML");

        assert!(restored.has("Transform3D"));
        let table = restored.get("Transform3D").unwrap();
        assert_eq!(table.get("x").unwrap().as_float(), Some(1.0));
        assert_eq!(table.get("y").unwrap().as_float(), Some(2.0));
        assert_eq!(table.get("z").unwrap().as_float(), Some(3.0));
    }
}
