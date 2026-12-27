//! Exercise the real Tauri argument decoder, handlers and `SQLite` store together.
//! No default data directories, external services, windows or game processes.
use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::io::{Cursor, Write};
use tauri::{
    WebviewWindowBuilder,
    ipc::{CallbackFn, InvokeBody},
    test::{INVOKE_KEY, get_ipc_response, mock_builder, mock_context, noop_assets},
    webview::InvokeRequest,
};
use uuid::Uuid;
use zip::{ZipWriter, write::SimpleFileOptions};

fn fixture_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let mut zip = ZipWriter::new(std::fs::File::create(path).unwrap());
    for (name, data) in entries {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap();
}

fn image_data(width: u32, height: u32, format: image::ImageFormat) -> Vec<u8> {
    let mut output = Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(width, height)
        .write_to(&mut output, format)
        .unwrap();
    output.into_inner()
}

#[test]
fn desktop_commands_share_one_isolated_library() {
    let tmp = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_root(tmp.path().join("data"));
    let state = tauri::async_runtime::block_on(initialize(paths.clone())).unwrap();
    let pack_path = tmp.path().join("sample.mrpack");
    fixture_zip(&pack_path,&[
        ("modrinth.index.json",br#"{"game":"minecraft","formatVersion":1,"name":"Desktop QA","versionId":"v1","dependencies":{"minecraft":"1.21.1","fabric-loader":"0.16.0"},"files":[]}"#),
        ("overrides/config/sample.json",br#"{"a":1}"#),
    ]);
    let pack =
        tauri::async_runtime::block_on(state.content_installer.import_mrpack(pack_path, false))
            .unwrap();
    let id = pack.id;
    let original = together::runtime::directory(&state, &pack, together::Mode::Microsoft).unwrap();
    let offline = together::runtime::directory(&state, &pack, together::Mode::default()).unwrap();
    assert!(original.starts_with(paths.root.join("together")));
    assert!(offline.starts_with(paths.root.join("together-offline")));
    assert_ne!(original, offline);
    let game = paths.instances.join(&pack.directory_name).join("minecraft");
    assert!(game.join("config/sample.json").is_file());
    std::fs::create_dir_all(game.join("saves/Example")).unwrap();
    std::fs::write(game.join("saves/Example/level.dat"), b"fixture").unwrap();
    let original = "renderDistance:16\r\nsimulationDistance:12\r\nunknown:key\r\n";
    std::fs::write(game.join("options.txt"), original).unwrap();
    let test_app = mock_builder()
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            create_offline_profile,
            list_instances,
            get_settings,
            mod_inventory,
            set_profile_skin,
            get_profile_skin,
            covers::pack_cover,
            covers::set_pack_cover,
            mod_tools::install_local_jars,
            mod_tools::duplicate_jars,
            mod_tools::batch_mods,
            tuning::video_options,
            tuning::set_pack_runtime,
            benchmark::benchmark_worlds,
            together::together_preview,
            together::start_together,
            together::together_networks,
            together::rooms::share_together,
            together::rooms::invite_together,
            together::rooms::revoke_together,
            together::rooms::join_together,
            together::stop_together,
            together::together_status,
        ])
        .build(mock_context(noop_assets()))
        .unwrap();
    let view = WebviewWindowBuilder::new(&test_app, "main", tauri::WebviewUrl::default())
        .build()
        .unwrap();
    let call = |cmd: &str, body: Value| {
        get_ipc_response(
            &view,
            InvokeRequest {
                cmd: cmd.into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: if cfg!(any(windows, target_os = "android")) {
                    "http://tauri.localhost"
                } else {
                    "tauri://localhost"
                }
                .parse()
                .unwrap(),
                body: InvokeBody::Json(body),
                headers: tauri::http::HeaderMap::new(),
                invoke_key: INVOKE_KEY.to_owned(),
            },
        )
        .map(|body| body.deserialize::<Value>().unwrap())
    };
    verify_pack_settings(&call, id, &game, original);
    verify_appearance(&call, id);
    verify_mod_actions(&call, id, tmp.path(), &paths);
    check_guest_without_host(&call, id, &paths);
    assert_eq!(
        std::fs::read(game.join("saves/Example/level.dat")).unwrap(),
        b"fixture"
    );
}

fn verify_pack_settings(
    call: &impl Fn(&str, Value) -> std::result::Result<Value, Value>,
    id: Uuid,
    game: &Path,
    original: &str,
) {
    let items = call("list_instances", json!({})).unwrap();
    assert_eq!(items[0]["id"], json!(id));
    let target = json!({"instanceId":id});
    let settings = call("get_settings", json!({})).unwrap();
    let edited = call(
        "set_pack_runtime",
        json!({"instanceId":id,"memory":3584,"java":null,"args":["-Ddemo=yes"]}),
    )
    .unwrap();
    assert_eq!(edited["overrides"]["memoryMib"], 3584);
    assert!(
        call(
            "set_pack_runtime",
            json!({"instanceId":id,"memory":64,"java":null,"args":[]})
        )
        .is_err()
    );
    assert_eq!(call("get_settings", json!({})).unwrap(), settings);

    let video = call(
        "video_options",
        json!({"target":target,"restore":false,"desired":null,"expected":null}),
    )
    .unwrap();
    assert_eq!(video["current"]["renderDistance"], "16");
    call("video_options",json!({"target":target,"restore":false,"desired":{"renderDistance":"8"},"expected":video["current"]})).unwrap();
    assert!(call("video_options",json!({"target":target,"restore":false,"desired":{"renderDistance":"6"},"expected":video["current"]})).is_err());
    call(
        "video_options",
        json!({"target":target,"restore":true,"desired":null,"expected":null}),
    )
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(game.join("options.txt")).unwrap(),
        original
    );
    assert_eq!(
        call("benchmark_worlds", json!({"target":target})).unwrap(),
        json!(["Example"])
    );
    assert_eq!(
        call(
            "benchmark_worlds",
            json!({"target":{"loaderType":"VANILLA","minecraftVersion":"1.21.1"}})
        )
        .unwrap(),
        json!([])
    );
}

fn verify_appearance(call: &impl Fn(&str, Value) -> std::result::Result<Value, Value>, id: Uuid) {
    let target = json!({"instanceId":id});
    let cover = STANDARD.encode(image_data(1280, 720, image::ImageFormat::Jpeg));
    call("set_pack_cover", json!({"instanceId":id,"jpeg":cover})).unwrap();
    assert_eq!(
        call("pack_cover", target.clone()).unwrap(),
        format!("data:image/jpeg;base64,{cover}")
    );
    call("set_pack_cover", json!({"instanceId":id,"jpeg":null})).unwrap();
    assert!(call("pack_cover", target.clone()).unwrap().is_null());
    let owner = call("create_offline_profile", json!({"nickname":"DesktopTest"})).unwrap();
    let png = image_data(64, 64, image::ImageFormat::Png);
    let skin = call(
        "set_profile_skin",
        json!({"profileId":owner["profileId"],"png":png,"model":"SLIM"}),
    )
    .unwrap();
    assert_eq!(skin["skinModel"], "SLIM");
    assert_eq!(
        call("get_profile_skin", json!({"profileId":owner["profileId"]})).unwrap(),
        json!(png)
    );
}

fn verify_mod_actions(
    call: &impl Fn(&str, Value) -> std::result::Result<Value, Value>,
    id: Uuid,
    tmp: &Path,
    paths: &AppPaths,
) {
    let target = json!({"instanceId":id});
    let jar = tmp.join("client.jar");
    fixture_zip(&jar,&[("fabric.mod.json",br#"{"schemaVersion":1,"id":"demo_client","name":"Demo","version":"1.0.0","environment":"client"}"#)]);
    let installed = call("install_local_jars", json!({"instanceId":id,"files":[jar]})).unwrap();
    let inventory = call("mod_inventory", target.clone()).unwrap();
    assert!(inventory[0]["sizeBytes"].as_u64().unwrap() > 0);
    assert_eq!(call("duplicate_jars", target.clone()).unwrap(), json!([]));
    let preview = call("together_preview", json!({"instanceId":id,"omit":[]})).unwrap();
    assert_eq!(preview["plan"]["files"][0]["included"], false);
    let error = call(
        "start_together",
        json!({"options":{
            "instanceId":id,"omit":[],"stamp":preview["stamp"],"port":25565,
            "address":"127.0.0.1","players":4,"memoryMib":2048,"acceptEula":false
        }}),
    )
    .unwrap_err();
    assert!(
        error["technicalDetails"]
            .as_str()
            .unwrap_or("")
            .contains("EULA"),
        "{error}"
    );
    assert_eq!(call("together_status", json!({})).unwrap()["active"], false);
    assert!(!paths.root.join("together").exists());
    let ids = json!([installed["managedMods"][0]["id"]]);
    let disabled = call(
        "batch_mods",
        json!({"instanceId":id,"ids":ids,"remove":false}),
    )
    .unwrap();
    assert_eq!(disabled["managedMods"][0]["enabled"], false);
    let removed = call(
        "batch_mods",
        json!({"instanceId":id,"ids":ids,"remove":true}),
    )
    .unwrap();
    assert_eq!(removed["managedMods"], json!([]));
    assert_eq!(removed["overrides"]["memoryMib"], 3584);
}

fn check_guest_without_host(
    call: &impl Fn(&str, Value) -> std::result::Result<Value, Value>,
    id: Uuid,
    paths: &AppPaths,
) {
    let before = call("together_status", json!({})).unwrap();
    assert_eq!(before["mode"], "offline");
    let guest = call("create_offline_profile", json!({"nickname":"GuestTest"})).unwrap();
    for address in [Value::Null, json!("127.0.0.1"), json!("0.0.0.0")] {
        assert!(
            call(
                "share_together",
                json!({"sessionId":Uuid::new_v4(),"address":address})
            )
            .is_err()
        );
    }
    for cmd in ["invite_together", "revoke_together"] {
        let error = call(
            cmd,
            json!({"sessionId":Uuid::new_v4(),"nickname":"GuestTest"}),
        )
        .unwrap_err();
        assert!(
            error["technicalDetails"]
                .as_str()
                .unwrap_or("")
                .contains("офлайн-комнату"),
            "{error}"
        );
    }
    call(
        "join_together",
        json!({"instanceId":id,"profileId":guest["profileId"],"code":"CT1-test"}),
    )
    .unwrap();
    for _ in 0..100 {
        let status = call("together_status", json!({})).unwrap();
        if status["active"] == false {
            assert_eq!(status["role"], "guest");
            assert!(
                status["error"]
                    .as_str()
                    .unwrap_or("")
                    .contains("приглашение"),
                "{status}"
            );
            assert_eq!(status["nickname"], "GuestTest");
            assert!(!status.to_string().contains("CT1-test"));
            assert!(!paths.root.join("together").exists());
            assert!(!paths.root.join("together-offline").exists());
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    panic!("invalid invitation was not rejected");
}
