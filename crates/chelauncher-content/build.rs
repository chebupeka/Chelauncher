//! The two reproducible loader jars share the entire run of art assets. Embed it once.
//! Nothing is decompressed or re-packed at install time, even if the ZIP layout changes.
use std::{env, fs, io, path::PathBuf};

const FABRIC: &str = "chelauncher-menu-fabric-1.20.1-0.2.0.jar";
const FORGE: &str = "chelauncher-menu-forge-1.20.1-0.2.0.jar";

fn load(filename: &str) -> io::Result<(Vec<u8>, usize)> {
    let path = PathBuf::from("menu-mod").join(filename);
    println!("cargo:rerun-if-changed={}", path.display());
    let jar = fs::read(&path)?;
    let marker = b"assets/chelauncher_menu/";
    let offset = jar
        .windows(marker.len())
        .position(|w| w == marker)
        .unwrap_or(jar.len());
    Ok((jar, offset))
}

fn main() -> io::Result<()> {
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    let (fabric, fabric_offset) = load(FABRIC)?;
    let (forge, forge_offset) = load(FORGE)?;
    // Only the bytes that actually match can be shared. A changed order just shortens this run.
    let assets = &fabric[fabric_offset..];
    let len = assets
        .iter()
        .zip(&forge[forge_offset..])
        .take_while(|(left, right)| left == right)
        .count();
    fs::write(out.join("menu-assets"), &assets[..len])?;
    for (name, filename, data, start) in [
        ("fabric", FABRIC, fabric, fabric_offset),
        ("forge", FORGE, forge, forge_offset),
    ] {
        println!("cargo:rustc-env=MENU_{}={filename}", name.to_uppercase());
        fs::write(out.join(format!("menu-{name}-head")), &data[..start])?;
        fs::write(out.join(format!("menu-{name}-tail")), &data[start + len..])?;
    }
    Ok(())
}
