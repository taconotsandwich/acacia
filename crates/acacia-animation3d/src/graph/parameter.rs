use acacia_animation_core::AnimationParameterName;

/// A three-component vector parameter of an animation graph, as
/// [`AnimationGraph3D::vector3`](super::node::AnimationGraph3D::vector3) names it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AnimationVector3 {
    name: String,
    interned: AnimationParameterName,
}

impl AnimationVector3 {
    pub(crate) fn named(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            interned: AnimationParameterName::new(name),
        }
    }

    pub(crate) fn interned(&self) -> AnimationParameterName {
        self.interned
    }

    /// The parameter's name in the graph.
    pub fn name(&self) -> &str {
        &self.name
    }
}
