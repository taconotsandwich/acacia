//! What the bus bindings page makes of the fields typed into it.

use acacia_audio::AutomationTarget;
use acacia_audio_effects::CurveShape;

use super::{BUS, BindingsPanel, KIND, PARAMETER, POINTS, SHAPE};

#[test]
fn the_typed_fields_make_the_binding() {
    let mut panel = BindingsPanel::default();
    for (id, text) in [
        (PARAMETER, "Level"),
        (KIND, "volume"),
        (BUS, " Music "),
        (POINTS, "0=0, 1=0.5"),
        (SHAPE, "s_curve"),
    ] {
        panel.inputs.insert(id.to_string(), text.to_string());
    }
    let binding = panel.binding().unwrap();
    assert_eq!(binding.parameter, "Level");
    assert_eq!(
        binding.target,
        AutomationTarget::BusVolume {
            bus: "Music".to_string()
        }
    );
    assert_eq!(binding.points(), [(0.0, 0.0), (1.0, 0.5)]);
    assert_eq!(binding.shape, CurveShape::SCurve);
}
