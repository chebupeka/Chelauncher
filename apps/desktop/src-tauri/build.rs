use std::{env, fs, path::PathBuf};

fn main() {
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("build output directory"));
    println!("cargo:rerun-if-env-changed=CHELAUNCHER_PUBLIC_BUILD");
    let public_build = env::var("CHELAUNCHER_PUBLIC_BUILD").as_deref() == Ok("1");
    // Generate directly into ignored build output, without logging the credentials.
    for (variable, file, constant) in [
        (
            "CHELAUNCHER_CURSEFORGE_API_KEY",
            ".env.curseforge",
            "BUNDLED_CURSEFORGE_API_KEY",
        ),
        (
            "CHELAUNCHER_OPENROUTER_API_KEY",
            ".env.openrouter",
            "BUNDLED_OPENROUTER_API_KEY",
        ),
    ] {
        let value = if public_build {
            "None".to_owned()
        } else {
            bundled_key(variable, file).map_or_else(
                || "None".to_owned(),
                |value| format!("Some({:?})", value.trim()),
            )
        };
        fs::write(
            output.join(format!("{}.rs", constant.to_ascii_lowercase())),
            format!("const {constant}: Option<&str> = {value};\n"),
        )
        .expect("write bundled credential");
    }
    tauri_build::build();
}

fn bundled_key(variable: &str, file: &str) -> Option<String> {
    println!("cargo:rerun-if-env-changed={variable}");
    let key_file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .join(file);
    println!("cargo:rerun-if-changed={}", key_file.display());
    env::var(variable)
        .ok()
        .or_else(|| {
            fs::read_to_string(&key_file).ok().and_then(|contents| {
                contents.lines().find_map(|line| {
                    line.trim()
                        .strip_prefix(&format!("{variable}="))
                        .map(str::to_owned)
                })
            })
        })
        .filter(|value| !value.trim().is_empty())
}
