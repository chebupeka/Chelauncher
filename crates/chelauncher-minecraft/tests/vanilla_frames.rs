//! Integration check for the packaged agent and the production process runner.
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

use chelauncher_core::ProcessRunner;
use chelauncher_domain::{
    launch::{FrameMeasurement, FrameStats, LaunchPlan, VanillaFeatures},
    settings::VanillaMode,
};
use chelauncher_minecraft::java_agent_path;
use chelauncher_platform::TokioProcessRunner;
use tokio_util::sync::CancellationToken;

fn prepare_fixture(work: &Path) -> PathBuf {
    let compiler = PathBuf::from(env::var_os("JAVA_HOME").expect("point JAVA_HOME at JDK 25"))
        .join("bin")
        .join(format!("javac{}", env::consts::EXE_SUFFIX));
    let source = include_bytes!(
        "../../../mods/vanilla-optimizer/test/dev/chelauncher/vanilla/FrameWriterTest.java"
    );
    let agent = work.parent().unwrap().join("runtime agent.jar");
    fs::create_dir_all(work).unwrap();
    fs::write(&agent, include_bytes!("../optimizer/vanilla-optimizer.jar")).unwrap();
    fs::write(work.join("FrameWriterTest.java"), source).unwrap();
    let relative = java_agent_path(&agent, work).unwrap();
    assert!(relative.is_relative());
    let result = Command::new(compiler)
        .current_dir(work)
        .args(["--release", "8", "-Xlint:-options", "-proc:none", "-cp"])
        .arg(&relative)
        .args(["-d", ".", "FrameWriterTest.java"])
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    relative
}

#[tokio::test]
#[ignore = "requires JAVA_HOME with JDK 25 and CHELAUNCHER_TEST_JAVA with a Java 8+ executable"]
async fn packaged_agent_and_process_runner_round_trip_frame_reports() {
    let executable = PathBuf::from(env::var_os("CHELAUNCHER_TEST_JAVA").unwrap());
    let temp = tempfile::tempdir().unwrap();
    let work = temp.path().join("проверка = Java").join("game");
    let agent = prepare_fixture(&work);
    let logs = temp.path().join("журналы 用户");
    let runner = TokioProcessRunner::new(logs.clone());
    let expected = FrameStats {
        frame_count: 600,
        duration_ms: 6000,
        average_fps: 100.0,
        p95_ms: 10.0,
        p99_ms: 10.0,
        over50_ms: 0,
        over100_ms: 0,
    };
    for (mode, measurement) in [
        (VanillaMode::Legacy, FrameMeasurement::Active),
        (VanillaMode::Cjava, FrameMeasurement::Disabled),
        (VanillaMode::Cjava, FrameMeasurement::Active),
        (VanillaMode::Cjava, FrameMeasurement::Disabled),
    ] {
        let render_agent = mode == VanillaMode::Cjava;
        let action = if render_agent { "optimize" } else { "measure" };
        let plan = LaunchPlan {
            java_executable: executable.clone(),
            jvm_args: vec![
                "-Xmx128M".into(),
                "-Xverify:all".into(),
                format!("-javaagent:{}=1.21.1,{action}", agent.display()),
            ],
            classpath: vec![".".into()],
            main_class: "dev.chelauncher.vanilla.FrameWriterTest".into(),
            game_args: Vec::new(),
            environment: std::collections::BTreeMap::new(),
            working_directory: work.clone(),
            redacted_argument_indexes: Vec::new(),
            vanilla: VanillaFeatures {
                mode: Some(mode),
                measurement,
                render_agent,
                lwjgl_fix: false,
            },
        };
        let exit = runner.run(&plan, CancellationToken::new()).await.unwrap();
        assert!(exit.success, "{exit:?}");
        assert_eq!(exit.vanilla, plan.vanilla);
        assert_eq!(
            exit.frame_stats.as_ref(),
            plan.vanilla.measure_frames().then_some(&expected)
        );
        let directory = logs.join("minecraft").join("проверка = Java");
        assert!(fs::read_dir(directory).unwrap().all(|file| {
            !file
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("frames-")
        }));
    }
}
