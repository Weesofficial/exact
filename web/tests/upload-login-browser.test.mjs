import { expect, test } from 'bun:test';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import photos from '../../modules/registry/declarations/photos.json' with {type: 'json'};
import vision from '../../modules/registry/declarations/vision.json' with {type: 'json'};
import { suiteBrowser } from '../../tools/browser/launch.mjs';
import { webPublisher, withBrowserApp } from './support/browser.mjs';

test('signing out fences pending file reads and upload responses', async () => {
  await withBrowserApp('upload-login', async (_, browser) => {
    const page = await browser.newPage();
    const source = name => readFileSync('js/ts-build/src/web-' + name + '.mjs', 'utf8');
    const modules = {
      '/host.mjs': readFileSync('web/src/modules.js', 'utf8'),
      '/vision.mjs': readFileSync('modules/packages/vision/web/vision.mjs', 'utf8'),
      '/__exact_storage.mjs': source('storage').replace('__EXACT_DATABASE_NAME__', '"test"'),
      '/__exact_http.mjs': source('http').replace('__EXACT_UPLOAD_GRANTS__',
        JSON.stringify({origins: ['self'], prefixes: ['app:/data']})),
      '/rust.mjs': source('rust').replace('__EXACT_RUST_SOURCES__', '{"read": [[], 0]}')
        .replace('__EXACT_RUST_INTEGRITY__', '""').replace('__EXACT_RUST_WORKER__', '""'),
    };
    await page.route('https://app.test/**', route => {
      const body = modules[new URL(route.request().url()).pathname];
      return route.fulfill(body ? {body, contentType: 'text/javascript'} : {body: '', contentType: 'text/html'});
    });
    await page.goto('https://app.test/');
    const expired = await page.evaluate(async bytes => {
      const {modules} = await import('/host.mjs');
      let login = new AbortController();
      const host = modules({}, {
        vision: () => import('/vision.mjs'),
        photos: () => ({implementation() {
          let file;
          return {
            pickMedia() { file = new Blob([new Uint8Array(bytes)]); },
            photo: id => id === 'picked' && file,
            destroy() { file = null; },
          };
        }}),
      }, {}, {}, {login: () => login});
      const crop = image => host.call('vision', 'cropImage', [{image, crop: {x: 0, y: 0, width: 2, height: 2}}]);
      await host.call('photos', 'pickMedia');
      const path = await crop('picked');
      login.abort();
      login = new AbortController();
      const outcomes = await Promise.all(['picked', path].map(id => crop(id).catch(e => e.code)));
      host.destroy();
      return outcomes;
    }, [...readFileSync('modules/packages/vision/tests/corners.png')]);
    expect(expired).toEqual(['NotFoundError', 'NotFoundError']);

    const results = await page.evaluate(async () => {
      const {fs} = (await import('/__exact_storage.mjs'))['import.meta.storage'];
      const {fetch: upload} = await import('/__exact_http.mjs');
      const path = 'app:/data/clip';
      const options = {method: 'PUT', exactBodyFrom: path};
      const outcome = promise => promise.then(() => 'resolved', error => String(error));
      const login = () => {
        const controller = new AbortController();
        globalThis.__exactLogin = {signal: controller.signal, files: () => 'test'};
        return () => controller.abort('signed out');
      };
      const signOut = login();
      await fs.writeFile(path, new Blob(['abc']));
      const read = Blob.prototype.arrayBuffer;
      Blob.prototype.arrayBuffer = function () {
        const pending = read.call(this);
        signOut();
        return pending;
      };
      const bytes = await outcome(fs.readFile(path));
      Blob.prototype.arrayBuffer = read;
      const leave = login();
      const reversed = await outcome(upload('/', {method: 'PUT',
        exactBodyFrom: {path: 'app:/data/missing', start: 5, end: 2}}));
      const omitted = await outcome(upload('/'));
      let sends = 0;
      globalThis.fetch = async () => {
        sends++;
        return {url: 'https://other.test/sink'};
      };
      const first = await outcome(upload('https://other.test/', options));
      const redirected = await outcome(upload('/', options));
      globalThis.fetch = () => {
        const pending = Promise.resolve({url: location.href});
        leave();
        return pending;
      };
      const response = await outcome(upload('/', options));
      return {bytes, response, reversed, omitted, first, redirected, sends};
    });
    expect(results).toEqual({
      bytes: 'signed out', response: 'signed out',
      reversed: 'RangeError: exactBodyFrom: start 5 is after end 2',
      omitted: 'TypeError: GET cannot send exactBodyFrom',
      first: 'TypeError: Grant net.fetch for https://other.test',
      redirected: 'TypeError: Grant net.fetch for https://other.test', sends: 1,
    });

    const rust = await page.evaluate(async () => {
      const login = new AbortController();
      globalThis.__exactLogin = {signal: login.signal};
      let loads = 0;
      globalThis.fetch = async () => {
        loads++;
        return {ok: true, async arrayBuffer() { login.abort('signed out'); }};
      };
      const {run} = await import('/rust.mjs');
      const read = () => run('read', []).catch(String);
      return [...await Promise.all([read(), read()]), await read(), loads];
    });
    expect(rust).toEqual(['signed out', 'signed out', 'signed out', 1]);
  });
});

// A context of the test browser is a private window, where Safari's engine refuses to store a Blob.
test('a private window of WebKit keeps a picked file for an upload', async () => {
  const browser = await suiteBrowser('webkit');
  try {
    const page = await browser.newPage();
    const source = name => readFileSync('js/ts-build/src/web-' + name + '.mjs', 'utf8').replace(/\/\*(login|temporary)\*\/[^]*?\/\*\1\*\//g, '');
    const modules = {
      '/__exact_storage.mjs': source('storage').replace('__EXACT_DATABASE_NAME__', '"test"'),
      '/__exact_http.mjs': source('http').replace('__EXACT_UPLOAD_GRANTS__',
        JSON.stringify({origins: ['self'], prefixes: ['app:/data']})),
    };
    await page.route('https://app.test/**', route => {
      const body = modules[new URL(route.request().url()).pathname];
      return route.fulfill(body ? {body, contentType: 'text/javascript'} : {body: '<input type=file>', contentType: 'text/html'});
    });
    await page.goto('https://app.test/');
    await page.locator('input').setInputFiles({name: 'a.txt', mimeType: 'text/plain', buffer: Buffer.from('abc')});
    const results = await page.evaluate(async () => {
      const {fs} = (await import('/__exact_storage.mjs'))['import.meta.storage'];
      const {fetch: upload} = await import('/__exact_http.mjs');
      const path = 'app:/data/clip', [file] = document.querySelector('input').files;
      const read = async () => new TextDecoder().decode(await fs.readFile(path));
      await fs.writeFile(path, file);
      const picked = await read();
      await fs.appendFile(path, new TextEncoder().encode('def'));
      await fs.appendFile(path, new Blob(['ghi']));
      await fs.appendFile('app:/data/log', file);
      let sent;
      globalThis.fetch = async (_, {body}) => { sent = await body.text(); return {url: location.href}; };
      await upload('/', {method: 'PUT', exactBodyFrom: {path, start: 2, end: 7}});
      // A write that fails for another reason still tells the app.
      const put = IDBObjectStore.prototype.put;
      IDBObjectStore.prototype.put = IDBObjectStore.prototype.add;
      const taken = await fs.writeFile(path, file).then(() => 'resolved', error => error.name);
      IDBObjectStore.prototype.put = put;
      return {picked, all: await read(), sent, taken, names: await fs.readdir('app:/data')};
    });
    expect(results).toEqual({picked: 'abc', all: 'abcdefghi', sent: 'cdefg', taken: 'ConstraintError', names: ['clip', 'log']});
  } finally {
    await browser.close();
  }
});

test.each(['picker', 'saved'])('the visitor upload sends only the selected upright pixels from %s', async source => {
  await withBrowserApp('crop', async (app, browser) => {
    const site = join(app, 'site');
    writeFileSync(join(app, 'app.json'), JSON.stringify({
      app: {id: 'org.exact.fixture.crop', name: 'Crop'}, modules: ['app-sources'],
      packages: [photos.name, vision.name],
      grants: ['fs.read app:/data/photo'],
      dataActor: source === 'saved' ? {scope: 'session-reset', sources: ['sendPhoto']} : undefined,
    }));
    writeFileSync(join(app, 'app.contract'), `use pickMedia, PhotoAsset from "${photos.name}"
use cropImage, VisionBox from "${vision.name}"

component App:
  state photo = ""
  mutation picked as shape PhotoAsset[] then prepare
  mutation invalid as shape string on failed(e):
    send cropped = cropImage(image=photo, crop=VisionBox(x=2.4, y=1.2, width=4.5, height=3.6))
  mutation cropped as shape string then upload
  mutation status as shape number

  action choose:
    send picked = pickMedia()
  action prepare:
    let id = (picked ?? []).at(0)?.id ?? ""
    photo = id
    send invalid = cropImage(image=id, crop=VisionBox(x=2, y=1, width=8, height=4))
  action receive(files: Picked[]):
    photo = files.at(0)?.path ?? ""
    send invalid = cropImage(image="app:/data/photo2", crop=VisionBox(x=2, y=1, width=5, height=4))
  action upload:
    send status = sendPhoto(cropped ?? "")
  view:
    column:
      button "Choose" press=choose
      input type="file" aria-label="Save" change=receive
      text \`\${status ?? 0}\`
`);
    writeFileSync(join(app, 'app.ts'), `import { fetch } from "exact:http"
export const grants = "net.fetch self\\nfs.read app:/tmp/picked"
export async function pickFiles(files: File[]) {
  const [file] = files
  const path = "app:/data/photo"
  await import.meta.storage.fs.writeFile(path, file)
  await import.meta.storage.fs.writeFile(path + "2", file)
  return [{path, name: file.name, type: file.type, size: file.size}]
}
export async function sendPhoto(path: string) {
  const response = await fetch("/visitor", {
    method: "PUT", headers: {"Content-Type": "image/png"}, exactBodyFrom: path
  })
  return response.status
}`);
    const build = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', app, '--out', site]);
    expect(build.exitCode, build.stdout.toString() + build.stderr.toString()).toBe(0);
    const received = [];
    const server = Bun.serve({
      hostname: '127.0.0.1', port: 0,
      async fetch(request) {
        const path = new URL(request.url).pathname;
        if (request.method === 'GET') return new Response(Bun.file(join(site, path === '/' ? 'index.html' : path)));
        received.push([request.method, path, request.headers.get('content-type'), await request.bytes()]);
        return new Response(null, {status: 201});
      },
    });
    try {
      const page = await browser.newPage();
      page.setDefaultTimeout(5000);
      await page.goto(server.url.href);
      const photo = 'modules/packages/vision/tests/corners.png';
      if (source === 'saved') {
        await page.getByLabel('Save').setInputFiles(photo);
      } else {
        const chooser = page.waitForEvent('filechooser');
        await page.getByText('Choose').click();
        await (await chooser).setFiles(photo);
      }
      await page.getByText('201').waitFor();
      expect(received).toHaveLength(1);
      expect(received[0].slice(0, 3)).toEqual(['PUT', '/visitor', 'image/png']);
      const pixels = await page.evaluate(async bytes => {
        const bitmap = await createImageBitmap(new Blob([new Uint8Array(bytes)]));
        const {width, height} = bitmap;
        const ctx = new OffscreenCanvas(width, height).getContext('2d');
        ctx.drawImage(bitmap, 0, 0);
        const rgb = (x, y) => [...ctx.getImageData(x, y, 1, 1).data].slice(0, 3);
        return [width, height, rgb(0, 0), rgb(4, 0), rgb(0, 3), rgb(4, 3)];
      }, [...received[0][3]]);
      expect(pixels).toEqual([5, 4, [255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 0]]);
    } finally {
      server.stop(true);
    }
  });
}, 30000);
