use std::fs;

use super::*;
use crate::dev_install::links::{restore_links, LinkSnapshot, LinkState};

#[cfg(unix)]
#[test]
fn lock_rejects_a_prefix_redirected_after_resolution() {
    let temp = tempfile::tempdir().unwrap();
    let safe = temp.path().join("safe");
    let external = temp.path().join("external");
    fs::create_dir_all(&safe).unwrap();
    fs::create_dir_all(&external).unwrap();
    let requested = safe.join("redirect/prefix");
    let base = InstallBase::resolve(Some(&requested), None).unwrap();
    std::os::unix::fs::symlink(&external, safe.join("redirect")).unwrap();

    let error = InstallLock::acquire(&base.prefix).unwrap_err();

    assert!(error.contains("install prefix changed"));
    assert!(!external.join("prefix/share").exists());
}

#[cfg(unix)]
#[test]
fn rollback_preserves_a_concurrently_changed_command_link() {
    let temp = tempfile::tempdir().unwrap();
    let link = temp.path().join("acacia");
    let old_target = temp.path().join("old");
    let transaction_target = temp.path().join("transaction");
    let foreign_target = temp.path().join("foreign");
    let snapshot = LinkSnapshot {
        name: "acacia".to_string(),
        path: link.clone(),
        state: LinkState::Symlink(old_target.clone()),
    };
    std::os::unix::fs::symlink(&foreign_target, &link).unwrap();

    let error = restore_links(
        std::slice::from_ref(&snapshot),
        &[LinkState::Symlink(transaction_target.clone())],
        "1-1",
    )
    .unwrap_err();

    assert!(error.contains("concurrently changed command link"));
    assert_eq!(fs::read_link(&link).unwrap(), foreign_target);

    fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(&transaction_target, &link).unwrap();
    restore_links(
        &[snapshot],
        &[LinkState::Symlink(transaction_target)],
        "1-2",
    )
    .unwrap();
    assert_eq!(fs::read_link(link).unwrap(), old_target);
}
