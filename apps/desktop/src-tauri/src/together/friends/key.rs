//! Keep the persistent device identity out of the webview and invitations.
//! The private bytes cross an anonymous pipe, never a command line or log.
use crate::tuning::{conflict, io, read_bounded, write_atomic};
use chelauncher_domain::Result;
use chelauncher_together::contacts::Friends;
use std::path::Path;

#[cfg(windows)]
async fn protect(bytes: &[u8], create: bool) -> Result<Vec<u8>> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use std::{path::PathBuf, process::Stdio, time::Duration};
    use tokio::{io::AsyncWriteExt, process::Command, time::timeout};
    let failed = || conflict("Не удалось открыть личный код в этой учётной записи Windows.");
    let root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(failed)?;
    let mut child = Command::new(root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
        .args([
            "-NonInteractive",
            "-NoProfile",
            "-Command",
            r"
      $ErrorActionPreference='Stop'
      Add-Type -AssemblyName System.Security
      $data=[Convert]::FromBase64String([Console]::ReadLine())
      $kind=[Security.Cryptography.DataProtectionScope]::CurrentUser
      if ($env:CHELAUNCHER_MAKE_CARD -eq 'yes') {
        $data=[Security.Cryptography.ProtectedData]::Protect($data,$null,$kind)
      } else {
        $data=[Security.Cryptography.ProtectedData]::Unprotect($data,$null,$kind)
      }
      [Console]::Write([Convert]::ToBase64String($data))
   ",
        ])
        .env("CHELAUNCHER_MAKE_CARD", if create { "yes" } else { "no" })
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000)
        .kill_on_drop(true)
        .spawn()
        .map_err(io)?;
    let mut pipe = child.stdin.take().ok_or_else(failed)?;
    pipe.write_all(format!("{}\n", STANDARD.encode(bytes)).as_bytes())
        .await
        .map_err(io)?;
    drop(pipe);
    let result = timeout(Duration::from_secs(25), child.wait_with_output())
        .await
        .map_err(|_| failed())?
        .map_err(io)?;
    if !result.status.success() {
        return Err(failed());
    }
    STANDARD.decode(result.stdout).map_err(|_| failed())
}

#[cfg(not(windows))]
async fn protect(_bytes: &[u8], _create: bool) -> Result<Vec<u8>> {
    Err(conflict("Обмен личными кодами доступен в Windows."))
}

pub(super) async fn load(dir: &Path) -> Result<[u8; 32]> {
    let path = dir.join("identity.dpapi");
    if path.try_exists().map_err(io)? {
        let bytes = read_bounded(&path, 4096)?;
        protect(&bytes, false)
            .await?
            .try_into()
            .map_err(|_| conflict("Не удалось прочитать личный код."))
    } else {
        let key = Friends::generate_key()?;
        let encrypted = protect(&key, true).await?;
        if encrypted.len() <= 32 {
            return Err(conflict("Не удалось защитить ключ."));
        }
        write_atomic(&path, &encrypted)?;
        Ok(key)
    }
}

#[cfg(all(test, windows))]
mod tests {
    #[tokio::test]
    async fn key_is_protected_and_stable() {
        let dir = tempfile::tempdir().unwrap();
        let first = super::load(dir.path()).await.unwrap();
        let stored = std::fs::read(dir.path().join("identity.dpapi")).unwrap();
        assert!(!stored.windows(32).any(|w| w == first));
        assert_eq!(super::load(dir.path()).await.unwrap(), first);
    }
}
