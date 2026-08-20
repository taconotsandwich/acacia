/// Parse a command string into tokens. Supports quoted strings.
///
/// Examples:
/// - `"help"` -> `["help"]`
/// - `"set render.vsync true"` -> `["set", "render.vsync", "true"]`
/// - `"spawn \"Enemy Node\" 5"` -> `["spawn", "Enemy Node", "5"]`
pub fn parse_command(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let chars = input.chars();

    for ch in chars {
        match ch {
            '"' => {
                if in_quotes {
                    // End of quoted string.
                    tokens.push(std::mem::take(&mut current));
                    in_quotes = false;
                } else {
                    // Start of quoted string. If we have accumulated
                    // non-whitespace, push it first.
                    if !current.is_empty() {
                        tokens.push(std::mem::take(&mut current));
                    }
                    in_quotes = true;
                }
            }
            ' ' | '\t' if !in_quotes => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            _ => {
                current.push(ch);
            }
        }
    }

    // Push any remaining token.
    if !current.is_empty() {
        tokens.push(current);
    }

    tokens
}

#[cfg(test)]
#[path = "tests/parser/mod.rs"]
mod tests;
