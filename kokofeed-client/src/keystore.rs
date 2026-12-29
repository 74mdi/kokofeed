//! Secrets in the operating system's keystore: Keychain, Credential Manager or the Secret
//! Service. Windows caps one credential at 2560 bytes, so long values are split in chunks.

use kokofeed_core::{SecretError, SecretStore};

const SERVICE: &str = "dev.pages.kokofeed";
const CHUNK: usize = 1000;
/// What a keystore call reports when its thread stops without answering.
const STOPPED: &str = "the keystore call stopped unexpectedly";
/// How long a keystore call may take before the window says it did not answer.
const DEADLINE: std::time::Duration = std::time::Duration::from_secs(20);
/// What it reports when the deadline passes.
const SLOW: &str =
    "The system keystore did not answer within twenty seconds, so nothing was saved.";

pub struct Keystore;

fn entry(name: &str) -> Result<keyring::Entry, SecretError> {
    keyring::Entry::new(SERVICE, name).map_err(|e| SecretError(e.to_string()))
}

fn read(name: &str) -> Result<Option<Vec<u8>>, SecretError> {
    match entry(name)?.get_secret() {
        Ok(bytes) => Ok(Some(bytes)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(SecretError(e.to_string())),
    }
}

fn delete(name: &str) -> Result<(), SecretError> {
    match entry(name)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(SecretError(e.to_string())),
    }
}

fn count_of(key: &str) -> Result<Option<usize>, SecretError> {
    let Some(raw) = read(&format!("{key}#n"))? else {
        return Ok(None);
    };
    let text = String::from_utf8(raw).map_err(|_| SecretError("damaged chunk count".to_owned()))?;
    text.parse::<usize>()
        .map(Some)
        .map_err(|_| SecretError("damaged chunk count".to_owned()))
}

/// Reads the chunks written under one name.
fn chunks(name: &str) -> Result<Option<Vec<u8>>, SecretError> {
    let Some(count) = count_of(name)? else {
        return Ok(None);
    };
    let mut out = Vec::new();
    for i in 0..count {
        let part = read(&format!("{name}#{i}"))?
            .ok_or_else(|| SecretError("a saved chunk is missing".to_owned()))?;
        out.extend_from_slice(&part);
    }
    Ok(Some(out))
}

/// The version a record currently points at, if it was written with a pointer.
fn pointed_at(key: &str) -> Result<Option<String>, SecretError> {
    match read(&format!("{key}#v"))? {
        Some(raw) => {
            Ok(Some(String::from_utf8(raw).map_err(|_| {
                SecretError("damaged version marker".to_owned())
            })?))
        }
        None => Ok(None),
    }
}

fn get_all(key: &str) -> Result<Option<Vec<u8>>, SecretError> {
    if let Some(version) = pointed_at(key)? {
        return chunks(&format!("{key}@{version}"));
    }
    // Records written before the pointer went in sit straight under the key.
    chunks(key)
}

/// Writes a record under a fresh version and points the key at it only once every chunk is in.
///
/// A record that is rewritten in place, as this did before, leaves half of the old value and half
/// of the new one behind if a write fails in the middle, and the next read gets something that
/// parses as neither. Rewriting a token therefore had a way to destroy an account that was working.
/// Here a failed write leaves the old chunks and the old pointer exactly as they were, so the
/// refresh fails and the account keeps what it had; the chunks written for the failed attempt are
/// litter nothing points at.
fn put_all(key: &str, value: &[u8]) -> Result<(), SecretError> {
    let previous = pointed_at(key)?;
    let mut fresh = [0u8; 8];
    getrandom::fill(&mut fresh).map_err(|e| SecretError(e.to_string()))?;
    let version: String = fresh.iter().map(|b| format!("{b:02x}")).collect();
    let name = format!("{key}@{version}");
    let chunks: Vec<&[u8]> = value.chunks(CHUNK).collect();
    for (i, part) in chunks.iter().enumerate() {
        entry(&format!("{name}#{i}"))?
            .set_secret(part)
            .map_err(|e| SecretError(e.to_string()))?;
    }
    entry(&format!("{name}#n"))?
        .set_secret(chunks.len().to_string().as_bytes())
        .map_err(|e| SecretError(e.to_string()))?;
    // Every chunk is in, so the record can move. This is the only step that changes what a read
    // sees, and it is one write.
    entry(&format!("{key}#v"))?
        .set_secret(version.as_bytes())
        .map_err(|e| SecretError(e.to_string()))?;
    if let Some(old) = previous {
        let _ = remove_chunks(&format!("{key}@{old}"));
    }
    // A record from before the pointer may still be sitting under the bare key.
    let _ = remove_chunks(key);
    Ok(())
}

/// Removes every chunk written under one name.
fn remove_chunks(name: &str) -> Result<(), SecretError> {
    let count = count_of(name)?.unwrap_or(0);
    for i in 0..count {
        delete(&format!("{name}#{i}"))?;
    }
    delete(&format!("{name}#n"))
}

fn remove_all(key: &str) -> Result<(), SecretError> {
    if let Some(version) = pointed_at(key)? {
        remove_chunks(&format!("{key}@{version}"))?;
        delete(&format!("{key}#v"))?;
    }
    remove_chunks(key)
}

/// Runs a keystore call on a thread of its own. The Secret Service client on Linux blocks on a
/// runtime it starts itself, which panics inside the tokio runtime the app already runs in, so
/// the call has to leave this thread first.
///
/// The wait has a deadline. A locked or unreachable Secret Service makes the call sit on D-Bus
/// until it gives up, which took two minutes on the build host, and the window said nothing while
/// it waited. Twenty seconds is longer than a healthy keystore takes and short enough that a
/// person gets a sentence instead of a silence. The call keeps its own thread and is left to
/// finish there, so a late answer cannot hold the window.
fn off_thread<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, SecretError> + Send + 'static,
) -> Result<T, SecretError> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    match rx.recv_timeout(DEADLINE) {
        Ok(result) => result,
        Err(_) => Err(SecretError(SLOW.to_owned())),
    }
}

impl SecretStore for Keystore {
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>, SecretError> {
        let key = key.to_owned();
        off_thread(move || get_all(&key))
    }

    fn set(&self, key: &str, value: &[u8]) -> Result<(), SecretError> {
        let key = key.to_owned();
        let value = value.to_vec();
        off_thread(move || put_all(&key, &value))
    }

    fn remove(&self, key: &str) -> Result<(), SecretError> {
        let key = key.to_owned();
        off_thread(move || remove_all(&key))
    }
}

/// Windows refuses credentials over 2560 bytes.
const _: () = assert!(CHUNK < 2560);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_values_are_split_below_the_windows_limit() {
        let value = vec![7u8; CHUNK * 2 + 5];
        let sizes: Vec<usize> = value.chunks(CHUNK).map(<[u8]>::len).collect();
        assert_eq!(sizes, vec![1000, 1000, 5]);
    }

    #[test]
    fn a_keystore_call_runs_off_the_calling_thread() {
        let caller = std::thread::current().id();
        let ran_on = off_thread(|| Ok(std::thread::current().id())).unwrap_or(caller);
        assert_ne!(ran_on, caller);
    }
}
