use crate::AttenuationModel;

pub(super) fn model() -> AttenuationModel {
    AttenuationModel::Custom {
        curve: vec![(0.0, 1.0), (10.0, 0.25), (20.0, 0.0)],
    }
}
