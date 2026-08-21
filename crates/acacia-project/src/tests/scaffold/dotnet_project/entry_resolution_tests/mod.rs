use super::*;

fn write_csproj(dir: &Path, rel: &str, assembly_name: Option<&str>) -> PathBuf {
    let path = dir.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let body = match assembly_name {
        Some(name) => format!(
            "<Project Sdk=\"Microsoft.NET.Sdk\">\n  <PropertyGroup>\n    \
             <AssemblyName>{name}</AssemblyName>\n  </PropertyGroup>\n</Project>\n"
        ),
        None => "<Project Sdk=\"Microsoft.NET.Sdk\"></Project>\n".to_string(),
    };
    std::fs::write(&path, body).unwrap();
    path
}

#[test]
fn single_csproj_is_the_entry_without_setting() {
    let dir = tempfile::tempdir().unwrap();
    let entry = write_csproj(dir.path(), "Game.csproj", Some("GameAssembly"));
    let resolved = resolve_entry_csproj(dir.path(), None).unwrap();
    assert_eq!(resolved, entry);
}

#[test]
fn single_csproj_ignores_mismatched_setting() {
    // With no ambiguity, the sole project is the entry regardless of the
    // (possibly stale) setting.
    let dir = tempfile::tempdir().unwrap();
    let entry = write_csproj(dir.path(), "Game.csproj", Some("GameAssembly"));
    let resolved = resolve_entry_csproj(dir.path(), Some("SomethingElse")).unwrap();
    assert_eq!(resolved, entry);
}

#[test]
fn assembly_name_falls_back_to_file_stem() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_csproj(dir.path(), "MyGame.csproj", None);
    assert_eq!(csproj_assembly_name(&path), "MyGame");
}

#[test]
fn multiple_csprojs_with_matching_setting_resolves_entry() {
    let dir = tempfile::tempdir().unwrap();
    let entry = write_csproj(dir.path(), "Game.csproj", Some("GameAssembly"));
    let _lib = write_csproj(dir.path(), "GameLib/GameLib.csproj", Some("GameLib"));
    let resolved = resolve_entry_csproj(dir.path(), Some("GameAssembly")).unwrap();
    assert_eq!(resolved, entry);
}

#[test]
fn multiple_csprojs_without_setting_is_ambiguous_and_lists_candidates() {
    let dir = tempfile::tempdir().unwrap();
    write_csproj(dir.path(), "Game.csproj", Some("GameAssembly"));
    write_csproj(dir.path(), "GameLib/GameLib.csproj", Some("GameLib"));
    let err = resolve_entry_csproj(dir.path(), None).unwrap_err();
    match &err {
        EntryProjectError::Ambiguous { list, .. } => {
            assert!(list.contains("GameAssembly"), "list was: {list}");
            assert!(list.contains("GameLib"), "list was: {list}");
        }
        other => panic!("expected Ambiguous, got {other:?}"),
    }
    // The rendered message must name the setting to fix it.
    assert!(err.to_string().contains("entry_assembly"));
}

#[test]
fn multiple_csprojs_with_unmatched_setting_errors_with_candidates() {
    let dir = tempfile::tempdir().unwrap();
    write_csproj(dir.path(), "Game.csproj", Some("GameAssembly"));
    write_csproj(dir.path(), "GameLib/GameLib.csproj", Some("GameLib"));
    let err = resolve_entry_csproj(dir.path(), Some("DoesNotExist")).unwrap_err();
    match &err {
        EntryProjectError::EntryNotFound { name, list, .. } => {
            assert_eq!(name, "DoesNotExist");
            assert!(list.contains("GameAssembly") && list.contains("GameLib"));
        }
        other => panic!("expected EntryNotFound, got {other:?}"),
    }
}

#[test]
fn no_csproj_reports_nocsproj() {
    let dir = tempfile::tempdir().unwrap();
    let err = resolve_entry_csproj(dir.path(), None).unwrap_err();
    assert!(matches!(err, EntryProjectError::NoCsproj(_)));
}

#[test]
fn collect_skips_bin_and_obj_dirs() {
    let dir = tempfile::tempdir().unwrap();
    write_csproj(dir.path(), "Game.csproj", Some("GameAssembly"));
    // A stray csproj under bin/obj must never be treated as a candidate.
    write_csproj(dir.path(), "obj/Debug/Game.csproj", Some("GameAssembly"));
    write_csproj(dir.path(), "bin/Game.csproj", Some("GameAssembly"));
    let found = collect_csprojs(dir.path());
    assert_eq!(found.len(), 1, "found: {found:?}");
}
