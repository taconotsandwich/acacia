use std::collections::HashMap;

/// Pending script field data from node file load.
///
/// Maps script type name -> serialized byte blob of that script's field values.
/// Attached to entities during node load when the `.acacia` file contains
/// `[node.scripts.ScriptName]` tables. Consumed by the scripting system when
/// scripts are actually attached to entities, then removed.
#[derive(Debug, Clone, Default)]
pub struct PendingScriptFields {
    /// Script type name -> byte blob (e.g. "EnemyAI" -> serialized field data)
    pub scripts: HashMap<String, Vec<u8>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_empty() {
        let p = PendingScriptFields::default();
        assert!(p.scripts.is_empty());
    }

    #[test]
    fn stores_and_retrieves_script_data() {
        let mut p = PendingScriptFields::default();
        let blob = vec![0x42, 0x00, 0x80, 0xBF];
        p.scripts.insert("EnemyAI".to_string(), blob.clone());
        assert_eq!(p.scripts.get("EnemyAI").unwrap(), &blob);
    }
}
