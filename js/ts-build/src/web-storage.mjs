// One database per app or account partition. The browser serializes read-write
// transactions on the files store, including across tabs.
const database = __EXACT_DATABASE_NAME__;
const directories = Object.freeze({data: 'app:/data', cache: 'app:/cache'});

function file(path) {
  const split = path.lastIndexOf('/');
  const directory = path.slice(0, split);
  const name = path.slice(split + 1);
  if (!Object.values(directories).includes(directory) || !name || name === '.' || name === '..'
      || /[\\\x00-\x1f\x7f]/.test(name)) {
    throw new TypeError('Use a filename directly under app:/data or app:/cache');
  }
  return [directory, name];
}

// Resolve writes only when the transaction commits. The database connection
// belongs to this operation, so a retired page cannot block a later upgrade.
/*login*/async /*login*/function transact(mode, start) {
  /*login*/const {signal, files} = __exactLogin;
  const database = 'exact:account-files:' + await files();
  signal.throwIfAborted();
  /*login*/
  return new Promise((resolve, reject) => {
    const open = indexedDB.open(database, 1);
    open.onupgradeneeded = () => open.result.createObjectStore('files');
    open.onerror = () => reject(open.error);
    open.onsuccess = () => {
      const db = open.result;
      try {
        /*login*/signal.throwIfAborted();
        /*login*/const tx = db.transaction('files', mode);
        /*login*/const cancel = () => { try { tx.abort(); } catch {} };
        signal.addEventListener('abort', cancel, {once: true});
        const done = () => signal.removeEventListener('abort', cancel);
        tx.addEventListener('abort', done);
        tx.addEventListener('complete', done);
        /*login*/
        const answer = start(tx.objectStore('files'));
        tx.onabort = () => reject(tx.error);
        tx.oncomplete = () => {
          try {
            /*login*/signal.throwIfAborted();
            /*login*/resolve(answer?.());
          } catch (error) {
            reject(error);
          }
        };
      } catch (error) {
        reject(error);
      } finally {
        db.close();
      }
    };
  });
}

async function readFile(path) {
  const value = await storedFile(path);
  const bytes = value instanceof Blob ? await value.arrayBuffer() : value;
  /*login*/__exactLogin.signal.throwIfAborted();/*login*/
  return bytes;
}

async function storedFile(path) {
  const key = file(path);
  return transact('readonly', store => {
    const request = store.get(key);
    return () => {
      if (request.result === undefined) throw new DOMException('File does not exist', 'NotFoundError');
      return request.result;
    };
  });
}

async function readdir(directory) {
  if (!Object.values(directories).includes(directory)) throw new TypeError('Unknown app directory');
  return transact('readonly', store => {
    const keys = store.getAllKeys(IDBKeyRange.bound([directory], [directory, []]));
    return () => keys.result.map(key => key[1]);
  });
}

async function rm(path) {
  const key = file(path);
  return transact('readwrite', store => { store.delete(key); });
}

function snapshot(data) {
  if (data instanceof Blob) return data;
  if (data instanceof Uint8Array || data instanceof ArrayBuffer) return new Blob([data]);
  throw new TypeError('Supply a Blob, ArrayBuffer or Uint8Array');
}

// Safari's engine cannot store a Blob in a private window. Bytes can be stored there.
async function keep(data, write) {
  const blob = snapshot(data);
  try {
    return await write(blob);
  } catch (error) {
    if (error?.name !== 'UnknownError') throw error;
    return write(await blob.arrayBuffer());
  }
}

async function writeFile(path, data) {
  const key = file(path);
  return keep(data, bytes => transact('readwrite', store => { store.put(bytes, key); }));
}

function join(head, tail) {
  // A transaction ends before a Blob can be read.
  if (head instanceof Blob || tail instanceof Blob) return new Blob([head, tail]);
  const bytes = new Uint8Array(head.byteLength + tail.byteLength);
  bytes.set(new Uint8Array(head));
  bytes.set(new Uint8Array(tail), head.byteLength);
  return bytes.buffer;
}

async function appendFile(path, data) {
  const key = file(path);
  return keep(data, tail => transact('readwrite', store => {
    const previous = store.get(key);
    previous.onsuccess = () => {
      const head = previous.result;
      store.put(head === undefined ? tail : join(head, tail), key);
    };
  }));
}

const fs = Object.freeze({directories, readFile, writeFile, atomicWriteFile: writeFile, appendFile, readdir, rm});
const storage = Object.freeze({fs});
export { storage as 'import.meta.storage', storedFile as __exactStoredFile };
