//! Windows locks a running executable. A copy of the current launcher performs
//! the replacement after exit, from a fixed sibling directory with no path args.
use super::manifest::{ASSET, Release, VERSION};
use crate::{
    library_fs::{directory, hash_file},
    tuning::{conflict, io, read_bounded, write_atomic},
};
use chelauncher_domain::Result;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};

const STORE: &str = ".chelauncher-update";
const WORKER: &str = "maintenance.exe";
const PREVIOUS: &str = "previous.exe";
const HISTORY: &str = "previous.json";
const CANDIDATE: &str = "candidate.exe";
const READY: &str = "install-on-start";

#[derive(Debug, Clone)]
pub(super) struct Install {
    pub target: PathBuf,
    pub dir: PathBuf,
}
#[derive(Debug, Serialize, Deserialize)]
struct Receipt {
    version: String,
    digest: String,
}

fn allowed(name: &str) -> bool {
    ["Chelauncher.exe", "chelauncher-desktop.exe", ASSET]
        .iter()
        .any(|file| name.eq_ignore_ascii_case(file))
}

fn command(path: &Path) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new(path);
        cmd.creation_flags(0x0800_0000);
        cmd
    }
    #[cfg(not(windows))]
    Command::new(path)
}

fn parent(path: &Path) -> Result<&Path> {
    path.parent()
        .ok_or_else(|| conflict("Неизвестная папка лаунчера."))
}

fn copy_exact(source: &Path, target: &Path, digest: &str, retry: bool) -> Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(parent(target)?).map_err(io)?;
    let mut input = File::open(source).map_err(io)?;
    std::io::copy(&mut input, &mut file).map_err(io)?;
    file.as_file().sync_all().map_err(io)?;
    if hash_file(file.path())? != digest {
        return Err(conflict("Копия не прошла проверку."));
    }
    let start = Instant::now();
    loop {
        match file.persist(target) {
            Ok(_) => return Ok(()),
            Err(e) if retry && start.elapsed() < Duration::from_secs(30) => {
                file = e.file;
                thread::sleep(Duration::from_millis(250));
            }
            Err(e) => return Err(io(e.error)),
        }
    }
}

fn healthy(exe: &Path) -> bool {
    let Ok(temp) = tempfile::tempdir() else {
        return false;
    };
    let Ok(mut child) = command(exe)
        .arg("--self-check")
        .env("WEBVIEW2_USER_DATA_FOLDER", temp.path().join("view"))
        .env("TEMP", temp.path())
        .env("TMP", temp.path())
        .spawn()
    else {
        return false;
    };
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if started.elapsed() < Duration::from_secs(115) => {
                thread::sleep(Duration::from_millis(200));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

impl Install {
    pub fn current() -> Result<Self> {
        Self::for_exe(&std::env::current_exe().map_err(io)?)
    }
    fn for_exe(target: &Path) -> Result<Self> {
        let name = target
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| allowed(n))
            .ok_or_else(|| conflict("Для обновления используйте Chelauncher.exe."))?;
        let root = parent(target)?;
        let dir = root.join(STORE).join(name);
        directory(root, &dir, false)?;
        Ok(Self {
            target: target.to_owned(),
            dir,
        })
    }
    pub fn ensure(&self) -> Result<()> {
        directory(parent(&self.target)?, &self.dir, true)?;
        Ok(())
    }
    pub fn scheduled(&self) -> bool {
        self.dir.join(READY).is_file()
    }
    pub fn schedule(&self, on: bool) -> Result<()> {
        let file = self.dir.join(READY);
        if on {
            write_atomic(&file, b"1")?;
        } else if file.try_exists().map_err(io)? {
            fs::remove_file(file).map_err(io)?;
        }
        Ok(())
    }
    pub fn rollback_version(&self) -> Option<String> {
        self.dir
            .join(PREVIOUS)
            .is_file()
            .then(|| self.receipt().ok().map(|r| r.version))
            .flatten()
    }
    fn receipt(&self) -> Result<Receipt> {
        serde_json::from_slice(&read_bounded(&self.dir.join(HISTORY), 2048)?).map_err(conflict)
    }
    fn check(&self, rollback: bool) -> Result<(PathBuf, String)> {
        if rollback {
            let record = self.receipt()?;
            let old = self.dir.join(PREVIOUS);
            if hash_file(&old)? != record.digest {
                return Err(conflict("Предыдущая версия повреждена."));
            }
            Ok((old, record.digest))
        } else {
            let release = Release::load(&self.dir.join("candidate.json"))?;
            let path = self.dir.join(CANDIDATE);
            release.check(&path)?;
            Ok((path, release.sha256))
        }
    }
    pub fn prepare(&self, rollback: bool) -> Result<()> {
        self.ensure()?;
        self.schedule(false)?;
        self.check(rollback)?;
        let worker = self.dir.join(WORKER);
        copy_exact(&self.target, &worker, &hash_file(&self.target)?, false)?;
        command(&worker)
            .arg(if rollback {
                "--finish-rollback"
            } else {
                "--finish-update"
            })
            .spawn()
            .map_err(io)?;
        Ok(())
    }

    fn from_worker(path: &Path) -> Result<Self> {
        let home = parent(path)?;
        let store = parent(home)?;
        if path.file_name().is_none_or(|v| v != WORKER)
            || store.file_name().is_none_or(|v| v != STORE)
        {
            return Err(conflict("Неверная папка обновления."));
        }
        let name = home
            .file_name()
            .ok_or_else(|| conflict("Неверная папка версии."))?;
        let info = Self::for_exe(&parent(store)?.join(name))?;
        if info.dir != home || hash_file(&info.target)? != hash_file(path)? {
            return Err(conflict("Версия изменилась во время установки."));
        }
        Ok(info)
    }

    fn apply(&self, rollback: bool, check: impl Fn(&Path) -> bool) -> Result<()> {
        let (candidate, digest) = self.check(rollback)?;
        self.replace(rollback, &candidate, &digest, check)
    }

    fn replace(
        &self,
        rollback: bool,
        candidate: &Path,
        digest: &str,
        check: impl Fn(&Path) -> bool,
    ) -> Result<()> {
        if !check(candidate) {
            return Err(conflict(
                "Новая версия не запустилась. Прежняя осталась на месте.",
            ));
        }
        let current = hash_file(&self.target)?;
        let worker = self.dir.join(WORKER);
        if current != hash_file(&worker)? {
            return Err(conflict("Версия на диске изменилась."));
        }
        // Save before overwriting. The running helper is a second emergency copy.
        if !rollback {
            copy_exact(&self.target, &self.dir.join(PREVIOUS), &current, false)?;
            write_atomic(
                &self.dir.join(HISTORY),
                &serde_json::to_vec(&Receipt {
                    version: VERSION.into(),
                    digest: current.clone(),
                })
                .map_err(conflict)?,
            )?;
        }
        copy_exact(candidate, &self.target, digest, true)?;
        if !hash_file(&self.target).is_ok_and(|hash| hash == digest) || !check(&self.target) {
            copy_exact(&worker, &self.target, &current, true)?;
            return Err(conflict(
                "Проверка запуска не удалась. Вернули прежнюю версию.",
            ));
        }
        if rollback {
            let _ = fs::remove_file(self.dir.join(HISTORY));
            let _ = fs::remove_file(self.dir.join(PREVIOUS));
            write_atomic(&self.dir.join("skip-version"), VERSION.as_bytes())?;
        }
        for item in [CANDIDATE, "candidate.json", READY] {
            let _ = fs::remove_file(self.dir.join(item));
        }
        Ok(())
    }
}

pub(super) fn worker(rollback: bool) -> Result<()> {
    let exe = std::env::current_exe().map_err(io)?;
    let install = Install::from_worker(&exe)?;
    let result = install.apply(rollback, healthy);
    if result.is_err() {
        let _ = write_atomic(
            &install.dir.join("skip-version"),
            &read_bounded(&install.dir.join("candidate.json"), 16 * 1024)
                .ok()
                .and_then(|s| Release::parse(&s).ok().flatten())
                .map(|r| r.version.into_bytes())
                .unwrap_or_default(),
        );
    }
    command(&install.target).spawn().map_err(io)?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (tempfile::TempDir, Install) {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("Chelauncher.exe");
        fs::write(&target, b"current").unwrap();
        let info = Install::for_exe(&target).unwrap();
        info.ensure().unwrap();
        fs::write(info.dir.join(WORKER), b"current").unwrap();
        fs::write(info.dir.join(PREVIOUS), b"previous").unwrap();
        let r = Receipt {
            version: "0.1.0".into(),
            digest: hash_file(&info.dir.join(PREVIOUS)).unwrap(),
        };
        fs::write(info.dir.join(HISTORY), serde_json::to_vec(&r).unwrap()).unwrap();
        (dir, info)
    }

    #[test]
    fn failed_launch_reverts_and_success_consumes_rollback() {
        let (_dir, info) = fixture();
        assert!(Install::from_worker(&info.target).is_err());
        let job = Install::from_worker(&info.dir.join(WORKER)).unwrap();
        assert!(job.apply(true, |path| path != info.target).is_err());
        assert_eq!(fs::read(&info.target).unwrap(), b"current");
        job.apply(true, |_| true).unwrap();
        assert_eq!(fs::read(&info.target).unwrap(), b"previous");
        assert!(job.rollback_version().is_none());
    }
    /// Exercise a real signed release in a temporary directory, including
    /// both `WebView` startups. The original slot contains inert test data.
    #[cfg(windows)]
    #[test]
    #[ignore = "requires a locally signed release in CHELAUNCHER_SIGNED_FIXTURE"]
    fn signed_package_self_check_and_rollback() {
        let dir = PathBuf::from(std::env::var_os("CHELAUNCHER_SIGNED_FIXTURE").unwrap());
        let signed = read_bounded(&dir.join("Chelauncher-Update.json"), 16 * 1024).unwrap();
        let (release, newer) = Release::verified(&signed).unwrap();
        assert_eq!(release.version, VERSION);
        assert!(
            !newer,
            "the current version must not be reinstalled automatically"
        );
        let binary = dir.join(ASSET);
        release.check(&binary).unwrap();
        let (_temp, install) = fixture();
        let copy = install.dir.join(CANDIDATE);
        copy_exact(&binary, &copy, &release.sha256, false).unwrap();
        release.check(&copy).unwrap();
        // Simulate a failure after the file has been swapped, then try the
        // actual startup check on both the staged and installed executable.
        assert!(
            install
                .replace(false, &copy, &release.sha256, |file| file == copy)
                .is_err()
        );
        assert_eq!(fs::read(&install.target).unwrap(), b"current");
        install
            .replace(false, &copy, &release.sha256, healthy)
            .unwrap();
        release.check(&install.target).unwrap();
        assert_eq!(fs::read(install.dir.join(PREVIOUS)).unwrap(), b"current");
        copy_exact(
            &install.target,
            &install.dir.join(WORKER),
            &release.sha256,
            false,
        )
        .unwrap();
        install
            .apply(true, |file| fs::read(file).unwrap() == b"current")
            .unwrap();
        assert_eq!(fs::read(&install.target).unwrap(), b"current");
        assert!(install.rollback_version().is_none());
        assert!(!install.scheduled());
    }

    #[test]
    fn tampered_previous_copy_never_runs() {
        let (_dir, info) = fixture();
        fs::write(info.dir.join(PREVIOUS), b"bad").unwrap();
        assert!(info.apply(true, |_| panic!("unverified process")).is_err());
        assert_eq!(fs::read(info.target).unwrap(), b"current");
    }
}
