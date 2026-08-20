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
