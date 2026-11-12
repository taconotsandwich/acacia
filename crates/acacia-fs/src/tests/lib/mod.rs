use std::{
    fs, io,
    path::{Path, PathBuf},
};

use super::*;

fn write_file(path: &Path, contents: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, contents)
}

#[test]
fn walk_files_sorts_stably_by_path_components() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("root");
    write_file(&root.join("a-b/c.txt"), b"dash")?;
    write_file(&root.join("a/b.txt"), b"separator")?;

    let expected = vec![root.join("a/b.txt"), root.join("a-b/c.txt")];
    assert_eq!(walk_files(&root, WalkOptions::default())?, expected);
    assert_eq!(walk_files(&root, WalkOptions::default())?, expected);

    let mut unsorted = walk_files(&root, WalkOptions::default().unsorted())?;
    unsorted.sort();
    assert_eq!(unsorted, expected);
    Ok(())
}

#[test]
fn walk_files_handles_a_missing_root() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let missing = temp.path().join("missing");

    let error = walk_files(&missing, WalkOptions::default()).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    assert_eq!(
        walk_files(&missing, WalkOptions::default().missing_dir_empty())?,
        Vec::<PathBuf>::new()
    );
    Ok(())
}

#[test]
fn walk_files_skips_hidden_entries_only_when_requested() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("root");
    write_file(&root.join(".hidden-dir/inside.txt"), b"inside")?;
    write_file(&root.join(".hidden.txt"), b"hidden")?;
    write_file(&root.join("visible.txt"), b"visible")?;

    assert_eq!(
        walk_files(&root, WalkOptions::default())?,
        vec![
            root.join(".hidden-dir/inside.txt"),
            root.join(".hidden.txt"),
            root.join("visible.txt"),
        ]
    );
    assert_eq!(
        walk_files(&root, WalkOptions::default().skip_hidden())?,
        vec![root.join("visible.txt")]
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn symlink_to_file_obeys_each_policy() -> io::Result<()> {
    use std::os::unix::fs::symlink;

    let temp = tempfile::tempdir()?;
    let target = temp.path().join("target.txt");
    write_file(&target, b"target")?;
    let root = temp.path().join("root");
    fs::create_dir(&root)?;
    let link = root.join("file-link");
    symlink(&target, &link)?;

    assert_eq!(
        walk_files(
            &root,
            WalkOptions::default().symlinks(SymlinkPolicy::AsFile)
        )?,
        vec![link.clone()]
    );
    assert!(walk_files(&root, WalkOptions::default().symlinks(SymlinkPolicy::Skip))?.is_empty());

    let error = walk_files(
        &root,
        WalkOptions::default().symlinks(SymlinkPolicy::Reject),
    )
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    assert_eq!(
        error.to_string(),
        format!("noncanonical symlink `{}`", link.display())
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn symlink_to_directory_obeys_each_policy() -> io::Result<()> {
    use std::os::unix::fs::symlink;

    let temp = tempfile::tempdir()?;
    let target = temp.path().join("target-dir");
    write_file(&target.join("nested.txt"), b"nested")?;
    let root = temp.path().join("root");
    fs::create_dir(&root)?;
    let link = root.join("directory-link");
    symlink(&target, &link)?;

    assert_eq!(
        walk_files(
            &root,
            WalkOptions::default().symlinks(SymlinkPolicy::AsFile)
        )?,
        vec![link.clone()]
    );
    assert!(walk_files(&root, WalkOptions::default().symlinks(SymlinkPolicy::Skip))?.is_empty());

    let error = walk_files(
        &root,
        WalkOptions::default().symlinks(SymlinkPolicy::Reject),
    )
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    assert_eq!(
        error.to_string(),
        format!("noncanonical symlink `{}`", link.display())
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn symlink_cycle_is_never_descended_for_any_policy() -> io::Result<()> {
    use std::os::unix::fs::symlink;

    let temp = tempfile::tempdir()?;
    let root = temp.path().join("root");
    let file = root.join("nested/file.txt");
    write_file(&file, b"file")?;
    let ancestor_link = root.join("nested/ancestor");
    symlink(&root, &ancestor_link)?;

    assert_eq!(
        walk_files(
            &root,
            WalkOptions::default().symlinks(SymlinkPolicy::AsFile)
        )?,
        vec![ancestor_link.clone(), file.clone()]
    );
    assert_eq!(
        walk_files(&root, WalkOptions::default().symlinks(SymlinkPolicy::Skip))?,
        vec![file]
    );

    let error = walk_files(
        &root,
        WalkOptions::default().symlinks(SymlinkPolicy::Reject),
    )
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    assert_eq!(
        error.to_string(),
        format!("noncanonical symlink `{}`", ancestor_link.display())
    );
    Ok(())
}

#[test]
fn skip_dirs_prunes_matching_directories_at_any_depth() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    let root = root.path();
    write_file(&root.join("keep.cs"), b"keep")?;
    write_file(
        &root.join("caches/builds/obj/generated.cs"),
        b"build output",
    )?;
    write_file(&root.join("nested/caches/deep.cs"), b"build output")?;
    write_file(&root.join("nested/kept.cs"), b"keep")?;

    let options = WalkOptions::default().skip_dirs(&["caches"]);
    assert_eq!(
        walk_files(root, options)?,
        vec![root.join("keep.cs"), root.join("nested/kept.cs")],
    );

    // Without the option the same tree yields every file.
    assert_eq!(walk_files(root, WalkOptions::default())?.len(), 4);
    Ok(())
}

#[test]
fn skip_dirs_does_not_match_files() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    let root = root.path();
    write_file(&root.join("pruned"), b"a file, not a directory")?;

    let options = WalkOptions::default().skip_dirs(&["pruned"]);
    assert_eq!(walk_files(root, options)?, vec![root.join("pruned")]);
    Ok(())
}

#[test]
fn walk_files_pruned_never_reads_a_pruned_directory() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    let root = root.path();
    write_file(&root.join("scripts/rust.json"), b"keep")?;
    write_file(&root.join("scripts/rust/target/debug/out.json"), b"build")?;
    write_file(&root.join("ui/main.html"), b"keep")?;
    #[cfg(unix)]
    std::os::unix::fs::symlink(
        root.join("scripts/rust/target/debug"),
        root.join("scripts/rust/target/linked"),
    )?;

    let options = WalkOptions::default().symlinks(SymlinkPolicy::Reject);
    assert_eq!(
        walk_files_pruned(root, options, |below| below == Path::new("scripts/rust"))?,
        vec![root.join("scripts/rust.json"), root.join("ui/main.html")],
    );
    Ok(())
}

#[test]
fn copy_dir_recursive_reproduces_a_nested_tree() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let src = temp.path().join("src");
    let dst = temp.path().join("dst");
    write_file(&src.join("root.txt"), b"root")?;
    write_file(&src.join("nested/deep/binary.dat"), &[0, 1, 127, 255])?;
    fs::create_dir_all(src.join("nested/empty"))?;

    copy_dir_recursive(&src, &dst)?;

    assert_eq!(fs::read(dst.join("root.txt"))?, b"root");
    assert_eq!(
        fs::read(dst.join("nested/deep/binary.dat"))?,
        [0, 1, 127, 255]
    );
    assert!(dst.join("nested/empty").is_dir());
    Ok(())
}

#[test]
fn copy_dir_if_exists_is_a_no_op_for_a_missing_source() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let missing = temp.path().join("missing");
    let dst = temp.path().join("dst");

    copy_dir_if_exists(&missing, &dst)?;

    assert!(!dst.exists());
    Ok(())
}

mod executable;
mod walk_contract;
