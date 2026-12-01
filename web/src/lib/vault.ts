// Keeps the encrypted account data in IndexedDB. The AES key is created non-extractable, so
// scripts cannot read its bytes, but code running on this page can still ask the browser to
// decrypt with it. That limit is listed in docs/decisions.md.

const DB = "kokofeed";
const STORE = "kv";

function open(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(DB, 1);
    req.onupgradeneeded = () => req.result.createObjectStore(STORE);
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(new Error("The browser would not open its storage."));
  });
}

async function read<T>(key: string): Promise<T | undefined> {
  const db = await open();
  return new Promise((resolve, reject) => {
    const req = db.transaction(STORE).objectStore(STORE).get(key);
    req.onsuccess = () => resolve(req.result as T | undefined);
    req.onerror = () => reject(new Error("Could not read saved data."));
  });
}

async function write(key: string, value: unknown): Promise<void> {
  const db = await open();
  return new Promise((resolve, reject) => {
    const tx = db.transaction(STORE, "readwrite");
    tx.objectStore(STORE).put(value, key);
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(new Error("Could not save data."));
  });
}

async function key(): Promise<CryptoKey> {
  const saved = await read<CryptoKey>("key");
  if (saved) return saved;
  const fresh = await crypto.subtle.generateKey({ name: "AES-GCM", length: 256 }, false, [
    "encrypt",
    "decrypt",
  ]);
  await write("key", fresh);
  return fresh;
}

/** The saved secrets as the core wants them, or an empty string on a first visit. */
export async function loadSecrets(): Promise<string> {
  const blob = await read<{ iv: Uint8Array<ArrayBuffer>; data: ArrayBuffer }>("secrets");
  if (!blob) return "";
  const plain = await crypto.subtle.decrypt(
    { name: "AES-GCM", iv: blob.iv },
    await key(),
    blob.data,
  );
  return new TextDecoder().decode(plain);
}

export async function saveSecrets(json: string): Promise<void> {
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const data = await crypto.subtle.encrypt(
    { name: "AES-GCM", iv },
    await key(),
    new TextEncoder().encode(json),
  );
  await write("secrets", { iv, data });
}

export async function loadSetting(name: string): Promise<string | undefined> {
  return read<string>(`setting:${name}`);
}

export async function saveSetting(name: string, value: string): Promise<void> {
  await write(`setting:${name}`, value);
}
