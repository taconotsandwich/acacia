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
mod tests {
    use super::*;

    #[test]
    fn humanize_splits_camel_case_wire_names() {
        assert_eq!(humanize("Material"), "Material");
        assert_eq!(humanize("SortLayer"), "Sort Layer");
        assert_eq!(humanize("CastsShadows"), "Casts Shadows");
        assert_eq!(humanize("OrderInLayer"), "Order In Layer");
        assert_eq!(humanize("UseAssetPivot"), "Use Asset Pivot");
    }

    #[test]
    fn humanize_splits_trailing_single_letter_axes() {
        assert_eq!(humanize("PivotX"), "Pivot X");
        assert_eq!(humanize("ColorR"), "Color R");
        assert_eq!(humanize("FlipY"), "Flip Y");
    }

    #[test]
    fn humanize_title_cases_snake_case_wire_names() {
        assert_eq!(humanize("render_mode"), "Render Mode");
        assert_eq!(humanize("half_height"), "Half Height");
        assert_eq!(humanize("speed"), "Speed");
    }

    #[test]
    fn dimensioned_component_names_are_their_own_display_names() {
        assert_eq!(component_display_name("MeshRenderer3D"), "MeshRenderer3D");
        assert_eq!(
            component_display_name("SpriteRenderer2D"),
            "SpriteRenderer2D"
        );
        assert_eq!(component_display_name("ParallaxLayer"), "Parallax Layer");
    }
}
