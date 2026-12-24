use super::*;

fn write(path: &Path, contents: &str) {
    std::fs::write(path, contents).unwrap_or_else(|error| panic!("write {}: {error}", path.display()));
}

#[test]
fn a_list_reads_as_canonical_sorted_assemblies_without_blank_lines_or_repeats() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    std::fs::create_dir_all(root.join("bin")).unwrap();
    for name in ["Game.dll", "Acacia.Engine.dll"] {
        write(&root.join("bin").join(name), name);
    }
    let list = root.join("assemblies.txt");
    write(
        &list,
        &format!(
            "  {game}  \n\n{engine}\n{repeat}\n",
            game = root.join("bin/Game.dll").display(),
            engine = root.join("bin/../bin/Acacia.Engine.dll").display(),
            repeat = root.join("bin/./Game.dll").display(),
        ),
    );

    assert_eq!(
        read_metadata_assembly_list(&list).unwrap(),
        vec![root.join("bin/Acacia.Engine.dll"), root.join("bin/Game.dll")]
    );
}

#[test]
fn a_line_that_is_not_a_dll_fails_the_read() {
    let dir = tempfile::tempdir().unwrap();
    let list = dir.path().join("assemblies.txt");
    let pdb = dir.path().join("Game.pdb");
    write(&pdb, "symbols");
    write(&list, &pdb.display().to_string());

    let error = read_metadata_assembly_list(&list).unwrap_err();
    let MetadataAssemblyListError::NonDllAssembly { list: named, assembly } = &error else {
        panic!("a non-DLL line was not refused as one: {error}");
    };
    assert_eq!((named, assembly), (&list, &pdb));
}

#[test]
fn a_missing_assembly_fails_the_read() {
    let dir = tempfile::tempdir().unwrap();
    let list = dir.path().join("assemblies.txt");
    let missing = dir.path().join("Missing.dll");
    write(&list, &missing.display().to_string());

    let error = read_metadata_assembly_list(&list).unwrap_err();
    let MetadataAssemblyListError::UnavailableAssembly {
        list: named, assembly, ..
    } = &error
    else {
        panic!("a missing assembly was not refused as one: {error}");
    };
    assert_eq!((named, assembly), (&list, &missing));
}

#[test]
fn a_list_of_blank_lines_names_no_assembly() {
    let dir = tempfile::tempdir().unwrap();
    let list = dir.path().join("assemblies.txt");
    write(&list, "\n  \n");

    let error = read_metadata_assembly_list(&list).unwrap_err();
    let MetadataAssemblyListError::EmptyList { list: named } = &error else {
        panic!("a list of blank lines was not refused as empty: {error}");
    };
    assert_eq!(named, &list);
}

#[test]
fn a_missing_list_fails_the_read() {
    let dir = tempfile::tempdir().unwrap();
    let list = dir.path().join("assemblies.txt");

    let error = read_metadata_assembly_list(&list).unwrap_err();
    let MetadataAssemblyListError::ReadList { list: named, .. } = &error else {
        panic!("a missing list was not refused as unreadable: {error}");
    };
    assert_eq!(named, &list);
}
