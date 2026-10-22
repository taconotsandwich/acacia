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
        BindingSource::Simple { .. } => &[Part::None],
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

#[cfg(test)]
#[path = "../tests/rebind/parts.rs"]
mod tests;
