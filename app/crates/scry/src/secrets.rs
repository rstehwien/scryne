//! Where token secrets live: the macOS Keychain and the Windows Credential
//! Manager, or a protected file on Linux. `SCRYNE_CREDENTIAL_STORE=file`
//! selects the protected file everywhere.

use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;

use scryned::platform;

use crate::profiles::locked;

pub trait Secrets {
    fn get(&self, profile: &str) -> io::Result<Option<String>>;
    fn set(&self, profile: &str, secret: &str) -> io::Result<()>;
    fn delete(&self, profile: &str) -> io::Result<()>;
}

/// Secrets in one owner-only file.
pub struct FileSecrets {
    pub path: PathBuf,
}

impl FileSecrets {
    fn load(&self) -> io::Result<BTreeMap<String, String>> {
        match platform::read_private(&self.path) {
            Ok(bytes) => {
                serde_json::from_slice(&bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(error) => Err(error),
        }
    }

    fn save(&self, secrets: &BTreeMap<String, String>) -> io::Result<()> {
        if let Some(dir) = self.path.parent() {
            platform::private_dir(dir)?;
        }
        platform::write_private(&self.path, &serde_json::to_vec(secrets).expect("secrets serialize"))
    }
}

impl Secrets for FileSecrets {
    fn get(&self, profile: &str) -> io::Result<Option<String>> {
        Ok(self.load()?.remove(profile))
    }

    fn set(&self, profile: &str, secret: &str) -> io::Result<()> {
        locked(&self.path, || {
            let mut secrets = self.load()?;
            secrets.insert(profile.to_string(), secret.to_string());
            self.save(&secrets)
        })
    }

    fn delete(&self, profile: &str) -> io::Result<()> {
        locked(&self.path, || {
            let mut secrets = self.load()?;
            if secrets.remove(profile).is_some() {
                self.save(&secrets)?;
            }
            Ok(())
        })
    }
}

/// The operating system's credential store.
#[cfg(any(target_os = "macos", windows))]
pub struct Native;

#[cfg(any(target_os = "macos", windows))]
const SERVICE: &str = "scryne";

#[cfg(any(target_os = "macos", windows))]
fn entry(profile: &str) -> io::Result<keyring::Entry> {
    keyring::Entry::new(SERVICE, profile).map_err(io::Error::other)
}

#[cfg(any(target_os = "macos", windows))]
impl Secrets for Native {
    fn get(&self, profile: &str) -> io::Result<Option<String>> {
        match entry(profile)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(io::Error::other(error)),
        }
    }

    fn set(&self, profile: &str, secret: &str) -> io::Result<()> {
        entry(profile)?.set_password(secret).map_err(io::Error::other)
    }

    fn delete(&self, profile: &str) -> io::Result<()> {
        match entry(profile)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(io::Error::other(error)),
        }
    }
}

/// The store for this platform and environment.
pub fn open(state: &std::path::Path) -> Box<dyn Secrets> {
    let file = Box::new(FileSecrets { path: state.join("secrets.json") });
    if std::env::var_os("SCRYNE_CREDENTIAL_STORE").is_some_and(|store| store == "file") {
        return file;
    }
    #[cfg(any(target_os = "macos", windows))]
    return Box::new(Native);
    #[cfg(not(any(target_os = "macos", windows)))]
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_store_keeps_one_secret_per_profile() {
        let dir = std::env::temp_dir().join(format!("scry-secrets-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = FileSecrets { path: dir.join("secrets.json") };
        assert_eq!(store.get("local").unwrap(), None);
        store.set("local", "s1").unwrap();
        store.set("other", "s2").unwrap();
        assert_eq!(store.get("local").unwrap().as_deref(), Some("s1"));
        store.delete("local").unwrap();
        assert_eq!(store.get("local").unwrap(), None);
        assert_eq!(store.get("other").unwrap().as_deref(), Some("s2"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Threads setting distinct secrets at once lose none of them.
    #[test]
    fn concurrent_sets_lose_no_secret() {
        let dir = std::env::temp_dir().join(format!("scry-secrets-locked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("secrets.json");
        std::thread::scope(|scope| {
            for thread in 0..8 {
                let path = &path;
                scope.spawn(move || {
                    let store = FileSecrets { path: path.clone() };
                    for n in 0..10 {
                        store.set(&format!("p{thread}-{n}"), "s").unwrap();
                    }
                });
            }
        });
        assert_eq!(FileSecrets { path }.load().unwrap().len(), 80);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
