use super::*;

#[test]
fn registration_preserves_existing_segments_and_uninstall_only_removes_owned_entry() {
    let original = "%SystemRoot%\\system32;C:\\Tools;;";
    let directory = "C:\\应用程序\\PowerDock\\current";
    let (path, state) = edit(
        original,
        &Registration::default(),
        directory,
        Action::Install,
    )
    .unwrap();
    assert!(path.starts_with(original));
    assert!(contains(&path, directory));
    let unchanged = edit(&path, &state, directory, Action::Automatic).unwrap();
    assert_eq!(unchanged, (path.clone(), state.clone()));
    let (removed, _) = edit(&path, &state, directory, Action::Uninstall).unwrap();
    assert_eq!(removed, original);
}

#[test]
fn preexisting_path_entry_is_not_claimed_or_deleted_by_uninstall() {
    let directory = "C:\\Apps\\PowerDock\\current";
    let existing = "C:\\Tools;\"c:/apps/POWERDOCK/current/\";C:\\Elsewhere";
    let (path, state) = edit(
        existing,
        &Registration::default(),
        directory,
        Action::Automatic,
    )
    .unwrap();
    assert_eq!(path, existing);
    assert_eq!(state.owned_directory, None);
    assert_eq!(
        edit(&path, &state, directory, Action::Uninstall).unwrap().0,
        existing
    );
}

#[test]
fn explicit_removal_survives_updates_and_other_copies_cannot_steal_ownership() {
    let old = "C:\\Apps\\PowerDock\\current";
    let new = "D:\\Portable PowerDock";
    let (path, state) = edit(
        "C:\\Tools",
        &Registration::default(),
        old,
        Action::Automatic,
    )
    .unwrap();
    assert_eq!(
        edit(&path, &state, new, Action::Automatic).unwrap(),
        (path.clone(), state.clone())
    );
    let (path, state) = edit(&path, &state, new, Action::Install).unwrap();
    assert!(!contains(&path, old));
    assert!(contains(&path, new));
    assert_eq!(
        edit(&path, &state, old, Action::Uninstall).unwrap(),
        (path.clone(), state.clone())
    );
    let (path, state) = edit(&path, &state, new, Action::Remove).unwrap();
    assert_eq!(path, "C:\\Tools");
    assert!(state.disabled);
    assert_eq!(
        edit(&path, &state, new, Action::Automatic).unwrap(),
        (path.clone(), state.clone())
    );
    assert!(contains(
        &edit(&path, &state, new, Action::Install).unwrap().0,
        new
    ));
}

#[test]
fn unsupported_directory_syntax_and_overlong_path_never_produce_an_edit() {
    for directory in ["relative", "C:\\bad;path", "C:\\bad%PATH%", "C:\\bad\0path"] {
        assert!(
            edit(
                "C:\\Tools",
                &Registration::default(),
                directory,
                Action::Install
            )
            .is_err()
        );
    }
    assert!(
        edit(
            &"x".repeat(32767),
            &Registration::default(),
            "C:\\PowerDock",
            Action::Install
        )
        .is_err()
    );
}
