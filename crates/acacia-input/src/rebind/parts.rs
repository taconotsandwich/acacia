use crate::mapping::{BindingSource, CompositeBinding};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum InputCompositePart {
    #[default]
    None,
    Up,
    Down,
    Left,
    Right,
    Negative,
    Positive,
    Modifier,
    Modifier2,
}

pub(crate) fn path(source: &BindingSource, part: InputCompositePart) -> Option<&str> {
    use InputCompositePart as Part;

    if matches!((source, part), (BindingSource::Usage { .. }, Part::None)) {
        return Some("");
    }
    let path = match (source, part) {
        (BindingSource::Simple { path }, Part::None) => path,
        (BindingSource::Composite(CompositeBinding::Directions { up, .. }), Part::Up) => up,
        (BindingSource::Composite(CompositeBinding::Directions { down, .. }), Part::Down) => down,
        (BindingSource::Composite(CompositeBinding::Directions { left, .. }), Part::Left) => left,
        (BindingSource::Composite(CompositeBinding::Directions { right, .. }), Part::Right) => {
            right
        }
        (BindingSource::Composite(CompositeBinding::TwoKey { negative, .. }), Part::Negative) => {
            negative
        }
        (BindingSource::Composite(CompositeBinding::TwoKey { positive, .. }), Part::Positive) => {
            positive
        }
        (BindingSource::Composite(CompositeBinding::OneModifier { binding, .. }), Part::None)
        | (BindingSource::Composite(CompositeBinding::TwoModifier { binding, .. }), Part::None) => {
            binding
        }
        (
            BindingSource::Composite(CompositeBinding::OneModifier { modifier, .. }),
            Part::Modifier,
        ) => modifier,
        (
            BindingSource::Composite(CompositeBinding::TwoModifier { modifier1, .. }),
            Part::Modifier,
        ) => modifier1,
        (
            BindingSource::Composite(CompositeBinding::TwoModifier { modifier2, .. }),
            Part::Modifier2,
        ) => modifier2,
        _ => return None,
    };
    Some(path.as_str())
}

pub(crate) fn replace_path(
    source: &mut BindingSource,
    part: InputCompositePart,
    new_path: &str,
) -> Result<(), String> {
    use InputCompositePart as Part;

    if matches!((&*source, part), (BindingSource::Usage { .. }, Part::None)) {
        *source = BindingSource::Simple {
            path: new_path.to_owned(),
        };
        return Ok(());
    }
    let target = match (source, part) {
        (BindingSource::Simple { path }, Part::None) => path,
        (BindingSource::Composite(CompositeBinding::Directions { up, .. }), Part::Up) => up,
        (BindingSource::Composite(CompositeBinding::Directions { down, .. }), Part::Down) => down,
        (BindingSource::Composite(CompositeBinding::Directions { left, .. }), Part::Left) => left,
        (BindingSource::Composite(CompositeBinding::Directions { right, .. }), Part::Right) => {
            right
        }
        (BindingSource::Composite(CompositeBinding::TwoKey { negative, .. }), Part::Negative) => {
            negative
        }
        (BindingSource::Composite(CompositeBinding::TwoKey { positive, .. }), Part::Positive) => {
            positive
        }
        (BindingSource::Composite(CompositeBinding::OneModifier { binding, .. }), Part::None)
        | (BindingSource::Composite(CompositeBinding::TwoModifier { binding, .. }), Part::None) => {
            binding
        }
        (
            BindingSource::Composite(CompositeBinding::OneModifier { modifier, .. }),
            Part::Modifier,
        ) => modifier,
        (
            BindingSource::Composite(CompositeBinding::TwoModifier { modifier1, .. }),
            Part::Modifier,
        ) => modifier1,
        (
            BindingSource::Composite(CompositeBinding::TwoModifier { modifier2, .. }),
            Part::Modifier2,
        ) => modifier2,
        _ => return Err(format!("binding does not have the {part:?} part")),
    };
    *target = new_path.to_owned();
    Ok(())
}

pub(crate) fn parts(source: &BindingSource) -> &'static [InputCompositePart] {
    use InputCompositePart as Part;

    match source {
        BindingSource::Simple { .. } | BindingSource::Usage { .. } => &[Part::None],
        BindingSource::Composite(CompositeBinding::Directions { .. }) => {
            &[Part::Up, Part::Down, Part::Left, Part::Right]
        }
        BindingSource::Composite(CompositeBinding::TwoKey { .. }) => {
            &[Part::Negative, Part::Positive]
        }
        BindingSource::Composite(CompositeBinding::OneModifier { .. }) => {
            &[Part::None, Part::Modifier]
        }
        BindingSource::Composite(CompositeBinding::TwoModifier { .. }) => {
            &[Part::None, Part::Modifier, Part::Modifier2]
        }
    }
}

pub(crate) fn part_name(part: InputCompositePart) -> Option<&'static str> {
    use InputCompositePart as Part;

    match part {
        Part::None => None,
        Part::Up => Some("Up"),
        Part::Down => Some("Down"),
        Part::Left => Some("Left"),
        Part::Right => Some("Right"),
        Part::Negative => Some("Negative"),
        Part::Positive => Some("Positive"),
        Part::Modifier => Some("Modifier"),
        Part::Modifier2 => Some("Modifier2"),
    }
}

pub(crate) fn parse_part(name: &str) -> Option<InputCompositePart> {
    use InputCompositePart as Part;

    match name {
        "None" => Some(Part::None),
        "Up" => Some(Part::Up),
        "Down" => Some(Part::Down),
        "Left" => Some(Part::Left),
        "Right" => Some(Part::Right),
        "Negative" => Some(Part::Negative),
        "Positive" => Some(Part::Positive),
        "Modifier" => Some(Part::Modifier),
        "Modifier2" => Some(Part::Modifier2),
        _ => None,
    }
}

#[cfg(test)]
#[path = "../tests/rebind/parts.rs"]
mod tests;
