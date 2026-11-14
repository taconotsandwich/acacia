//! The canonical type-name grammar that every type id hashes.

/// Deepest generic argument nesting [`is_canonical_type_name`] follows, so a malformed name
/// cannot exhaust the stack.
const MAX_ARGUMENT_DEPTH: u32 = 64;

/// True when `value` is a canonical type name as the source generator spells one: dotted
/// identifier segments, each optionally followed by its type arguments in `<…>` separated by
/// `,`, then any array suffixes such as `[]` or `[,]`. For example `Game.Burn<Game.Fire>` or
/// `Game.Container<System.Int32>.Payload<System.Int64[]>`.
pub fn is_canonical_type_name(value: &str) -> bool {
    let mut rest = value;
    type_name(&mut rest, 0) && rest.is_empty()
}

fn type_name(rest: &mut &str, depth: u32) -> bool {
    if depth > MAX_ARGUMENT_DEPTH || !segment(rest, depth) {
        return false;
    }
    while let Some(after) = rest.strip_prefix('.') {
        *rest = after;
        if !segment(rest, depth) {
            return false;
        }
    }
    while let Some(after) = rest.strip_prefix('[') {
        match after.trim_start_matches(',').strip_prefix(']') {
            Some(after) => *rest = after,
            None => return false,
        }
    }
    true
}

/// One identifier, then its type arguments if it has any.
fn segment(rest: &mut &str, depth: u32) -> bool {
    let end = rest
        .find(|character: char| character != '_' && !character.is_alphanumeric())
        .unwrap_or(rest.len());
    let starts_well = rest[..end]
        .chars()
        .next()
        .is_some_and(|character| character == '_' || character.is_alphabetic());
    if !starts_well {
        return false;
    }
    *rest = &rest[end..];
    let Some(arguments) = rest.strip_prefix('<') else {
        return true;
    };
    *rest = arguments;
    loop {
        if !type_name(rest, depth + 1) {
            return false;
        }
        if let Some(after) = rest.strip_prefix(',') {
            *rest = after;
        } else if let Some(after) = rest.strip_prefix('>') {
            *rest = after;
            return true;
        } else {
            return false;
        }
    }
}
