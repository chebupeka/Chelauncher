use super::*;
use chelauncher_core::{ProfileRepository, SettingsRepository};
use chelauncher_domain::profile::Profile;
use chelauncher_storage::SqliteStore;
use std::time::{Duration, SystemTime};

async fn data() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("old");
    let destination = tmp.path().join("new");
    fs::create_dir_all(source.join("instances/Сборка/minecraft/saves/Мир")).unwrap();
    fs::create_dir_all(source.join("cache/metadata")).unwrap();
    fs::create_dir_all(&destination).unwrap();
    fs::write(
        source.join("instances/Сборка/minecraft/saves/Мир/level.dat"),
        b"data",
    )
    .unwrap();
    fs::write(
        source.join("cache/metadata/version_manifest_v2.json"),
        b"{}",
    )
    .unwrap();
    let store = SqliteStore::open(source.join("state.db"), source.join("instances"))
        .await
        .unwrap();
    let mut settings = SettingsRepository::load(&store).await.unwrap();
    settings.memory_mib = 3584;
    SettingsRepository::save(&store, &settings).await.unwrap();
    let profile = Profile::offline("Alex_123", chrono::Utc::now()).unwrap();
    ProfileRepository::save(&store, &profile).await.unwrap();
    fs::write(source.join("other.txt"), b"stay").unwrap();
    (tmp, source, destination)
}

#[tokio::test]
async fn relocation_verifies_and_switches_only_complete_data() {
    let (_temp, source, folder) = data().await;
    let next = location::target(&source, &source, &folder).unwrap();
    let job = Maintenance::default();
    job.cancelled.store(true, Ordering::Release);
    assert!(location::migrate(&source, &source, &next, true, &job).is_err());
    assert_eq!(location::resolve(&source).unwrap().root, source);
    assert!(!next.exists());
    job.cancelled.store(false, Ordering::Release);
    location::migrate(&source, &source, &next, false, &job).unwrap();
    let paths = location::resolve(&source).unwrap();
    assert_eq!(paths.root, next);
    let reopened = SqliteStore::open(paths.database.clone(), paths.instances.clone())
        .await
        .unwrap();
    let settings = SettingsRepository::load(&reopened).await.unwrap();
    assert_eq!(settings.instances_directory, paths.instances);
    assert_eq!(settings.memory_mib, 3584);
    assert_eq!(
        ProfileRepository::list(&reopened).await.unwrap()[0].nickname,
        "Alex_123"
    );
    assert_eq!(
        fs::read(paths.instances.join("Сборка/minecraft/saves/Мир/level.dat")).unwrap(),
        b"data"
    );
    assert!(source.join("state.db").exists());
    assert!(!next.join("other.txt").exists());
    assert!(location::target(&source, &next, &folder).is_err());
    fs::rename(&next, folder.join("missing")).unwrap();
    assert!(
        location::resolve(&source).is_err(),
        "an absent disk must not boot an empty profile"
    );
}

#[tokio::test]
async fn cleanup_after_move_does_not_remove_unrelated_files() {
    let (_temp, source, folder) = data().await;
    assert!(location::target(&source, &source, &source).is_err());
    let next = location::target(&source, &source, &folder).unwrap();
    location::migrate(&source, &source, &next, true, &Maintenance::default()).unwrap();
    assert!(!source.join("state.db").exists());
    assert_eq!(fs::read(source.join("other.txt")).unwrap(), b"stay");
    assert!(
        next.join("instances/Сборка/minecraft/saves/Мир/level.dat")
            .is_file()
    );
    assert_eq!(location::resolve(&source).unwrap().root, next);
}

#[tokio::test]
async fn maintenance_requires_other_sessions_to_close() {
    let (_temp, source, _folder) = data().await;
    let (_, a) = open(&source).unwrap();
    let (_, b) = open(&source).unwrap();
    assert!(a.exclusive().is_err());
    drop(b);
    a.exclusive().unwrap();
    assert!(open(&source).is_err());
    a.shared();
    open(&source).unwrap();
}

#[tokio::test]
async fn cache_cleanup_only_touches_known_disposable_files() {
    let (_temp, source, _folder) = data().await;
    for dir in ["temp", "logs", "backups/worlds"] {
        fs::create_dir_all(source.join(dir)).unwrap();
    }
    for path in [
        "temp/old.part",
        "logs/old.log",
        "temp/file.jar",
        "backups/worlds/old.tmp",
        "cache/metadata/my.txt",
    ] {
        let file = source.join(path);
        fs::write(&file, b"save").unwrap();
        File::options()
            .write(true)
            .open(file)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(30 * 86400))
            .unwrap();
    }
    fs::write(source.join("temp/live.part"), b"active").unwrap();
    scan::usage(&source, false, false).unwrap();
    assert!(source.join("temp/old.part").exists());
    scan::usage(&source, true, false).unwrap();
    assert!(
        !source
            .join("cache/metadata/version_manifest_v2.json")
            .exists()
    );
    assert!(!source.join("temp/old.part").exists());
    assert!(source.join("logs/old.log").exists());
    scan::usage(&source, true, true).unwrap();
    assert!(!source.join("logs/old.log").exists());
    for path in [
        "temp/file.jar",
        "backups/worlds/old.tmp",
        "cache/metadata/my.txt",
        "temp/live.part",
        "instances/Сборка/minecraft/saves/Мир/level.dat",
    ] {
        assert!(source.join(path).exists(), "{path}");
    }
}

#[tokio::test]
async fn incomplete_or_corrupt_database_never_commits_or_cleans() {
    let (_temp, source, folder) = data().await;
    let next = location::target(&source, &source, &folder).unwrap();
    let job = Maintenance::default();
    let wal = source.join("state.db-wal");
    fs::write(&wal, b"uncommitted").unwrap();
    assert!(location::migrate(&source, &source, &next, true, &job).is_err());
    assert_eq!(fs::read(&wal).unwrap(), b"uncommitted");
    fs::remove_file(wal).unwrap();
    fs::write(source.join("state.db"), b"broken").unwrap();
    assert!(location::migrate(&source, &source, &next, true, &job).is_err());
    assert_eq!(location::resolve(&source).unwrap().root, source);
    assert!(!next.exists());
    assert_eq!(
        fs::read(source.join("instances/Сборка/minecraft/saves/Мир/level.dat")).unwrap(),
        b"data"
    );
    assert_eq!(fs::read(source.join("state.db")).unwrap(), b"broken");
}
