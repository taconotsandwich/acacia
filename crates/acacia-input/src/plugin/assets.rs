use super::InputResource;
use crate::config::{InputConfig, InputConfigError};
use crate::mapping::ActionMapSet;

pub struct PreparedAssetMaps {
    asset_id: String,
    map_set: Option<ActionMapSet>,
    action_maps: ActionMapSet,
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

    pub fn prepare_asset_removal(
        &self,
        asset_id: &str,
    ) -> Result<PreparedAssetMaps, InputConfigError> {
        self.prepare_asset_replacement(asset_id, None)
    }

    fn prepare_asset_replacement(
        &self,
        asset_id: &str,
        map_set: Option<ActionMapSet>,
    ) -> Result<PreparedAssetMaps, InputConfigError> {
        let mut action_maps =
            self.merge_asset_maps(self.configured_maps.clone(), Some(asset_id))?;
        if let Some(incoming) = &map_set {
            action_maps = action_maps.merged(incoming)?;
        }
        action_maps.validate_schemes()?;
        if self.action_maps.active_scheme.is_some() {
            action_maps
                .active_scheme
                .clone_from(&self.action_maps.active_scheme);
        }
        Ok(PreparedAssetMaps {
            asset_id: asset_id.to_owned(),
            map_set,
            action_maps,
        })
    }

    pub(super) fn merge_asset_maps(
        &self,
        mut configured_maps: ActionMapSet,
        excluding: Option<&str>,
    ) -> Result<ActionMapSet, InputConfigError> {
        let mut assets = self.asset_maps.iter().collect::<Vec<_>>();
        assets.sort_by_key(|(left, _)| *left);
        for (id, existing) in assets {
            if Some(id.as_str()) != excluding {
                configured_maps = configured_maps.merged(existing)?;
            }
        }
        configured_maps.validate_schemes()?;
        Ok(configured_maps)
    }

    pub fn apply_prepared_asset_maps(&mut self, prepared: PreparedAssetMaps) {
        if let Some(map_set) = prepared.map_set {
            self.asset_maps.insert(prepared.asset_id, map_set);
        } else {
            self.asset_maps.remove(&prepared.asset_id);
        }
        self.action_maps = prepared.action_maps;
    }
}
