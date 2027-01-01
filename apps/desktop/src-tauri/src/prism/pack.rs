//! A menu resource pack, scoped to this game's own directory.
//! Only the launcher-owned entry is managed. User packs retain their order and
//! precedence. Existing opaque files and unsupported clients are left untouched.
use std::{
    fs::{self, File},
    io::{Cursor, ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

use chelauncher_domain::Result;
use serde_json::{Value, json};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

use super::Theme;
use crate::{
    library_fs::{component, directory},
    tuning::{conflict, io, read_bounded, regular, write_atomic},
};

const NAME: &str = "Chelauncher-Prism.zip";
const OWNER: &[u8] = b"Chelauncher:Prism";
const MENU: &[u8] = include_bytes!("../../assets/prism/vanilla.png");
const SKY: &[u8] = include_bytes!("../../assets/prism/sky.png");
const LEGACY: &[u8] = include_bytes!("../../assets/prism/legacy.png");
fn background(theme: Theme, overlay: bool) -> &'static [u8] {
    match (theme, overlay) {
        (Theme::A, true) => include_bytes!("../../assets/prism/vanilla_a.png"),
        (Theme::A, false) => include_bytes!("../../assets/prism/legacy_a.png"),
        (Theme::B, true) => include_bytes!("../../assets/prism/vanilla_b.png"),
        (Theme::B, false) => include_bytes!("../../assets/prism/legacy_b.png"),
        (Theme::C, true) => MENU,
        (Theme::C, false) => LEGACY,
    }
}
const BACKGROUND: &str = "assets/minecraft/textures/gui/title/background/";
const BUTTON: &str = "assets/minecraft/textures/gui/sprites/widget/";
const KEYS: [(&str, &[u8]); 3] = [
    ("button", include_bytes!("../../assets/prism/button.png")),
    (
        "button_highlighted",
        include_bytes!("../../assets/prism/button_highlighted.png"),
    ),
    (
        "button_disabled",
        include_bytes!("../../assets/prism/button_disabled.png"),
    ),
];
const MAX_OPTIONS: u64 = 2 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Format {
    major: u64,
    minor: u64,
    overlay: bool,
    separate_buttons: bool,
    dark_splash: bool,
}

impl Format {
    fn from_manifest(json: &Value, overlay: bool) -> Option<Self> {
        let version = &json["pack_version"];
        let major = version["resource_major"]
            .as_u64()
            .or_else(|| version["resource"].as_u64())?;
        let minor = version["resource_minor"].as_u64().unwrap_or_default();
        (major > 0).then_some(Self {
            major,
            minor,
            overlay,
            separate_buttons: false,
            dark_splash: false,
        })
    }

    fn legacy(id: &str, overlay: bool) -> Option<Self> {
        let mut parts = id.split('.');
        if parts.next()? != "1" {
            return None;
        }
        let major = match parts.next()?.parse::<u8>().ok()? {
            6..=8 => 1,
            9..=10 => 2,
            11..=12 => 3,
            13..=14 => 4,
            _ => return None,
        };
        Some(Self {
            major,
            minor: 0,
            overlay,
            separate_buttons: false,
            dark_splash: false,
        })
    }

    fn read(root: &Path, id: &str) -> Result<Option<Self>> {
        if !component(id) {
            return Ok(None);
        }
        let parent = root.join("minecraft").join("versions").join(id);
        if !directory(root, &parent, false)? {
            return Ok(None);
        }
        let path = parent.join(format!("{id}.jar"));
        let metadata = fs::symlink_metadata(&path).map_err(io)?;
        if !regular(&metadata) || !metadata.is_file() {
            return Ok(None);
        }
        let mut jar = ZipArchive::new(File::open(path).map_err(io)?).map_err(conflict)?;
        let overlay = jar
            .index_for_name(&format!("{BACKGROUND}panorama_overlay.png"))
            .is_some();
        if !overlay
            && jar
                .index_for_name(&format!("{BACKGROUND}panorama_0.png"))
                .is_none()
        {
            return Ok(None);
        }
        // Older widget sheets also contain gameplay controls. Never replace
        // the sheet. Use independent sprites only where the client has them.
        let separate_buttons = KEYS
            .iter()
            .all(|(name, _)| jar.index_for_name(&format!("{BUTTON}{name}.png")).is_some());
        let dark_splash = jar
            .by_name("assets/minecraft/lang/en_us.json")
            .is_ok_and(|entry| {
                let mut keys = String::new();
                entry
                    .take(2 * 1024 * 1024)
                    .read_to_string(&mut keys)
                    .is_ok()
                    && keys.contains("\"options.darkMojangStudiosBackgroundColor\"")
            });
        if let Ok(manifest) = jar.by_name("version.json") {
            let json = serde_json::from_reader(manifest.take(96 * 1024)).map_err(conflict)?;
            if let Some(format) = Self::from_manifest(&json, overlay) {
                return Ok(Some(Self {
                    separate_buttons,
                    dark_splash,
                    ..format
                }));
            }
        }
        Ok(Self::legacy(id, overlay))
    }

    fn pack_id(self) -> String {
        if self.major < 4 {
            NAME.to_owned()
        } else {
            format!("file/{NAME}")
        }
    }

    fn metadata(self) -> Value {
        let mut pack = json!({"description": "Chelauncher · Призма"});
        if self.major < 65 {
            pack["pack_format"] = json!(self.major);
        } else {
            let version = json!([self.major, self.minor]);
            pack["min_format"] = version.clone();
            pack["max_format"] = version;
        }
        json!({"pack": pack})
    }

    fn encode(self, theme: Theme) -> Result<Vec<u8>> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        zip.set_raw_comment(OWNER.into()).map_err(conflict)?;
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        zip.start_file("pack.mcmeta", opts).map_err(conflict)?;
        zip.write_all(self.metadata().to_string().as_bytes())
            .map_err(io)?;
        if self.overlay {
            zip.start_file(format!("{BACKGROUND}panorama_overlay.png"), opts)
                .map_err(conflict)?;
            zip.write_all(background(theme, true)).map_err(io)?;
        }
        if self.separate_buttons {
            for (name, image) in KEYS {
                zip.start_file(format!("{BUTTON}{name}.png"), opts)
                    .map_err(conflict)?;
                zip.write_all(image).map_err(io)?;
                // A stretched one-pixel accent keeps its full spectrum on
                // short and long keys, including the small language switch.
                zip.start_file(format!("{BUTTON}{name}.png.mcmeta"), opts)
                    .map_err(conflict)?;
                zip.write_all(br#"{"gui":{"scaling":{"type":"stretch"}}}"#)
                    .map_err(io)?;
            }
        }
        for i in 0..6 {
            zip.start_file(format!("{BACKGROUND}panorama_{i}.png"), opts)
                .map_err(conflict)?;
            let art = if !self.overlay && (i == 0 || i == 2) {
                background(theme, false)
            } else {
                SKY
            };
            zip.write_all(art).map_err(io)?;
        }
        Ok(zip.finish().map_err(conflict)?.into_inner())
    }
}

fn existing(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Ok(_) => read_bounded(path, MAX_OPTIONS).map(Some),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io(e)),
    }
}

// Use split_inclusive to leave line endings, unrelated values and the final
// newline byte-for-byte unchanged. Never try to repair malformed user options.
fn options(source: &str, wanted: Option<&str>) -> Result<String> {
    let mut result = String::new();
    let mut found = false;
    let modern = format!("file/{NAME}");
    for line in source.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        let Some(value) = body.strip_prefix("resourcePacks:") else {
            result.push_str(line);
            continue;
        };
        if found {
            return Err(conflict("Повторяющийся параметр resourcePacks."));
        }
        found = true;
        let mut list: Vec<String> = serde_json::from_str(value).map_err(conflict)?;
        let original = list.clone();
        list.retain(|entry| entry != NAME && entry != &modern);
        if let Some(id) = wanted {
            // Insert just above vanilla. Later entries win overlapping resources.
            let index = list
                .iter()
                .position(|name| name == "vanilla")
                .map_or(0, |i| i + 1);
            list.insert(index, id.to_owned());
        }
        if list == original {
            result.push_str(line);
        } else {
            result.push_str("resourcePacks:");
            result.push_str(&serde_json::to_string(&list).map_err(conflict)?);
            result.push_str(&line[body.len()..]);
        }
    }
    if !found && let Some(id) = wanted {
        let eol = if source.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        if !source.is_empty() && !source.ends_with('\n') {
            result.push_str(eol);
        }
        result.push_str("resourcePacks:");
        result.push_str(&json!([id]).to_string());
        result.push_str(eol);
    }
    Ok(result)
}

fn set(root: &Path, game: &Path, id: &str, theme: Option<Theme>) -> Result<Option<Format>> {
    if !directory(root, game, false)? {
        return Ok(None);
    }
    let packs = game.join("resourcepacks");
    let file = packs.join(NAME);
    let previous = if directory(root, &packs, false)? {
        existing(&file)?
    } else {
        None
    };
    if let Some(bytes) = previous.as_deref() {
        let zip = ZipArchive::new(Cursor::new(bytes)).map_err(conflict)?;
        if zip.comment() != OWNER {
            return Ok(None);
        }
    } else if theme.is_none() {
        return Ok(None);
    }
    let format = if theme.is_some() {
        Format::read(root, id)?
    } else {
        None
    };
    if format.is_none() && previous.is_none() {
        return Ok(None);
    }
    let settings = game.join("options.txt");
    let old = existing(&settings)?;
    let source = std::str::from_utf8(old.as_deref().unwrap_or_default()).map_err(conflict)?;
    let updated = options(source, format.map(Format::pack_id).as_deref())?;
    if let (Some(version), Some(theme)) = (format, theme) {
        let bytes = version.encode(theme)?;
        if previous.as_deref() != Some(&bytes) {
            directory(root, &packs, true)?;
            if existing(&file)? != previous {
                return Ok(None);
            }
            write_atomic(&file, &bytes)?;
        }
    }
    if updated != source {
        if existing(&settings)? != old {
            return Ok(None);
        }
        write_atomic(&settings, updated.as_bytes())?;
    }
    Ok(format)
}

const SPLASH: &str = "darkMojangStudiosBackground:";

/// Use the game's own dark loading screen only for the lifetime of this
/// launch. Never restore an old options file over changes made in the game.
pub(crate) struct DarkSplash {
    root: PathBuf,
    game: PathBuf,
    had_value: bool,
    created_file: bool,
}

impl DarkSplash {
    fn enable(root: &Path, game: &Path) -> Option<Self> {
        if !directory(root, game, false).ok()? {
            return None;
        }
        let path = game.join("options.txt");
        let old = existing(&path).ok()?;
        let source = std::str::from_utf8(old.as_deref().unwrap_or_default()).ok()?;
        let mut values = source.lines().filter_map(|line| line.strip_prefix(SPLASH));
        let prior = values.next();
        if values.next().is_some() || !matches!(prior, None | Some("false")) {
            return None;
        }
        let updated = if prior.is_some() {
            source
                .split_inclusive('\n')
                .map(|line| {
                    if line.starts_with(SPLASH) {
                        line.replacen("false", "true", 1)
                    } else {
                        line.to_owned()
                    }
                })
                .collect()
        } else {
            let eol = if source.contains("\r\n") {
                "\r\n"
            } else {
                "\n"
            };
            format!("{SPLASH}true{eol}{source}")
        };
        if existing(&path).ok()? != old {
            return None;
        }
        if old.is_none() {
            // A first run can race the creation of a real options file.
            let mut first = tempfile::NamedTempFile::new_in(game).ok()?;
            first.write_all(updated.as_bytes()).ok()?;
            first.persist_noclobber(&path).ok()?;
        } else {
            write_atomic(&path, updated.as_bytes()).ok()?;
        }
        Some(Self {
            root: root.into(),
            game: game.into(),
            had_value: prior.is_some(),
            created_file: old.is_none(),
        })
    }

    fn restore(&self) -> Option<()> {
        if !directory(&self.root, &self.game, false).ok()? {
            return None;
        }
        let path = self.game.join("options.txt");
        let old = existing(&path).ok()??;
        let source = std::str::from_utf8(&old).ok()?;
        let mut values = source.lines().filter_map(|line| line.strip_prefix(SPLASH));
        if values.next() != Some("true") || values.next().is_some() {
            return None;
        }
        let mut out = String::with_capacity(source.len());
        for line in source.split_inclusive('\n') {
            if !line.starts_with(SPLASH) {
                out.push_str(line);
            } else if self.had_value {
                out.push_str(&line.replacen("true", "false", 1));
            }
        }
        if existing(&path).ok()?.as_ref() != Some(&old) {
            return None;
        }
        if self.created_file && out.is_empty() && source == format!("{SPLASH}true\n") {
            // Startup failed before Minecraft wrote any options of its own.
            fs::remove_file(&path).ok()
        } else {
            write_atomic(&path, out.as_bytes()).ok()
        }
    }
}

impl Drop for DarkSplash {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}

#[derive(Clone, Copy)]
pub(super) enum Mode {
    Off,
    Panorama(Theme),
    ForgeSplash,
}

pub(super) fn apply(root: &Path, game: &Path, id: &str, mode: Mode) -> Option<DarkSplash> {
    let theme = match mode {
        Mode::Panorama(theme) => Some(theme),
        Mode::Off | Mode::ForgeSplash => None,
    };
    let format = set(root, game, id, theme).ok()?;
    if matches!(mode, Mode::ForgeSplash) || format.is_some_and(|format| format.dark_splash) {
        DarkSplash::enable(root, game)
    } else {
        None
    }
}

#[cfg(test)]
mod tests;
