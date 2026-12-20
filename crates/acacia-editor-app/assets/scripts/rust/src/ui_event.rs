//! Convenience extractors over [`UIEvent`] for editor shell and package panels.

use acacia_ui_api::presentation::{UICollectionKey, UIValue};
use acacia_ui_api::{UIEvent, UIPropertyId};

pub fn item_text_key(event: &UIEvent) -> Option<&str> {
    match event.collection_key()? {
        UICollectionKey::Text(text) => Some(text.as_str()),
        _ => None,
    }
}

pub fn item_int_key(event: &UIEvent) -> Option<i64> {
    match event.collection_key()? {
        UICollectionKey::Integer(value) => Some(*value),
        _ => None,
    }
}

pub fn text(event: &UIEvent) -> Option<&str> {
    if let Some(input) = event.as_input()
        && let UIValue::Text(value) = &input.value
    {
        return Some(value.as_str());
    }
    if let Some(keyboard) = event.as_keyboard() {
        return Some(keyboard.key.as_str());
    }
    None
}

pub fn number(event: &UIEvent) -> Option<f64> {
    match &event.as_input()?.value {
        UIValue::Number(value) => Some(*value),
        _ => None,
    }
}

pub fn boolean(event: &UIEvent) -> Option<bool> {
    match &event.as_input()?.value {
        UIValue::Boolean(value) => Some(*value),
        _ => None,
    }
}

pub fn keys(event: &UIEvent) -> Option<&[UICollectionKey]> {
    match &event.as_input()?.value {
        UIValue::CollectionKeys(keys) => Some(keys.as_slice()),
        _ => None,
    }
}

pub fn value(event: &UIEvent) -> Option<&UIValue> {
    event.as_input().map(|input| &input.value)
}

pub fn is_text_input(event: &UIEvent) -> bool {
    event.event_type() == "input" && event.subject() == UIPropertyId::TEXT.value()
}

pub fn is_popup_open(event: &UIEvent) -> bool {
    event.as_toggle().is_some_and(|toggle| toggle.is_open)
}

pub fn is_popup_close(event: &UIEvent) -> bool {
    event.as_toggle().is_some_and(|toggle| !toggle.is_open)
}
