use super::{MaterialPropertyKind, MaterialShader, material_binding_signature, material_property_key};

/// The domain a project material shader's binding signature hashes first.
pub const PROJECT_MATERIAL_BINDING_DOMAIN: &[u8] = b"Acacia.ProjectMaterial\0";

/// Why a property key does not name one property of a [`MaterialBindingLayout`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MaterialLayoutError {
    #[error("material has no property with key {key:#018x}")]
    UnknownProperty { key: u64 },
    #[error("two material property names hash to key {key:#018x}")]
    PropertyKeyCollision { key: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LayoutProperty {
    key: u64,
    kind: MaterialPropertyKind,
    row: u32,
    collides: bool,
}

/// The properties a material binds, by key, with the signature that names
/// them all. Every material of one shader, or of one built-in kind, shares
/// one layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaterialBindingLayout {
    signature: u64,
    rows: u32,
    /// Sorted by key; every property whose key another name shares is
    /// marked, and a lookup of that key fails.
    properties: Vec<LayoutProperty>,
}

impl MaterialBindingLayout {
    /// The layout of a project material shader, in its property order.
    pub fn from_shader(shader: &MaterialShader) -> Self {
        Self::build(
            PROJECT_MATERIAL_BINDING_DOMAIN,
            shader
                .properties
                .iter()
                .map(|property| (property.name(), property.kind)),
        )
    }

    /// The layout named by `rows` in order, hashed under `domain`.
    pub fn from_rows(domain: &[u8], rows: &[(&str, MaterialPropertyKind)]) -> Self {
        Self::build(domain, rows.iter().copied())
    }

    fn build<'a>(domain: &[u8], rows: impl Iterator<Item = (&'a str, MaterialPropertyKind)> + Clone) -> Self {
        let signature = material_binding_signature(domain, rows.clone().map(|(name, kind)| (kind, name)));
        let mut properties: Vec<LayoutProperty> = rows
            .enumerate()
            .map(|(row, (name, kind))| LayoutProperty {
                key: material_property_key(name),
                kind,
                row: row as u32,
                collides: false,
            })
            .collect();
        let rows = properties.len() as u32;
        properties.sort_by_key(|property| (property.key, property.row));
        for index in 1..properties.len() {
            if properties[index - 1].key == properties[index].key {
                properties[index - 1].collides = true;
                properties[index].collides = true;
            }
        }
        Self {
            signature,
            rows,
            properties,
        }
    }

    /// The binding signature: a hash of the domain and every property's kind
    /// and name, in row order.
    pub fn signature(&self) -> u64 {
        self.signature
    }

    /// How many properties the layout was built from, colliding ones included.
    pub fn row_count(&self) -> usize {
        self.rows as usize
    }

    /// The kind of the property `key` names.
    pub fn property(&self, key: u64) -> Result<MaterialPropertyKind, MaterialLayoutError> {
        self.find(key).map(|property| property.kind)
    }

    /// The position of the property `key` names among the rows the layout was
    /// built from.
    pub fn row(&self, key: u64) -> Result<usize, MaterialLayoutError> {
        self.find(key).map(|property| property.row as usize)
    }

    /// Every property no other name collides with: its key, kind and row, in
    /// key order.
    pub fn properties(&self) -> impl Iterator<Item = (u64, MaterialPropertyKind, usize)> + '_ {
        self.properties
            .iter()
            .filter(|property| !property.collides)
            .map(|property| (property.key, property.kind, property.row as usize))
    }

    fn find(&self, key: u64) -> Result<&LayoutProperty, MaterialLayoutError> {
        let index = self
            .properties
            .binary_search_by_key(&key, |property| property.key)
            .map_err(|_| MaterialLayoutError::UnknownProperty { key })?;
        let property = &self.properties[index];
        if property.collides {
            return Err(MaterialLayoutError::PropertyKeyCollision { key });
        }
        Ok(property)
    }
}
