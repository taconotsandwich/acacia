//! The child's command line: what each form means, and what it refuses.

use std::ffi::OsString;
use std::path::PathBuf;

use crate::{ArgError, Command, EMIT_EDITOR_DECLARATIONS, EMIT_SCRIPT_MANIFESTS};

/// The contract the editor's IPC backend spawns the child under: no arguments,
/// every capability reached through the protocol.
#[test]
fn no_arguments_ask_for_a_served_session() {
    assert_eq!(Command::parse(Vec::<OsString>::new()), Ok(Command::Serve));
}

#[test]
fn the_emit_option_carries_the_document_path() {
    assert_eq!(
        Command::parse([EMIT_SCRIPT_MANIFESTS, "manifests/scripts.json"]),
        Ok(Command::EmitScriptManifests(PathBuf::from("manifests/scripts.json")))
    );
}

#[test]
fn editor_declaration_emission_requires_exactly_one_path() {
    assert_eq!(
        Command::parse([EMIT_EDITOR_DECLARATIONS, "editor-declarations.json"]),
        Ok(Command::EmitEditorDeclarations(PathBuf::from(
            "editor-declarations.json"
        )))
    );
    assert_eq!(Command::parse([EMIT_EDITOR_DECLARATIONS]), Err(ArgError::MissingPath));
    assert_eq!(
        Command::parse([EMIT_EDITOR_DECLARATIONS, "editor-declarations.json", "extra"]),
        Err(ArgError::Unexpected(OsString::from("extra")))
    );
}

#[test]
fn the_emit_option_without_a_path_is_rejected() {
    assert_eq!(Command::parse([EMIT_SCRIPT_MANIFESTS]), Err(ArgError::MissingPath));
    let message = ArgError::MissingPath.to_string();
    assert!(message.contains(EMIT_SCRIPT_MANIFESTS), "{message}");
}

#[test]
fn an_unknown_argument_is_rejected() {
    assert_eq!(
        Command::parse(["--serve"]),
        Err(ArgError::Unexpected(OsString::from("--serve")))
    );
}

/// One option wide means one option wide: a second path is a mistake worth
/// reporting, not a word to drop on the floor.
#[test]
fn an_argument_after_the_path_is_rejected() {
    assert_eq!(
        Command::parse([EMIT_SCRIPT_MANIFESTS, "scripts.json", "extra"]),
        Err(ArgError::Unexpected(OsString::from("extra")))
    );
}

#[test]
fn project_tests_are_a_distinct_service_without_extra_arguments() {
    assert_eq!(Command::parse([crate::PROJECT_TESTS]), Ok(Command::ProjectTests));
    assert_eq!(
        Command::parse([crate::PROJECT_TESTS, "unexpected"]),
        Err(ArgError::Unexpected(OsString::from("unexpected")))
    );
}

#[test]
fn parse_with_trace_extracts_trace_out_before_or_after_command() {
    assert_eq!(
        Command::parse_with_trace(["--trace-out", "/tmp/play.json"]),
        Ok((Command::Serve, Some(PathBuf::from("/tmp/play.json"))))
    );
    assert_eq!(
        Command::parse_with_trace([EMIT_SCRIPT_MANIFESTS, "out.json", "--trace-out=/tmp/play2.json"]),
        Ok((
            Command::EmitScriptManifests(PathBuf::from("out.json")),
            Some(PathBuf::from("/tmp/play2.json")),
        ))
    );
    assert_eq!(Command::parse_with_trace(["--trace-out"]), Err(ArgError::MissingPath));
    assert_eq!(
        Command::parse_with_trace(["--trace-out", "/tmp/play.json", "--bad"]),
        Err(ArgError::Unexpected(OsString::from("--bad")))
    );
}
