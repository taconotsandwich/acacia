//! Display-name derivation shared by the container and the field emitters.
//!
//! Hand-written descriptors spell a display name next to every wire name, and
//! the two are related by one rule in almost every case: split the wire name
//! into words and title-case them. The exceptions (acronyms such as `CCD`) name
//! their display string explicitly.

/// Split `name` into words on `_` separators and lowercase-to-uppercase
/// transitions, then title-case each word and join with single spaces.
///
/// `SortLayer` becomes `Sort Layer`, `render_mode` becomes `Render Mode`,
/// `ColorR` becomes `Color R` and `Material` stays `Material`.
pub fn humanize(name: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut previous: Option<char> = None;

    for character in name.chars() {
        if character == '_' {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            previous = None;
            continue;
        }
        let starts_word = character.is_uppercase()
            && previous.is_some_and(|previous| previous.is_lowercase() || previous.is_numeric());
        if starts_word && !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
        current.push(character);
        previous = Some(character);
    }
    if !current.is_empty() {
        words.push(current);
    }

    words
        .iter()
        .map(|word| title_case(word))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A component whose name already carries its dimension suffix keeps that name
/// as its display name; the hand-written 3D light and physics descriptors both
/// encode this rule in a local helper.
pub fn is_dimensioned(name: &str) -> bool {
    name.ends_with("2D") || name.ends_with("3D")
}

/// The display name a component gets when the attribute does not name one.
pub fn component_display_name(name: &str) -> String {
    if is_dimensioned(name) {
        name.to_string()
    } else {
        humanize(name)
    }
}

fn title_case(word: &str) -> String {
    let mut characters = word.chars();
    match characters.next() {
        None => String::new(),
        Some(first) => first.to_uppercase().collect::<String>() + characters.as_str(),
    }
}

#[cfg(test)]
#[path = "../tests/node_component/naming/mod.rs"]
mod tests;
