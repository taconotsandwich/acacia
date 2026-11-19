use super::*;

/// The authored `.acaciadata` envelope; the map is compiled against imported skeletons.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetargetMapSource {
    #[serde(rename = "type")]
    type_name: String,
    pub map: RetargetMapDescriptor,
}

impl RetargetMapSource {
    pub fn new(map: RetargetMapDescriptor) -> Self {
        Self {
            type_name: RetargetMap::TYPE_NAME.into(),
            map,
        }
    }

    pub fn validate_header(&self) -> Result<(), RetargetError> {
        if self.type_name != RetargetMap::TYPE_NAME {
            return Err(RetargetError::InvalidMap(
                "authored source has the wrong asset type".into(),
            ));
        }
        Ok(())
    }
}
