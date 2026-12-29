use std::collections::HashMap;
use std::sync::Mutex;

use thiserror::Error;

#[derive(Debug, Clone, Error, PartialEq, Eq)]
#[error("The secure store failed: {0}")]
pub struct SecretError(pub String);

/// Where tokens and keys live. Each platform backs it with its own keystore: Keychain,
/// Android Keystore, the Secret Service or Credential Manager, or an encrypted browser store.
pub trait SecretStore: Send + Sync {
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>, SecretError>;
    fn set(&self, key: &str, value: &[u8]) -> Result<(), SecretError>;
    fn remove(&self, key: &str) -> Result<(), SecretError>;
}

/// Keeps secrets in memory only. For tests and for sessions the person asked not to save.
#[derive(Debug, Default)]
pub struct MemorySecrets {
    items: Mutex<HashMap<String, Vec<u8>>>,
}

impl MemorySecrets {
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, HashMap<String, Vec<u8>>>, SecretError> {
        self.items
            .lock()
            .map_err(|_| SecretError("the in-memory store was poisoned".to_owned()))
    }

    pub fn keys(&self) -> Result<Vec<String>, SecretError> {
        let mut keys: Vec<String> = self.lock()?.keys().cloned().collect();
        keys.sort();
        Ok(keys)
    }
}

impl SecretStore for MemorySecrets {
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>, SecretError> {
        Ok(self.lock()?.get(key).cloned())
    }

    fn set(&self, key: &str, value: &[u8]) -> Result<(), SecretError> {
        self.lock()?.insert(key.to_owned(), value.to_vec());
        Ok(())
    }

    fn remove(&self, key: &str) -> Result<(), SecretError> {
        self.lock()?.remove(key);
        Ok(())
    }
}

/// A boxed store is a store, so the client can pick one at run time without every caller becoming
/// generic over the choice.
impl SecretStore for Box<dyn SecretStore> {
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>, SecretError> {
        (**self).get(key)
    }

    fn set(&self, key: &str, value: &[u8]) -> Result<(), SecretError> {
        (**self).set(key, value)
    }

    fn remove(&self, key: &str) -> Result<(), SecretError> {
        (**self).remove(key)
    }
}

/// Secrets in one file the person chose to keep, for a machine whose keystore does not answer.
///
/// This is never a fallback the client takes on its own: it is built only when somebody asked for
/// it, and the file is created 0600 so only that account can read it. The values are stored as
/// they are, because the point of this store is a machine with no keystore to encrypt them with;
/// the window says that in the words the person agrees to.
#[derive(Debug)]
pub struct FileSecrets {
    path: std::path::PathBuf,
    items: Mutex<HashMap<String, Vec<u8>>>,
}

impl FileSecrets {
    /// Opens the file, reading what is already there. A missing file is an empty store, not an
    /// error: the first save creates it.
    pub fn open(path: impl Into<std::path::PathBuf>) -> Result<Self, SecretError> {
        let path = path.into();
        let mut items = HashMap::new();
        if let Ok(text) = std::fs::read_to_string(&path) {
            for line in text.lines() {
                let Some((key, value)) = line.split_once('\t') else {
                    continue;
                };
                if key.is_empty() {
                    continue;
                }
                match hex_to_bytes(value) {
                    Some(bytes) => {
                        items.insert(key.to_owned(), bytes);
                    }
                    None => {
                        return Err(SecretError(format!(
                            "{} has a line that is not a secret",
                            path.display()
                        )));
                    }
                }
            }
        }
        Ok(Self {
            path,
            items: Mutex::new(items),
        })
    }

    /// Where this store keeps its file.
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, HashMap<String, Vec<u8>>>, SecretError> {
        self.items
            .lock()
            .map_err(|_| SecretError("the file store was poisoned".to_owned()))
    }

    /// Writes the whole store, creating the file 0600 the first time and keeping the mode after.
    fn write(&self, items: &HashMap<String, Vec<u8>>) -> Result<(), SecretError> {
        use std::io::Write as _;
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| SecretError(format!("{} cannot be made: {e}", dir.display())))?;
        }
        let mut keys: Vec<&String> = items.keys().collect();
        keys.sort();
        let mut text = String::new();
        for key in keys {
            if let Some(value) = items.get(key) {
                text.push_str(key);
                text.push('\t');
                text.push_str(&bytes_to_hex(value));
                text.push('\n');
            }
        }
        // Written beside the real file and renamed over it, so a crash, a kill or a full disk
        // between the truncate and the finished write leaves the previous file whole. One file
        // holds every saved sign-in, so a half-written one would take all of them at once.
        let temp = self.path.with_extension("tmp");
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        let mut file = options
            .open(&temp)
            .map_err(|e| SecretError(format!("{} cannot be written: {e}", temp.display())))?;
        file.write_all(text.as_bytes()).map_err(|e| {
            let _ = std::fs::remove_file(&temp);
            SecretError(format!("{} cannot be written: {e}", temp.display()))
        })?;
        drop(file);
        std::fs::rename(&temp, &self.path).map_err(|e| {
            let _ = std::fs::remove_file(&temp);
            SecretError(format!("{} cannot be replaced: {e}", self.path.display()))
        })?;
        // An existing file keeps its own mode through truncation, so set it again rather than
        // trusting what was there before.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&self.path, std::fs::Permissions::from_mode(0o600)).map_err(
                |e| {
                    SecretError(format!(
                        "{} cannot be made private: {e}",
                        self.path.display()
                    ))
                },
            )?;
        }
        Ok(())
    }
}

impl SecretStore for FileSecrets {
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>, SecretError> {
        Ok(self.lock()?.get(key).cloned())
    }

    fn set(&self, key: &str, value: &[u8]) -> Result<(), SecretError> {
        let snapshot = {
            let mut items = self.lock()?;
            items.insert(key.to_owned(), value.to_vec());
            items.clone()
        };
        self.write(&snapshot)
    }

    fn remove(&self, key: &str) -> Result<(), SecretError> {
        let snapshot = {
            let mut items = self.lock()?;
            items.remove(key);
            items.clone()
        };
        self.write(&snapshot)
    }
}

fn bytes_to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from_digit((byte >> 4) as u32, 16).unwrap_or('0'));
        out.push(char::from_digit((byte & 0x0f) as u32, 16).unwrap_or('0'));
    }
    out
}

fn hex_to_bytes(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for [high, low] in bytes.as_chunks::<2>().0.iter().copied() {
        let high = (high as char).to_digit(16)?;
        let low = (low as char).to_digit(16)?;
        out.push(((high << 4) | low) as u8);
    }
    Some(out)
}

#[cfg(test)]
mod file_secrets_tests {
    use super::{FileSecrets, SecretStore};

    fn temp(name: &str) -> std::path::PathBuf {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "kokofeed-file-secrets-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        path
    }

    #[test]
    fn the_file_is_created_private() {
        let path = temp("mode");
        let store = FileSecrets::open(&path).expect("open");
        store.set("token", b"secret value").expect("set");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&path)
                .expect("metadata")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600, "mode was {:o}", mode & 0o777);
        }
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn what_was_written_comes_back_after_reopening() {
        let path = temp("reopen");
        {
            let store = FileSecrets::open(&path).expect("open");
            store.set("token", b"another value").expect("set");
            store.set("key", &[0u8, 1, 255]).expect("set");
        }
        let store = FileSecrets::open(&path).expect("reopen");
        assert_eq!(
            store.get("token").expect("get"),
            Some(b"another value".to_vec())
        );
        assert_eq!(store.get("key").expect("get"), Some(vec![0u8, 1, 255]));
        store.remove("token").expect("remove");
        let store = FileSecrets::open(&path).expect("reopen");
        assert_eq!(store.get("token").expect("get"), None);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_failed_write_leaves_the_old_file_whole() {
        let path = temp("atomic");
        let store = FileSecrets::open(&path).expect("open");
        store.set("token", b"first value").expect("set");
        // A directory where the temporary file would go makes the write fail, which is the shape
        // of a disk that filled up or a process killed mid-write.
        let blocked = path.with_extension("tmp");
        std::fs::create_dir_all(&blocked).expect("block the temp path");
        assert!(store.set("token", b"second value").is_err());
        let _ = std::fs::remove_dir_all(&blocked);
        let reopened = FileSecrets::open(&path).expect("reopen");
        assert_eq!(
            reopened.get("token").expect("get"),
            Some(b"first value".to_vec()),
            "the old file should be intact after a failed write"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_missing_file_is_an_empty_store() {
        let path = temp("missing");
        let store = FileSecrets::open(&path).expect("open");
        assert_eq!(store.get("token").expect("get"), None);
        assert!(!path.exists(), "opening should not create the file");
    }
}
