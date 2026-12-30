import { __exactStoredFile as storedFile } from './__exact_storage.mjs';

const { origins, prefixes } = __EXACT_UPLOAD_GRANTS__;

function checkOrigin(url) {
  if (!['http:', 'https:'].includes(url.protocol) ||
      !origins.some(origin => url.origin === (origin === 'self' ? location.origin : origin))) {
    throw new TypeError('Grant net.fetch for ' + url.origin);
  }
}
/*rust*/
// Only a page with Rust sources gets the text between these marks. `web-rust.mjs` gives its own `send`.
export { checkOrigin };
/*rust*/
export async function fetch(url, {method = 'GET', headers, exactBodyFrom, body, exactBodyTo} = {}/*rust*/, send/*rust*/) {
  const target = new URL(url, location.href);
  checkOrigin(target);
  method = method.toUpperCase();
  if (method === 'GET' || method === 'HEAD') throw new TypeError(method + ' cannot send exactBodyFrom');
  if (body !== undefined || exactBodyTo !== undefined) {
    throw new TypeError('Use exactBodyFrom alone for a web upload');
  }
  const {path, start = 0, end} = typeof exactBodyFrom === 'string' ? {path: exactBodyFrom} : exactBodyFrom ?? {};
  for (const [name, value] of [['start', start], ['end', end]]) {
    if (value !== undefined && (!Number.isSafeInteger(value) || value < 0)) {
      throw new TypeError(`exactBodyFrom: ${name} must be a whole number of bytes`);
    }
  }
  if (end !== undefined && end < start) {
    throw new RangeError(`exactBodyFrom: start ${start} is after end ${end}`);
  }
  if (typeof path !== 'string' || !prefixes.some(prefix => path === prefix || path.startsWith(prefix + '/'))) {
    throw new TypeError('Grant fs.read for the exactBodyFrom path');
  }
  const fields = new Headers(headers);
  if (fields.has('content-length')) throw new TypeError('The browser sets Content-Length');
  const file = /*temporary*/__exactLogin.temporary?.(path) ?? /*temporary*/await storedFile(path);
  // A private window of Safari's engine holds ArrayBuffers, and so do databases from before Blob support.
  const blob = file instanceof Blob ? file : new Blob([file]);
  const stop = end === undefined ? blob.size : end;
  if (stop < start || stop > blob.size) {
    throw new RangeError(`exactBodyFrom: ${path} has ${blob.size} bytes, not the bytes from ${start} to ${stop}`);
  }
  const response = await /*rust*/(send ?? /*rust*/globalThis.fetch/*rust*/)/*rust*/(target, {
    method, headers: fields, body: blob.slice(start, stop), credentials: 'omit',
    /*login*/signal: __exactLogin.signal,/*login*/
  });
  /*login*/__exactLogin.signal.throwIfAborted();/*login*/
  checkOrigin(new URL(response.url));
  return response;
}
