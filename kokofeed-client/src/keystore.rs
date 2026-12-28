//! Secrets in the operating system's keystore: Keychain, Credential Manager or the Secret
//! Service. Windows caps one credential at 2560 bytes, so long values are split in chunks.

use kokofeed_core::{SecretError, SecretStore};

const SERVICE: &str = "dev.pages.kokofeed";
const CHUNK: usize = 1000;
/// What a keystore call reports when its thread stops without answering.
const STOPPED: &str = "the keystore call stopped unexpectedly";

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

fn get_all(key: &str) -> Result<Option<Vec<u8>>, SecretError> {
    let Some(count) = count_of(key)? else {
        return Ok(None);
    };
    let mut out = Vec::new();
    for i in 0..count {
        let part = read(&format!("{key}#{i}"))?
            .ok_or_else(|| SecretError("a saved chunk is missing".to_owned()))?;
        out.extend_from_slice(&part);
    }
    Ok(Some(out))
}

fn put_all(key: &str, value: &[u8]) -> Result<(), SecretError> {
    let old = count_of(key)?.unwrap_or(0);
    let chunks: Vec<&[u8]> = value.chunks(CHUNK).collect();
    for (i, part) in chunks.iter().enumerate() {
        entry(&format!("{key}#{i}"))?
            .set_secret(part)
            .map_err(|e| SecretError(e.to_string()))?;
    }
    entry(&format!("{key}#n"))?
        .set_secret(chunks.len().to_string().as_bytes())
        .map_err(|e| SecretError(e.to_string()))?;
    for i in chunks.len()..old {
        delete(&format!("{key}#{i}"))?;
    }
    Ok(())
}

fn remove_all(key: &str) -> Result<(), SecretError> {
    let count = count_of(key)?.unwrap_or(0);
    for i in 0..count {
        delete(&format!("{key}#{i}"))?;
    }
    delete(&format!("{key}#n"))
}

/// Runs a keystore call on a thread of its own. The Secret Service client on Linux blocks on a
/// runtime it starts itself, which panics inside the tokio runtime the app already runs in, so
/// the call has to leave this thread first.
fn off_thread<T: Send>(
    work: impl FnOnce() -> Result<T, SecretError> + Send,
) -> Result<T, SecretError> {
    std::thread::scope(|scope| match scope.spawn(work).join() {
        Ok(result) => result,
        Err(_) => Err(SecretError(STOPPED.to_owned())),
    })
}

impl SecretStore for Keystore {
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>, SecretError> {
        off_thread(|| get_all(key))
    }

    fn set(&self, key: &str, value: &[u8]) -> Result<(), SecretError> {
        off_thread(|| put_all(key, value))
    }

    fn remove(&self, key: &str) -> Result<(), SecretError> {
        off_thread(|| remove_all(key))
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
