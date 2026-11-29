use acacia_ui_api::UiLengthPercentage;
use acacia_ui_api::{UiPropertyValue, UiPropertyValueData};

#[derive(Clone, Debug)]
pub(crate) struct StyleChange {
    pub local: &'static str,
    pub property: &'static str,
    pub value: Option<UiPropertyValue>,
}

pub(crate) fn length(local: &'static str, property: &'static str, value: f32) -> StyleChange {
    StyleChange {
        local,
        property,
        value: Some(UiPropertyValue::new(UiPropertyValueData::LengthPercentage(
            UiLengthPercentage::px(finite(value)),
        ))),
    }
}

pub(crate) fn percent(local: &'static str, property: &'static str, value: f32) -> StyleChange {
    StyleChange {
        local,
        property,
        value: Some(UiPropertyValue::new(UiPropertyValueData::LengthPercentage(
            UiLengthPercentage::percent(finite(value)),
        ))),
    }
}

pub(crate) fn color(
    local: &'static str,
    property: &'static str,
    value: Option<[f32; 4]>,
) -> StyleChange {
    StyleChange {
        local,
        property,
        value: value.map(|rgba| UiPropertyValue::new(UiPropertyValueData::Color(rgba))),
    }
}

pub(crate) fn rect(local: &'static str, rect: [f32; 4]) -> Vec<StyleChange> {
    ["left", "top", "width", "height"]
        .into_iter()
        .zip(rect)
        .map(|(property, value)| length(local, property, value))
        .collect()
}

pub(crate) fn border(local: &'static str, rgba: Option<[f32; 4]>) -> Vec<StyleChange> {
    [
        "border-top-color",
        "border-right-color",
        "border-bottom-color",
        "border-left-color",
    ]
    .into_iter()
    .map(|property| color(local, property, rgba))
    .collect()
}

pub(crate) fn finite(value: f32) -> f32 {
    if value.is_finite() && value != 0.0 {
        value
    } else {
        0.0
    }
}
