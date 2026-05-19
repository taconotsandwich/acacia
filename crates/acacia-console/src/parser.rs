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
mod tests {
    use super::*;

    #[test]
    fn empty_input() {
        assert!(parse_command("").is_empty());
    }

    #[test]
    fn single_word() {
        assert_eq!(parse_command("help"), vec!["help"]);
    }

    #[test]
    fn multiple_words() {
        assert_eq!(
            parse_command("set render.vsync true"),
            vec!["set", "render.vsync", "true"]
        );
    }

    #[test]
    fn quoted_string() {
        assert_eq!(
            parse_command("spawn \"Enemy Node\" 5"),
            vec!["spawn", "Enemy Node", "5"]
        );
    }

    #[test]
    fn extra_whitespace() {
        assert_eq!(
            parse_command("  set   key   value  "),
            vec!["set", "key", "value"]
        );
    }

    #[test]
    fn empty_quoted_string() {
        assert_eq!(parse_command("echo \"\""), vec!["echo", ""]);
    }

    #[test]
    fn only_whitespace() {
        assert!(parse_command("   ").is_empty());
    }

    #[test]
    fn tabs_as_separators() {
        assert_eq!(parse_command("a\tb"), vec!["a", "b"]);
    }

    #[test]
    fn quoted_with_spaces_only() {
        assert_eq!(parse_command("\"hello world\""), vec!["hello world"]);
    }

    #[test]
    fn mixed_quotes_and_words() {
        assert_eq!(
            parse_command("exec \"Entity.FindAll()\""),
            vec!["exec", "Entity.FindAll()"]
        );
    }

    #[test]
    fn dot_separated_command() {
        assert_eq!(parse_command("time.scale 0.5"), vec!["time.scale", "0.5"]);
    }
}
