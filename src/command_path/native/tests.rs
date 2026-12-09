use super::*;

struct Fixture {
    root: String,
    store: Store,
}
impl Fixture {
    fn new() -> Self {
        let root = format!(
            "Software\\PowerDock\\Tests\\CommandPath-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        Self {
            store: Store {
                environment: format!("{root}\\Environment"),
                registration: format!("{root}\\Metadata"),
            },
            root,
        }
    }
    fn seed(&self, text: &str, kind: u32) {
        let environment = key(&self.store.environment, true).unwrap().unwrap();
        write_value(
            &environment,
            "Path",
            Some(&Text {
                text: text.into(),
                kind,
            }),
        )
        .unwrap();
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        assert!(
            self.root
                .starts_with("Software\\PowerDock\\Tests\\CommandPath-")
        );
        // SAFETY: the fixture root is a NUL-terminated wide string scoped to the test key in HKCU.
        unsafe {
            assert_eq!(
                RegDeleteTreeW(HKEY_CURRENT_USER, wide(&self.root).as_ptr()),
                ERROR_SUCCESS
            );
        }
    }
}

#[test]
fn native_registration_update_and_cleanup_preserve_the_original_registry_value() {
    let fixture = Fixture::new();
    let original = "%SystemRoot%\\system32;C:\\Other Tools;;";
    fixture.seed(original, REG_EXPAND_SZ);
    let directory = "C:\\测试应用\\PowerDock\\current";
    let first = fixture.store.change(directory, Action::Automatic).unwrap();
    assert!(first.changed && first.registered && first.managed);
    let second = fixture.store.change(directory, Action::Automatic).unwrap();
    assert!(!second.changed);
    fixture.store.change(directory, Action::Uninstall).unwrap();
    let (restored, state) = fixture.store.read().unwrap();
    assert_eq!(
        restored.unwrap(),
        Text {
            text: original.into(),
            kind: REG_EXPAND_SZ
        }
    );
    assert_eq!(state.owned_directory, None);
}

#[test]
fn native_preexisting_registration_is_never_claimed_and_opt_out_survives_update() {
    let fixture = Fixture::new();
    let directory = "C:\\PowerDock";
    let original = "C:\\Tools;C:\\PowerDock";
    fixture.seed(original, REG_SZ);
    let installed = fixture.store.change(directory, Action::Install).unwrap();
    assert!(installed.registered && !installed.managed && !installed.changed);
    fixture.store.change(directory, Action::Remove).unwrap();
    fixture.store.change(directory, Action::Automatic).unwrap();
    let (path, state) = fixture.store.read().unwrap();
    assert_eq!(
        path.unwrap(),
        Text {
            text: original.into(),
            kind: REG_SZ
        }
    );
    assert!(state.disabled);
}

#[test]
fn native_unsupported_path_value_type_is_rejected_without_replacement() {
    let fixture = Fixture::new();
    fixture.seed("x", REG_DWORD);
    assert!(
        fixture
            .store
            .change("C:\\PowerDock", Action::Install)
            .is_err()
    );
    let environment = key(&fixture.store.environment, false).unwrap().unwrap();
    let mut kind = 0;
    let mut size = 0;
    // SAFETY: the fixture key is live and this probe only requests the value kind and size.
    unsafe {
        assert_eq!(
            RegQueryValueExW(
                environment.0,
                wide("Path").as_ptr(),
                null(),
                &mut kind,
                null_mut(),
                &mut size
            ),
            ERROR_SUCCESS
        );
    }
    assert_eq!(kind, REG_DWORD);
}

#[test]
fn oversized_ownership_metadata_is_rejected_before_changing_path() {
    let fixture = Fixture::new();
    fixture.seed("C:\\Tools", REG_SZ);
    let directory = format!("C:\\{}", "a\\".repeat(15000));
    assert!(fixture.store.change(&directory, Action::Install).is_err());
    assert_eq!(fixture.store.read().unwrap().0.unwrap().text, "C:\\Tools");
}

#[test]
fn global_user_lock_is_stable_and_serializes_separate_threads() {
    let name = user_lock_name().unwrap();
    assert!(name.starts_with("Global\\PowerDock.CommandPath."));
    assert_eq!(name, user_lock_name().unwrap());
    let guard = Lock::acquire().unwrap();
    let (entered, ready) = std::sync::mpsc::channel();
    let (acquired, finished) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        entered.send(()).unwrap();
        let _guard = Lock::acquire().unwrap();
        acquired.send(()).unwrap();
    });
    ready
        .recv_timeout(std::time::Duration::from_secs(2))
        .unwrap();
    assert!(
        finished
            .recv_timeout(std::time::Duration::from_millis(40))
            .is_err()
    );
    drop(guard);
    finished
        .recv_timeout(std::time::Duration::from_secs(2))
        .unwrap();
    thread.join().unwrap();
}
