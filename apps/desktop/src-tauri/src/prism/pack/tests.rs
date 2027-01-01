use super::*;

/// Optional local integration run. Never opens a real instance or its options.
/// The output can be used as the game directory for a separate offline menu test.
#[test]
#[ignore = "needs a local client and an unused scratch directory"]
fn installed_client() {
    let root = std::path::PathBuf::from(std::env::var_os("PRISM_TEST_ROOT").unwrap());
    let scratch = std::path::PathBuf::from(std::env::var_os("PRISM_TEST_SCRATCH").unwrap());
    let id = std::env::var("PRISM_TEST_VERSION").unwrap();
    let theme = match std::env::var("PRISM_TEST_THEME").as_deref() {
        Ok("A") => Theme::A,
        Ok("B") => Theme::B,
        Ok("C") | Err(_) => Theme::C,
        _ => panic!("PRISM_TEST_THEME must be A, B or C"),
    };
    assert!(component(&id));
    let format = Format::read(&root, &id)
        .unwrap()
        .expect("client has a title background");
    fs::create_dir(&scratch).unwrap();
    let client = scratch.join("minecraft/versions").join(&id);
    fs::create_dir_all(&client).unwrap();
    fs::copy(
        root.join("minecraft/versions")
            .join(&id)
            .join(format!("{id}.jar")),
        client.join(format!("{id}.jar")),
    )
    .unwrap();
    let game = scratch.join("game");
    fs::create_dir(&game).unwrap();
    for _ in 0..2 {
        assert_eq!(
            set(&scratch, &game, &id, Some(theme)).unwrap(),
            Some(format)
        );
    }
    let active = apply(&scratch, &game, &id, Mode::Panorama(theme));
    assert_eq!(active.is_some(), format.dark_splash);
    if active.is_some() {
        fs::copy(
            game.join("options.txt"),
            scratch.join("options-during-launch.txt"),
        )
        .unwrap();
    }
    drop(active);
    let archive = File::open(game.join("resourcepacks").join(NAME)).unwrap();
    let mut zip = ZipArchive::new(archive).unwrap();
    let meta: Value = serde_json::from_reader(zip.by_name("pack.mcmeta").unwrap()).unwrap();
    assert_eq!(meta, format.metadata());
    let face = if format.overlay { "overlay" } else { "0" };
    let mut art = vec![];
    zip.by_name(&format!("{BACKGROUND}panorama_{face}.png"))
        .unwrap()
        .read_to_end(&mut art)
        .unwrap();
    assert_eq!(art.as_slice(), background(theme, format.overlay));
    println!("{id} {theme:?} {format:?}");
}

fn make_client(root: &Path, id: &str, version: Option<&Value>, overlay: bool) {
    let dir = root.join("minecraft/versions").join(id);
    fs::create_dir_all(&dir).unwrap();
    let mut jar = ZipWriter::new(File::create(dir.join(format!("{id}.jar"))).unwrap());
    let opts = SimpleFileOptions::default();
    if let Some(version) = version {
        jar.start_file("version.json", opts).unwrap();
        jar.write_all(version.to_string().as_bytes()).unwrap();
    }
    let file = if overlay { "overlay" } else { "0" };
    jar.start_file(format!("{BACKGROUND}panorama_{file}.png"), opts)
        .unwrap();
    jar.finish().unwrap();
}

#[test]
fn format_comes_from_the_installed_client_including_minor_numbers() {
    let old = Format::from_manifest(&json!({"pack_version":{"resource":15}}), true).unwrap();
    assert_eq!(old.metadata()["pack"]["pack_format"], 15);
    let new = Format::from_manifest(
        &json!({"pack_version":{"resource_major":97,"resource_minor":1}}),
        true,
    )
    .unwrap();
    assert_eq!(new.metadata()["pack"]["min_format"], json!([97, 1]));
    assert_eq!(new.metadata()["pack"]["max_format"], json!([97, 1]));
    assert!(new.metadata()["pack"].get("pack_format").is_none());
    assert_eq!(Format::legacy("1.12.2", false).unwrap().pack_id(), NAME);
    assert!(Format::legacy("1.5.2", false).is_none());
    assert!(Format::legacy("26.4", true).is_none());
}

#[test]
fn keeps_other_settings_and_packs_and_does_not_duplicate_on_relaunch() {
    let old = "lang:ru_ru\r\nresourcePacks:[\"vanilla\",\"file/Звёзды.zip\",\"file/b.zip\"]\r\nvolume:0.3";
    let id = format!("file/{NAME}");
    let selected = options(old, Some(&id)).unwrap();
    assert!(selected.contains(&format!("\"vanilla\",\"{id}\",\"file/Звёзды.zip\"")));
    assert_eq!(options(&selected, Some(&id)).unwrap(), selected);
    assert_eq!(options(&selected, None).unwrap(), old);
    assert_eq!(options("lang:ru_ru", None).unwrap(), "lang:ru_ru");
    assert_eq!(
        options("", Some(NAME)).unwrap(),
        format!("resourcePacks:[\"{NAME}\"]\n")
    );
    assert!(options("resourcePacks:[", Some(NAME)).is_err());
    assert!(options("resourcePacks:[]\nresourcePacks:[]", None).is_err());
}

#[test]
fn switching_illustrations_preserves_pack_order_and_updates_both_layouts() {
    for overlay in [true, false] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let game = root.join("game");
        fs::create_dir(&game).unwrap();
        make_client(
            root,
            "1.20.1",
            Some(&json!({"pack_version":{"resource":15}})),
            overlay,
        );
        let settings = game.join("options.txt");
        let initial = "lang:ru_ru\nresourcePacks:[\"vanilla\",\"file/mine.zip\"]\n";
        fs::write(&settings, initial).unwrap();
        let expected = options(initial, Some(&format!("file/{NAME}"))).unwrap();
        let face = if overlay { "overlay" } else { "0" };
        let path = format!("{BACKGROUND}panorama_{face}.png");
        let mut previous = Vec::new();
        for theme in [Theme::C, Theme::A, Theme::B, Theme::C] {
            set(root, &game, "1.20.1", Some(theme)).unwrap().unwrap();
            assert_eq!(fs::read_to_string(&settings).unwrap(), expected);
            let pack = File::open(game.join("resourcepacks").join(NAME)).unwrap();
            let mut archive = ZipArchive::new(pack).unwrap();
            let mut art = vec![];
            archive
                .by_name(&path)
                .unwrap()
                .read_to_end(&mut art)
                .unwrap();
            assert_eq!(art.as_slice(), background(theme, overlay));
            assert_ne!(art, previous);
            previous = art;
        }
        set(root, &game, "1.20.1", None).unwrap();
        assert_eq!(fs::read_to_string(&settings).unwrap(), initial);
    }
}

#[test]
fn modern_keys_are_independent_and_leave_the_widget_sheet_alone() {
    let format = Format {
        major: 34,
        minor: 0,
        overlay: true,
        separate_buttons: true,
        dark_splash: true,
    };
    let mut zip = ZipArchive::new(Cursor::new(format.encode(Theme::C).unwrap())).unwrap();
    assert_eq!(zip.len(), 14);
    for (name, image) in KEYS {
        let path = format!("{BUTTON}{name}.png");
        assert_eq!(zip.by_name(&path).unwrap().size(), image.len() as u64);
        assert!(zip.index_for_name(&format!("{path}.mcmeta")).is_some());
    }
    assert!(
        zip.index_for_name("assets/minecraft/textures/gui/widgets.png")
            .is_none()
    );
}

#[test]
fn writes_only_own_art_and_preserves_a_foreign_pack() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let game = root.join("instances/test/minecraft");
    fs::create_dir_all(&game).unwrap();
    make_client(
        root,
        "1.21.1",
        Some(&json!({"pack_version":{"resource":34}})),
        true,
    );
    let file = game.join("resourcepacks").join(NAME);
    let settings = game.join("options.txt");
    fs::write(&settings, "lang:ru_ru\nresourcePacks:[]\n").unwrap();
    assert!(
        set(root, &game, "1.21.1", Some(Theme::C))
            .unwrap()
            .is_some()
    );
    let bytes = fs::read(&file).unwrap();
    let mut zip = ZipArchive::new(Cursor::new(&bytes)).unwrap();
    assert_eq!(zip.len(), 8);
    assert_eq!(zip.comment(), OWNER);
    let name = format!("{BACKGROUND}panorama_overlay.png");
    assert_eq!(zip.by_name(&name).unwrap().size(), MENU.len() as u64);
    assert!(
        set(root, &game, "1.21.1", Some(Theme::C))
            .unwrap()
            .is_some()
    );
    assert_eq!(bytes, fs::read(&file).unwrap());
    assert!(set(root, &game, "1.21.1", None).unwrap().is_none());
    assert_eq!(
        fs::read_to_string(&settings).unwrap(),
        "lang:ru_ru\nresourcePacks:[]\n"
    );
    fs::write(&file, b"another user's pack").unwrap();
    assert!(set(root, &game, "1.21.1", Some(Theme::C)).is_err());
    assert_eq!(fs::read(&file).unwrap(), b"another user's pack");
    assert_eq!(
        fs::read_to_string(&settings).unwrap(),
        "lang:ru_ru\nresourcePacks:[]\n"
    );
}

#[test]
fn forge_darkens_its_early_window_without_installing_a_second_background() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let game = root.join("game");
    fs::create_dir(&game).unwrap();
    let file = game.join("options.txt");
    let prism = || apply(root, &game, "1.20.1", Mode::ForgeSplash).unwrap();
    assert!(apply(root, &game, "1.20.1", Mode::Off).is_none());
    assert!(!file.exists());
    let session = prism();
    assert!(!game.join("resourcepacks").exists());
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        format!("{SPLASH}true\n")
    );
    drop(session);
    assert!(!file.exists());

    let session = prism();
    fs::write(&file, format!("{SPLASH}true\nlang:ru_ru\n")).unwrap();
    drop(session);
    assert_eq!(fs::read_to_string(&file).unwrap(), "lang:ru_ru\n");

    fs::write(&file, format!("{SPLASH}false\nlang:ru_ru\n")).unwrap();
    let session = prism();
    assert!(
        fs::read_to_string(&file)
            .unwrap()
            .starts_with(&format!("{SPLASH}true"))
    );
    drop(session);
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        format!("{SPLASH}false\nlang:ru_ru\n")
    );
}

#[test]
fn temporary_dark_splash_preserves_changes_and_user_preferences() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let game = root.join("game");
    fs::create_dir(&game).unwrap();
    let file = game.join("options.txt");
    for before in [
        "lang:ru_ru",
        "lang:ru_ru\r\ndarkMojangStudiosBackground:false\r\n",
    ] {
        fs::write(&file, before).unwrap();
        let session = DarkSplash::enable(root, &game).unwrap();
        let current = fs::read_to_string(&file).unwrap();
        assert!(current.contains("darkMojangStudiosBackground:true"));
        fs::write(&file, current.replace("ru_ru", "en_us")).unwrap();
        drop(session);
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            before.replace("ru_ru", "en_us")
        );
    }
    for line in ["true", "custom", "false\ndarkMojangStudiosBackground:false"] {
        let before = format!("{SPLASH}{line}\n");
        fs::write(&file, &before).unwrap();
        assert!(DarkSplash::enable(root, &game).is_none());
        assert_eq!(fs::read_to_string(&file).unwrap(), before);
    }
}

#[test]
fn unsupported_or_malformed_games_are_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let game = root.join("play");
    fs::create_dir_all(&game).unwrap();
    make_client(root, "b1.7.3", None, false);
    assert!(
        set(root, &game, "b1.7.3", Some(Theme::C))
            .unwrap()
            .is_none()
    );
    assert!(
        set(root, &game, "../bad", Some(Theme::C))
            .unwrap()
            .is_none()
    );
    assert_eq!(fs::read_dir(&game).unwrap().count(), 0);
    make_client(root, "1.8.9", None, false);
    fs::write(game.join("options.txt"), "resourcePacks:[broken").unwrap();
    assert!(set(root, &game, "1.8.9", Some(Theme::C)).is_err());
    assert_eq!(fs::read_dir(&game).unwrap().count(), 1);
    fs::write(game.join("options.txt"), "resourcePacks:[]").unwrap();
    assert!(set(root, &game, "1.8.9", Some(Theme::C)).unwrap().is_some());
    let file = File::open(game.join("resourcepacks").join(NAME)).unwrap();
    let mut zip = ZipArchive::new(file).unwrap();
    assert_eq!(zip.len(), 7);
    assert_eq!(
        zip.by_name(&format!("{BACKGROUND}panorama_0.png"))
            .unwrap()
            .size(),
        LEGACY.len() as u64
    );
}
