use super::*;

#[test]
fn help_text_is_stable() {
    assert_eq!(
        HELP_TEXT,
        "\
Usage:
  acacia-editor-app [project-path]

Open the Acacia editor shell. If PROJECT_PATH is omitted, the editor reads
ACACIA_EDITOR_PROJECT, then falls back to its packaged default.

The preferred front door is `acacia-launcher-app`.
"
    );
}
