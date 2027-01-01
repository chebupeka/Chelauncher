use super::*;
use std::fs;
use std::io::Write;
use zip::{ZipWriter, write::SimpleFileOptions};

fn library() -> (tempfile::TempDir, Worlds) {
    let tmp = tempfile::tempdir().unwrap();
    let w = Worlds::from_game(tmp.path(), &tmp.path().join("play"), None);
    let game = w.folder.join("Дом");
    fs::create_dir_all(game.join("region")).unwrap();
    fs::write(game.join("level.dat"), b"minecraft").unwrap();
    fs::write(game.join("region/r.0.0.mca"), b"terrain").unwrap();
    fs::write(game.join("session.lock"), b"lock").unwrap();
    (tmp, w)
}

#[test]
fn automatic_rolls_only_after_success_and_restore_does_not_replace_original() {
    let (_tmp, w) = library();
    let token = CancellationToken::new();
    let source = w.folder.join("Дом/level.dat");
    assert_eq!(w.capture(true, &token).unwrap(), 1);
    assert_eq!(w.capture(true, &token).unwrap(), 0);
    w.capture(false, &token).unwrap();
    let manual = w
        .list()
        .unwrap()
        .into_iter()
        .find(|r| !r.automatic)
        .unwrap();
    for n in 1..=4 {
        fs::write(&source, format!("new-{n}")).unwrap();
        w.capture(true, &token).unwrap();
    }
    assert_eq!(w.list().unwrap().len(), 4);
    let name = w.restore(manual.id).unwrap();
    let copy = w.folder.join(name);
    assert_eq!(fs::read(copy.join("level.dat")).unwrap(), b"minecraft");
    assert_eq!(fs::read(copy.join("region/r.0.0.mca")).unwrap(), b"terrain");
    assert_eq!(fs::read(&source).unwrap(), b"new-4");
    assert!(!copy.join("session.lock").exists());
    token.cancel();
    assert!(w.capture(true, &token).is_err());
    assert_eq!(w.list().unwrap().len(), 4);
}

#[test]
fn portable_room_transfer_and_replacement() {
    let (tmp, w) = library();
    w.capture(false, &CancellationToken::new()).unwrap();
    let file = tmp.path().join("friend.zip");
    let id = w.list().unwrap()[0].id;
    w.export(id, &file).unwrap();
    assert!(w.export(id, &file).is_err());
    let server = Worlds::from_room(tmp.path(), &tmp.path().join("host"), Uuid::new_v4(), true);
    server.install(&file, true, "Friend").unwrap();
    let level = server.folder.join("world/level.dat");
    assert_eq!(fs::read(&level).unwrap(), b"minecraft");
    fs::write(&level, b"old").unwrap();
    server.install(&file, true, "Friend").unwrap();
    assert_eq!(fs::read(&level).unwrap(), b"minecraft");
    let backup = server.list().unwrap();
    assert_eq!(backup.len(), 1);
    server.restore(backup[0].id).unwrap();
    assert_eq!(fs::read(&level).unwrap(), b"old");
    assert!(server.restore(id).is_err());
}

#[test]
fn rejects_stale_copy_corruption_and_locked_world() {
    let (_tmp, w) = library();
    let token = CancellationToken::new();
    {
        let _lock = archive::lock(&w.folder.join("Дом")).unwrap();
        assert!(w.capture(false, &token).is_err());
    }
    w.capture(false, &token).unwrap();
    let id = w.list().unwrap()[0].id;
    let path = w
        .root
        .join("backups/worlds")
        .join(id.to_string())
        .join("world.zip");
    let mut broken = fs::read(&path).unwrap();
    broken[0] ^= 1;
    fs::write(&path, broken).unwrap();
    assert!(w.restore(id).is_err());
    assert_eq!(w.capture(true, &token).unwrap(), 1);
    assert_eq!(w.list().unwrap().len(), 2);
    assert_eq!(fs::read_dir(&w.folder).unwrap().count(), 1);
}

#[test]
fn rejects_unsafe_or_incomplete_external_archives_before_writing() {
    let (tmp, w) = library();
    for name in [
        "world/../bad",
        "world/C:/x",
        "world/COM1.foo",
        "world/Mods/a.JaR",
        "world/test.js",
        "world/LEVEL.dat",
        "world/foo\\bar",
        "server.properties",
    ] {
        let file = tmp.path().join("bad.zip");
        let mut zip = ZipWriter::new(fs::File::create(&file).unwrap());
        for key in ["world/level.dat", name] {
            zip.start_file(key, SimpleFileOptions::default()).unwrap();
            zip.write_all(b"test").unwrap();
        }
        zip.finish().unwrap();
        assert!(w.install(&file, true, "Friend").is_err(), "{name}");
    }
    assert_eq!(fs::read_dir(&w.folder).unwrap().count(), 1);
}
