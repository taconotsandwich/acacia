use super::InputResource;
use crate::config::{InputConfig, InputConfigError};
use crate::mapping::ActionMapSet;

pub struct PreparedAssetMaps {
    asset_id: String,
    map_set: Option<ActionMapSet>,
    action_maps: ActionMapSet,
    accessibility_config: crate::accessibility::AccessibilityConfig,
}

impl InputResource {
    pub fn prepare_asset_maps(
        &self,
        asset_id: &str,
        config: &InputConfig,
    ) -> Result<PreparedAssetMaps, InputConfigError> {
        let mut interner = self.interner.clone();
        let (map_set, _, _) = config.build(&mut interner)?;
        self.prepare_asset_replacement(asset_id, Some(map_set))
    }

    pub fn prepare_asset_removal(&self, asset_id: &str) -> Result<PreparedAssetMaps, InputConfigError> {
        self.prepare_asset_replacement(asset_id, None)
    }

    fn prepare_asset_replacement(
        &self,
        asset_id: &str,
        map_set: Option<ActionMapSet>,
    ) -> Result<PreparedAssetMaps, InputConfigError> {
        let mut action_maps = self.merge_asset_maps(self.project_definitions.clone(), Some(asset_id))?;
        if let Some(incoming) = &map_set {
            action_maps = action_maps.merged(incoming)?;
        }
        action_maps.validate_schemes()?;
        let accessibility_config =
            crate::accessibility::resolve_authored_accessibility(&self.project_accessibility, &action_maps);
        Ok(PreparedAssetMaps {
            asset_id: asset_id.to_owned(),
            map_set,
            action_maps,
            accessibility_config,
        })
    }

    pub(super) fn merge_asset_maps(
        &self,
        mut project_definitions: ActionMapSet,
        excluding: Option<&str>,
    ) -> Result<ActionMapSet, InputConfigError> {
        let mut assets = self.asset_maps.iter().collect::<Vec<_>>();
        assets.sort_by_key(|(left, _)| *left);
        for (id, existing) in assets {
            if Some(id.as_str()) != excluding {
                project_definitions = project_definitions.merged(existing)?;
            }
        }
        project_definitions.validate_schemes()?;
        Ok(project_definitions)
    }

    pub fn apply_prepared_asset_maps(&mut self, prepared: PreparedAssetMaps) {
        for state in self.users.iter_mut() {
            state.rebind.cancel();
            state
                .rebind_operations
                .finish(crate::rebind::InputRebindStatus::Canceled);
        }
        if let Some(map_set) = prepared.map_set {
            self.asset_maps.insert(prepared.asset_id, map_set);
        } else {
            self.asset_maps.remove(&prepared.asset_id);
        }
        self.action_maps = prepared.action_maps;
        if self.ui_actions_enabled {
            crate::ui_actions::ensure_ui_action_map(&mut self.action_maps);
        }
        self.users.update_authored_accessibility(prepared.accessibility_config);
    }
}
