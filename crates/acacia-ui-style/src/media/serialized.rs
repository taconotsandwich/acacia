use super::{Bound, Feature, MediaCondition, Node};
use serde::{Deserialize, Deserializer};

impl<'de> Deserialize<'de> for MediaCondition {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let root = Node::deserialize(deserializer)?;
        root.validate(false).map_err(serde::de::Error::custom)?;
        Ok(Self::new(root))
    }
}

impl Node {
    pub(super) fn validate(&self, container: bool) -> Result<(), &'static str> {
        match self {
            Self::Constant(_) => Ok(()),
            Self::Not(node) => node.validate(container),
            Self::All(nodes) | Self::Any(nodes) => {
                if nodes.is_empty() {
                    return Err("empty condition group");
                }
                nodes.iter().try_for_each(|node| node.validate(container))
            }
            Self::Feature(feature) => {
                let bound = match feature {
                    Feature::Width(bound) | Feature::Height(bound) | Feature::AspectRatio(bound) => Some(bound),
                    Feature::Orientation(_) => None,
                    Feature::Resolution(bound) | Feature::SafeAreaInset(_, bound) if !container => Some(bound),
                    Feature::Pointer(_) | Feature::Hover(_) | Feature::ReducedMotion(_) | Feature::ColorScheme(_)
                        if !container =>
                    {
                        None
                    }
                    _ => return Err("container condition reads a non-size feature"),
                };
                if let Some(
                    Bound::Min(value)
                    | Bound::Max(value)
                    | Bound::Exact(value)
                    | Bound::Above(value)
                    | Bound::Below(value),
                ) = bound
                    && (!value.is_finite() || *value < 0.0)
                {
                    return Err("condition bound must be finite and nonnegative");
                }
                Ok(())
            }
        }
    }
}
