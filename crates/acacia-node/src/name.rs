use alloc::string::String;

pub const MAX_BYTES: usize = 256;

fn reserved(character: char) -> bool {
    matches!(character, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
}

/// The name contract shared by authored nodes and imported model nodes.
pub fn validate(name: &str) -> Result<(), &'static str> {
    if name == "." || name == ".." {
        return Err("name cannot be '.' or '..'");
    }
    if name.chars().any(char::is_control) {
        return Err("name cannot contain control characters");
    }
    if name.chars().any(reserved) {
        return Err("name contains a reserved character");
    }
    if name.len() > MAX_BYTES {
        return Err("name cannot exceed 256 bytes");
    }
    Ok(())
}

/// Convert an external display name to the node contract. Importers resolve
/// sibling collisions separately; UUIDs and source lookup keys do not change.
pub fn from_imported(name: &str) -> String {
    let mut result = String::new();
    for character in name.chars() {
        let character = if character.is_control() || reserved(character) {
            '_'
        } else {
            character
        };
        if result.len() + character.len_utf8() > MAX_BYTES {
            break;
        }
        result.push(character);
    }
    if result == "." || result == ".." {
        result.clear();
        result.push('_');
    }
    result
}

#[cfg(test)]
#[path = "tests/name/mod.rs"]
mod tests;
