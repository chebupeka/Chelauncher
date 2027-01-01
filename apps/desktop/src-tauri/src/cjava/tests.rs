use super::*;
use chelauncher_domain::instance::LoaderType;

#[test]
fn profiles_are_separate_and_opt_in() {
    let root = tempfile::tempdir().unwrap();
    let quick = |name: &str| Target::Quick {
        minecraft_version: name.into(),
        loader_type: LoaderType::Vanilla,
    };
    let file = path(root.path(), &quick("1.21.1"), true).unwrap();
    let mut profile = load(&file).unwrap();
    assert!(!profile.options.enabled(Feature::Active));
    profile.options.features.insert(Feature::Active);
    save(&file, &profile).unwrap();
    assert!(load(&file).unwrap().options.enabled(Feature::Active));
    let other = path(root.path(), &quick("26.3"), true).unwrap();
    assert!(!load(&other).unwrap().options.enabled(Feature::Active));
    assert_ne!(other, file);
    assert!(supported("26.3") && supported("1.21.1") && supported("1.18"));
    assert!(!supported("1.16.5") && !supported("1.21.1.9"));
    profile.options.goal = 7;
    assert!(profile.options.validate().is_err());
    profile.options.goal = 144;
    profile.options.cpu_limit = 1;
    assert!(profile.options.validate().is_err());
}

#[cfg(windows)]
#[tokio::test]
async fn built_in_display_hides_unknown_sensors() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("Display.exe");
    write_atomic(&file, DISPLAY).unwrap();
    let status = tokio::process::Command::new(file)
        .arg("--self-check")
        .creation_flags(0x0800_0000)
        .kill_on_drop(true)
        .status()
        .await
        .unwrap();
    assert!(status.success());
}
