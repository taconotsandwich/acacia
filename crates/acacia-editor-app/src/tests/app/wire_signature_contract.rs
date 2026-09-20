pub(super) fn wire_signatures(source: &str) -> Vec<&str> {
    let mut signatures = Vec::new();
    let mut remaining = source;
    while let Some(start) = remaining.find("fn wire_") {
        let function = &remaining[start..];
        let end = function
            .find('{')
            .unwrap_or_else(|| panic!("unterminated wire function signature"));
        signatures.push(&function[..end]);
        remaining = &function[end + 1..];
    }
    signatures
}

fn wire_parameters(signature: &str) -> Vec<&str> {
    let open = signature.find('(').expect("wire signature must have `(`");
    let mut paren_depth = 0;
    let mut close = None;
    for (index, character) in signature[open + 1..].char_indices() {
        match character {
            '(' => paren_depth += 1,
            ')' if paren_depth == 0 => {
                close = Some(open + 1 + index);
                break;
            }
            ')' => paren_depth -= 1,
            _ => {}
        }
    }
    let close = close.expect("wire signature must have a matching `)`");
    let parameters = &signature[open + 1..close];
    let mut split = Vec::new();
    let mut start = 0;
    let mut paren_depth = 0;
    let mut angle_depth = 0;

    for (index, character) in parameters.char_indices() {
        match character {
            '(' => paren_depth += 1,
            ')' => paren_depth -= 1,
            '<' => angle_depth += 1,
            '>' if angle_depth > 0 => angle_depth -= 1,
            ',' if paren_depth == 0 && angle_depth == 0 => {
                split.push(parameters[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    if !parameters[start..].trim().is_empty() {
        split.push(parameters[start..].trim());
    }
    split
}

pub(super) fn wire_signature_is_acceptable(signature: &str) -> bool {
    signature.contains("&ActionContext")
        || wire_parameters(signature).into_iter().all(|parameter| {
            if parameter == "&self" {
                return true;
            }
            let Some((_, parameter_type)) = parameter.split_once(':') else {
                return false;
            };
            let parameter_type = parameter_type.trim();
            parameter_type == "ActionSurface<'_>" || parameter_type.starts_with("impl Fn")
        })
}
