//! Secrets in the operating system's keystore: Keychain, Credential Manager or the Secret
//! Service. Windows caps one credential at 2560 bytes, so long values are split in chunks.

use kokofeed_core::{SecretError, SecretStore};

const SERVICE: &str = "dev.pages.kokofeed";
const CHUNK: usize = 1000;
/// How long a keystore call may take before the window says it did not answer.
const DEADLINE: std::time::Duration = std::time::Duration::from_secs(20);
/// What it reports when the deadline passes.
fn slow(deadline: std::time::Duration) -> String {
    match deadline.as_secs() {
        0 => "The system keystore did not answer in time, so nothing was saved.".to_owned(),
        1 => "The system keystore did not answer within 1 second, so nothing was saved.".to_owned(),
        seconds => format!(
            "The system keystore did not answer within {seconds} seconds, so nothing was saved."
        ),
    }
}

pub struct Keystore {
    /// How long a call may take before the window says it did not answer.
    deadline: std::time::Duration,
}

impl Keystore {
    pub fn new() -> Keystore {
        Keystore { deadline: DEADLINE }
    }
}

impl Default for Keystore {
    fn default() -> Keystore {
        Keystore::new()
    }
}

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
    deadline: std::time::Duration,
    work: impl FnOnce() -> Result<T, SecretError> + Send + 'static,
) -> Result<T, SecretError> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    match rx.recv_timeout(deadline) {
        Ok(result) => result,
        Err(_) => Err(SecretError(slow(deadline))),
    }
}

impl SecretStore for Keystore {
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>, SecretError> {
        let key = key.to_owned();
        off_thread(self.deadline, move || get_all(&key))
    }

    fn set(&self, key: &str, value: &[u8]) -> Result<(), SecretError> {
        let key = key.to_owned();
        let value = value.to_vec();
        off_thread(self.deadline, move || put_all(&key, &value))
    }

    fn remove(&self, key: &str) -> Result<(), SecretError> {
        let key = key.to_owned();
        off_thread(self.deadline, move || remove_all(&key))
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
        let ran_on = off_thread(DEADLINE, || Ok(std::thread::current().id())).unwrap_or(caller);
        assert_ne!(ran_on, caller);
    }
}

#[cfg(test)]
mod deadline_tests {
    use super::*;
    use kokofeed_core::{AccountBook, Credentials};
    use kokofeed_model::{Account, AccountId, Network, RemoteId, SessionState};

    #[test]
    fn a_call_that_never_answers_gets_the_sentence() {
        let started = std::time::Instant::now();
        let result: Result<(), SecretError> = off_thread(std::time::Duration::from_secs(1), || {
            std::thread::sleep(std::time::Duration::from_secs(3));
            Ok(())
        });
        let elapsed = started.elapsed();
        assert!(
            elapsed < std::time::Duration::from_secs(3),
            "the call waited {elapsed:?}, so the deadline did not fire"
        );
        let text = result
            .err()
            .map(|SecretError(text)| text)
            .unwrap_or_default();
        assert_eq!(
            text,
            "The system keystore did not answer within 1 second, so nothing was saved."
        );
    }

    #[test]
    fn a_deadline_shorter_than_a_second_says_it_did_not_answer_in_time() {
        let result: Result<(), SecretError> =
            off_thread(std::time::Duration::from_millis(20), || {
                std::thread::sleep(std::time::Duration::from_millis(400));
                Ok(())
            });
        let text = result
            .err()
            .map(|SecretError(text)| text)
            .unwrap_or_default();
        assert_eq!(
            text,
            "The system keystore did not answer in time, so nothing was saved."
        );
    }

    #[test]
    fn a_call_that_answers_inside_the_deadline_comes_back_as_it_is() {
        let result = off_thread(std::time::Duration::from_secs(5), || Ok(7));
        assert_eq!(result.ok(), Some(7));
    }

    /// A keystore that reads as empty and never saves, which is what a locked or missing Secret
    /// Service looks like after the deadline has passed.
    struct NeverSaves;

    impl SecretStore for NeverSaves {
        fn get(&self, _key: &str) -> Result<Option<Vec<u8>>, SecretError> {
            Ok(None)
        }

        fn set(&self, _key: &str, _value: &[u8]) -> Result<(), SecretError> {
            Err(SecretError(slow(std::time::Duration::from_secs(20))))
        }

        fn remove(&self, _key: &str) -> Result<(), SecretError> {
            Ok(())
        }
    }

    #[test]
    fn a_book_whose_save_fails_holds_no_account() {
        let book = AccountBook::new(NeverSaves);
        let account = Account {
            id: AccountId("acct-test".to_owned()),
            network: Network::Mastodon,
            server: "example.test".to_owned(),
            handle: "koko".to_owned(),
            remote_id: RemoteId("1".to_owned()),
            display_name: None,
            avatar_url: None,
            state: SessionState::Active,
        };
        let credentials = Credentials::Mastodon {
            origin: "https://example.test".to_owned(),
            client_id: "id".to_owned(),
            client_secret: "secret".to_owned(),
            access_token: "token".to_owned(),
            scope: "read write".to_owned(),
        };
        assert!(book.add(account, credentials).is_err());
        let listed = book.list().unwrap_or_default();
        assert!(
            listed.is_empty(),
            "an account that could not be saved was listed anyway"
        );
    }
}
