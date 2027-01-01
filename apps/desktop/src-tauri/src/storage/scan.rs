use crate::{
    library_fs::{Entry, directory, free_bytes, walk},
    tuning::{io, regular},
};
use chelauncher_domain::Result;
use serde::Serialize;
use std::{fs, path::Path, time::Duration};

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Usage {
    path: String,
    free: Option<u64>,
    total: u64,
    games: u64,
    packs: u64,
    backups: u64,
    cache: u64,
    temporary: u64,
    logs: u64,
    freed: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Group {
    Games,
    Packs,
    Backups,
    Cache,
    Temporary,
    Logs,
    Other,
}

fn group(entry: &Entry) -> Group {
    let path = &entry.name;
    let ext = path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let age = entry.changed.elapsed().unwrap_or_default();
    if path.starts_with("cache/metadata") && ext == "json"
        || path.starts_with("cache/icons")
            && matches!(ext.as_str(), "png" | "jpg" | "webp" | "jpeg")
        || path.starts_with("cache/downloads") && matches!(ext.as_str(), "zip" | "jar" | "mrpack")
        || path.starts_with("cache/curseforge") && ext == "json"
    {
        return Group::Cache;
    }
    if (path.starts_with("temp")
        || path.starts_with("cache")
        || path.starts_with("minecraft/libraries")
        || path.starts_with("minecraft/assets"))
        && matches!(ext.as_str(), "part" | "tmp")
        && age > Duration::from_secs(2 * 86400)
    {
        return Group::Temporary;
    }
    if path.starts_with("logs")
        && matches!(ext.as_str(), "log" | "gz")
        && age > Duration::from_secs(14 * 86400)
    {
        return Group::Logs;
    }
    if path.starts_with("backups") {
        return Group::Backups;
    }
    if ["instances", "together", "together-offline"]
        .iter()
        .any(|base| path.starts_with(base))
    {
        return Group::Packs;
    }
    if ["minecraft", "java", "runtime"]
        .iter()
        .any(|base| path.starts_with(base))
    {
        return Group::Games;
    }
    Group::Other
}

pub(super) fn usage(root: &Path, clean: bool, logs: bool) -> Result<Usage> {
    let mut usage = Usage {
        path: super::location::display(root),
        ..Usage::default()
    };
    for entry in walk(root)?.iter().filter(|e| !e.folder) {
        let size = entry.size;
        let kind = group(entry);
        if clean && (matches!(kind, Group::Cache | Group::Temporary) || logs && kind == Group::Logs)
        {
            let path = root.join(&entry.name);
            if let Some(parent) = path.parent()
                && directory(root, parent, false)?
            {
                let m = fs::symlink_metadata(&path).map_err(io)?;
                if regular(&m)
                    && m.is_file()
                    && m.len() == size
                    && m.modified().ok() == Some(entry.changed)
                    && fs::remove_file(path).is_ok()
                {
                    usage.freed += size;
                    continue;
                }
            }
        }
        usage.total += size;
        match kind {
            Group::Games => usage.games += size,
            Group::Packs => usage.packs += size,
            Group::Backups => usage.backups += size,
            Group::Cache => usage.cache += size,
            Group::Temporary => usage.temporary += size,
            Group::Logs => usage.logs += size,
            Group::Other => {}
        }
    }
    usage.free = free_bytes(root);
    Ok(usage)
}
