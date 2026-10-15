use acacia_tween::{TweenValueKind, target::TransformProperty};

/// Session-owned binding for an editor preview. This is not serialized into a clip.
#[derive(Clone, Debug)]
pub struct TweenPreviewBinding {
    pub name: String,
    pub node_id: String,
    pub target: TweenPreviewTarget,
}

#[derive(Clone, Debug)]
pub enum TweenPreviewTarget {
    Transform(TransformProperty),
    Component {
        component: String,
        field: String,
        kind: TweenValueKind,
    },
    CameraFieldOfView,
    CameraOrthographicSize,
    AudioVolume,
    AudioPitch,
    Material {
        parameter: String,
        kind: TweenValueKind,
    },
    Ui {
        element: String,
        property: String,
        kind: TweenValueKind,
    },
}

impl TweenPreviewTarget {
    pub fn kind(&self) -> TweenValueKind {
        use TransformProperty::*;
        match self {
            Self::Component { kind, .. } | Self::Material { kind, .. } | Self::Ui { kind, .. } => {
                *kind
            }
            Self::CameraFieldOfView
            | Self::CameraOrthographicSize
            | Self::AudioVolume
            | Self::AudioPitch => TweenValueKind::Scalar,
            Self::Transform(property) => match property {
                LocalRotation2D | WorldRotation2D => TweenValueKind::Scalar,
                LocalPosition2D | LocalScale2D | WorldPosition2D | WorldScale2D => {
                    TweenValueKind::Vector2
                }
                LocalPosition3D | LocalScale3D | WorldPosition3D | WorldScale3D => {
                    TweenValueKind::Vector3
                }
                LocalRotation3D | WorldRotation3D => TweenValueKind::Quaternion,
            },
        }
    }

    pub fn label(&self) -> &'static str {
        use TransformProperty::*;
        match self {
            Self::Component { .. } => "Component field",
            Self::CameraFieldOfView => "Camera field of view",
            Self::CameraOrthographicSize => "Camera orthographic size",
            Self::AudioVolume => "Audio source volume",
            Self::AudioPitch => "Audio source pitch",
            Self::Material { .. } => "Renderer material",
            Self::Ui { .. } => "UI property",
            Self::Transform(property) => match property {
                LocalPosition2D => "Local position 2D",
                LocalPosition3D => "Local position 3D",
                LocalRotation2D => "Local rotation 2D",
                LocalRotation3D => "Local rotation 3D",
                LocalScale2D => "Local scale 2D",
                LocalScale3D => "Local scale 3D",
                WorldPosition2D => "World position 2D",
                WorldPosition3D => "World position 3D",
                WorldRotation2D => "World rotation 2D",
                WorldRotation3D => "World rotation 3D",
                WorldScale2D => "World scale 2D",
                WorldScale3D => "World scale 3D",
            },
        }
    }

    pub fn choices(kind: TweenValueKind) -> Vec<Self> {
        use TransformProperty::*;
        let mut choices: Vec<_> = [
            LocalPosition2D,
            LocalPosition3D,
            LocalRotation2D,
            LocalRotation3D,
            LocalScale2D,
            LocalScale3D,
            WorldPosition2D,
            WorldPosition3D,
            WorldRotation2D,
            WorldRotation3D,
            WorldScale2D,
            WorldScale3D,
        ]
        .into_iter()
        .map(Self::Transform)
        .filter(|target| target.kind() == kind)
        .collect();
        choices.push(Self::Component {
            component: String::new(),
            field: String::new(),
            kind,
        });
        if kind == TweenValueKind::Scalar {
            choices.extend([
                Self::CameraFieldOfView,
                Self::CameraOrthographicSize,
                Self::AudioVolume,
                Self::AudioPitch,
            ]);
        }
        if matches!(
            kind,
            TweenValueKind::Scalar | TweenValueKind::Vector4 | TweenValueKind::Color
        ) {
            choices.push(Self::Material {
                parameter: String::new(),
                kind,
            });
        }
        if matches!(
            kind,
            TweenValueKind::Scalar
                | TweenValueKind::Vector2
                | TweenValueKind::Vector4
                | TweenValueKind::Color
        ) {
            choices.push(Self::Ui {
                element: String::new(),
                property: String::new(),
                kind,
            });
        }
        choices
    }

    pub(crate) fn fields(&self) -> Vec<(&'static str, &'static str, &str)> {
        match self {
            Self::Component {
                component, field, ..
            } => vec![
                ("Component", "component", component),
                ("Field", "field", field),
            ],
            Self::Material { parameter, .. } => vec![("Parameter", "parameter", parameter)],
            Self::Ui {
                element, property, ..
            } => vec![
                ("Element ID", "element", element),
                ("CSS property", "property", property),
            ],
            _ => Vec::new(),
        }
    }

    pub(crate) fn set_field(&mut self, field: &str, value: &str) -> Result<(), String> {
        let target = match (self, field) {
            (Self::Component { component, .. }, "component") => component,
            (Self::Component { field, .. }, "field") => field,
            (Self::Material { parameter, .. }, "parameter") => parameter,
            (Self::Ui { element, .. }, "element") => element,
            (Self::Ui { property, .. }, "property") => property,
            _ => return Err("Field does not belong to the selected preview target".into()),
        };
        *target = value.into();
        Ok(())
    }
}
