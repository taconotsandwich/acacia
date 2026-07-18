use super::*;

#[derive(Debug, Default)]
pub(super) struct ScriptClassRenameUpdate {
    pub(super) rewrite: Option<AssetFileRewrite>,
    outcome: Option<ScriptClassRenameOutcome>,
}

#[derive(Debug)]
enum ScriptClassRenameOutcome {
    Rewritten {
        old_class: String,
        new_class: String,
    },
    Skipped {
        target_path: String,
        reason: String,
    },
}

pub(super) fn prepare_script_class_rename(
    asset_id: acacia_core::AssetId,
    source_path: &str,
    target_path: &str,
    source_file: &Path,
    target_file: &Path,
) -> Result<ScriptClassRenameUpdate, EditorProjectError> {
    let Some(old_class) = csharp_source_stem(source_path) else {
        return Ok(ScriptClassRenameUpdate::default());
    };
    let Some(new_class) = csharp_source_stem(target_path) else {
        return Ok(ScriptClassRenameUpdate {
            rewrite: None,
            outcome: Some(ScriptClassRenameOutcome::Skipped {
                target_path: target_path.to_string(),
                reason: "the target file is not a C# source file".to_string(),
            }),
        });
    };
    if old_class == new_class {
        return Ok(ScriptClassRenameUpdate::default());
    }
    if normalize_script_class_name(old_class).is_err() {
        return Ok(ScriptClassRenameUpdate {
            rewrite: None,
            outcome: Some(ScriptClassRenameOutcome::Skipped {
                target_path: target_path.to_string(),
                reason: format!("the old file stem '{old_class}' is not a valid C# class name"),
            }),
        });
    }
    if normalize_script_class_name(new_class).is_err() {
        return Ok(ScriptClassRenameUpdate {
            rewrite: None,
            outcome: Some(ScriptClassRenameOutcome::Skipped {
                target_path: target_path.to_string(),
                reason: format!("the new file stem '{new_class}' is not a valid C# class name"),
            }),
        });
    }

    let before_bytes = std::fs::read(source_file)?;
    let Ok(text) = String::from_utf8(before_bytes.clone()) else {
        return Ok(ScriptClassRenameUpdate {
            rewrite: None,
            outcome: Some(ScriptClassRenameOutcome::Skipped {
                target_path: target_path.to_string(),
                reason: "the source file is not UTF-8".to_string(),
            }),
        });
    };
    let after_text = match plan_csharp_class_rename(&text, old_class, new_class) {
        CSharpClassRenamePlan::Rewrite { after_text } => after_text,
        CSharpClassRenamePlan::Skip { reason } => {
            return Ok(ScriptClassRenameUpdate {
                rewrite: None,
                outcome: Some(ScriptClassRenameOutcome::Skipped {
                    target_path: target_path.to_string(),
                    reason,
                }),
            });
        }
    };
    let after_bytes = after_text.into_bytes();
    Ok(ScriptClassRenameUpdate {
        rewrite: Some(AssetFileRewrite {
            file: target_file.to_path_buf(),
            reimport_file: target_file.to_path_buf(),
            asset_id,
            created: false,
            before_bytes,
            after_bytes,
        }),
        outcome: Some(ScriptClassRenameOutcome::Rewritten {
            old_class: old_class.to_string(),
            new_class: new_class.to_string(),
        }),
    })
}

pub(super) fn report_script_rename_outcome(
    state: &mut EditorState,
    update: &ScriptClassRenameUpdate,
) {
    match &update.outcome {
        Some(ScriptClassRenameOutcome::Rewritten {
            old_class,
            new_class,
        }) => state.report_info(
            format!("Renamed C# class {old_class} to {new_class}."),
            "scripting",
        ),
        Some(ScriptClassRenameOutcome::Skipped {
            target_path,
            reason,
        }) => state.report_warn(
            format!(
                "Renamed script file to {target_path}, but left the C# class unchanged: {reason}."
            ),
            "scripting",
        ),
        None => {}
    }
}

pub(super) fn is_csharp_source_move(source_path: &str, target_path: &str) -> bool {
    csharp_source_stem(source_path).is_some() || csharp_source_stem(target_path).is_some()
}

fn csharp_source_stem(path: &str) -> Option<&str> {
    let path = Path::new(path);
    (path.extension().and_then(|value| value.to_str()) == Some("cs"))
        .then(|| path.file_stem().and_then(|value| value.to_str()))
        .flatten()
}

enum CSharpClassRenamePlan {
    Rewrite { after_text: String },
    Skip { reason: String },
}

fn plan_csharp_class_rename(text: &str, old_class: &str, new_class: &str) -> CSharpClassRenamePlan {
    let tokens = csharp_identifier_tokens(text);
    let class_declarations = tokens
        .windows(2)
        .filter_map(|pair| (pair[0].text == "class").then_some(pair[1].clone()))
        .collect::<Vec<_>>();
    if class_declarations.len() != 1 {
        return CSharpClassRenamePlan::Skip {
            reason: format!(
                "expected exactly one class declaration, found {}",
                class_declarations.len()
            ),
        };
    }
    let class_token = &class_declarations[0];
    if class_token.text != old_class {
        return CSharpClassRenamePlan::Skip {
            reason: format!(
                "the class declaration is '{}', not the old file stem '{old_class}'",
                class_token.text
            ),
        };
    }
    let old_name_uses = tokens
        .iter()
        .filter(|token| token.text == old_class)
        .count();
    if old_name_uses != 1 {
        return CSharpClassRenamePlan::Skip {
            reason: format!(
                "the old class name appears {old_name_uses} times in code; rename it manually to avoid changing references or constructors"
            ),
        };
    }

    let mut after_text = text.to_string();
    after_text.replace_range(class_token.range.clone(), new_class);
    CSharpClassRenamePlan::Rewrite { after_text }
}

#[derive(Clone)]
struct CSharpIdentifierToken<'a> {
    text: &'a str,
    range: Range<usize>,
}

fn csharp_identifier_tokens(text: &str) -> Vec<CSharpIdentifierToken<'_>> {
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index..].starts_with(b"//") {
            index = skip_line_comment(bytes, index + 2);
        } else if bytes[index..].starts_with(b"/*") {
            index = skip_block_comment(bytes, index + 2);
        } else if bytes[index..].starts_with(b"@\"") {
            index = skip_verbatim_string(bytes, index + 2);
        } else if bytes[index..].starts_with(b"\"\"\"") {
            index = skip_raw_string(bytes, index + 3);
        } else if bytes[index] == b'"' {
            index = skip_quoted_literal(bytes, index + 1, b'"');
        } else if bytes[index] == b'\'' {
            index = skip_quoted_literal(bytes, index + 1, b'\'');
        } else if is_csharp_identifier_start(bytes[index]) {
            let start = index;
            index += 1;
            while index < bytes.len() && is_csharp_identifier_continue(bytes[index]) {
                index += 1;
            }
            tokens.push(CSharpIdentifierToken {
                text: &text[start..index],
                range: start..index,
            });
        } else {
            index += 1;
        }
    }
    tokens
}

fn skip_line_comment(bytes: &[u8], mut index: usize) -> usize {
    while index < bytes.len() && bytes[index] != b'\n' {
        index += 1;
    }
    index
}

fn skip_block_comment(bytes: &[u8], mut index: usize) -> usize {
    while index + 1 < bytes.len() && !bytes[index..].starts_with(b"*/") {
        index += 1;
    }
    (index + 2).min(bytes.len())
}

fn skip_verbatim_string(bytes: &[u8], mut index: usize) -> usize {
    while index < bytes.len() {
        if bytes[index..].starts_with(b"\"\"") {
            index += 2;
        } else if bytes[index] == b'"' {
            return index + 1;
        } else {
            index += 1;
        }
    }
    index
}

fn skip_raw_string(bytes: &[u8], mut index: usize) -> usize {
    while index + 2 < bytes.len() && !bytes[index..].starts_with(b"\"\"\"") {
        index += 1;
    }
    (index + 3).min(bytes.len())
}

fn skip_quoted_literal(bytes: &[u8], mut index: usize, delimiter: u8) -> usize {
    while index < bytes.len() {
        if bytes[index] == b'\\' {
            index = (index + 2).min(bytes.len());
        } else if bytes[index] == delimiter {
            return index + 1;
        } else {
            index += 1;
        }
    }
    index
}

fn is_csharp_identifier_start(value: u8) -> bool {
    value == b'_' || value.is_ascii_alphabetic()
}

fn is_csharp_identifier_continue(value: u8) -> bool {
    value == b'_' || value.is_ascii_alphanumeric()
}
