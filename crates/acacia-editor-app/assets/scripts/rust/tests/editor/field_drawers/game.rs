use acacia_script_rs::script::script;
use drawer_attributes::{Missing, RangeSlider, Alternate};
#[script]
#[derive(Clone, Default)]
pub struct Turret {
    #[field(inspector = Missing, inspector = RangeSlider { max: 90.0, label: "Arc" }, inspector = Alternate)]
    arc: f32,
}
