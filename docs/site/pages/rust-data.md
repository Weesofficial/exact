# Answer data requests in Rust

A `resource` can get its data from a function you write in Rust. Use Rust when you already have the logic in a crate, or when a calculation is too slow in TypeScript. For ordinary app logic, use [`app.rs`](rust.md) or [`app.ts`](typescript.md).

There are two forms, and an app uses one of them:

| | [Fixed answers](#fixed-answers) | [Live queries](#live-queries) |
| --- | --- | --- |
| Rust runs | Once, before you build | Each time the app asks |
| Arguments | Known when you build | Any value, such as a page number |
| Web | Yes | Beside `app.ts`, in [trusted browser sources](../../@main/web/DATA.md#send-the-parts-from-rust) |
| iOS | Yes, from a clone | Yes, from a clone |
| Linux | Yes | Yes |
| macOS | No | Yes, from a clone |
| Android | No | Yes, from a clone on macOS or Linux |
| Windows | No | Yes, from a clone on Windows |
| `exact test` | Yes | Yes |

On iOS, macOS, Android, Linux, Windows and the web, a resource, a mutation or `app.ts` can call Rust, and the crates it uses, through [a module of the app](../../@main/modules/AUTHORING.md#write-a-provider-in-rust). `app.ts` has [limits on Linux and Windows](typescript.md#wait-for-a-promise). On Linux, an app with such a module can use live queries and no fixed answers.

Both forms use the `exact-data-seam` and `exact-logic-abi` crates from a clone of the Exact repository. Put the app beside the clone, called `exact/` here. In the app directory, run `cp ../exact/rust-toolchain.toml .` so rustup selects the same compiler for both. Use a separate app directory for each example.

## Fixed answers

Fixed answers suit data that changes only when you publish, such as a catalogue or a list of articles. A tool runs your Rust once and saves the answers. The app ships the answers and none of the Rust: on the web, they are already in the page.

`app.contract` names the function and the type of its answer:

```contract
type Article = {
  id: number,
  title: string,
}

component App:
  resource articles = articles() as shape Article[]
  view:
    main:
      column gap=12 padding=16:
        for article in articles key=article.id:
          text article.title testId=`article-${article.id}`
```

`app.json` names the crate:

```json
{
  "app": { "id": "com.example.reader", "name": "Reader" },
  "rust": { "module": { "package": "reader-data" } }
}
```

The crate goes in `rust/`. This is `rust/Cargo.toml`:

```toml
[workspace]

[package]
name = "reader-data"
version = "0.1.0"
edition = "2021"
publish = false

[lib]
crate-type = ["cdylib"]

[dependencies]
exact-data-seam = { path = "../../exact/data/seam" }
exact-logic-abi = { path = "../../exact/logic/abi" }
```

And `rust/src/lib.rs`:

```rust
use exact_data_seam::{DataError, DataSource, Value};

struct Reader;

const TITLES: [&str; 3] = ["Field notes", "Tides this week", "A quieter harbor"];

impl DataSource for Reader {
    fn query(&mut self, source: &str, _args: &[Value]) -> Result<Value, DataError> {
        match source {
            "articles" => Ok(articles()),
            other => Err(DataError::UnknownSource(other.into())),
        }
    }
}

fn articles() -> Value {
    let rows = TITLES
        .iter()
        .enumerate()
        .map(|(i, title)| Value::record(vec![Value::Number((i + 1) as f64), Value::str(title)]))
        .collect();
    let field_names = Value::list(vec![Value::list(vec![Value::str("id"), Value::str("title")])]);
    Value::record(vec![field_names, Value::list(rows)])
}

exact_logic_abi::export!(Reader, Reader, stateless);
```

A record in a `Value` has positions, not names, so its values follow the order of the fields in the Contract type. A fixed answer that contains records also starts with a list of their field names, one list for each record type. The build uses it to check the order.

### Save the answers

Build the tool once, from the root of the clone:

```sh
rustup target add wasm32-unknown-unknown
cargo build --locked -p exact-web-bake
export EXACT_WEB_BAKE="$PWD/target/debug/exact-web-bake"
```

Save this test as `app.test.contract` beside `app.contract` to check the first saved title.

```contract-test
test "a saved article":
  clock settle
  expect text "article-1" == "Field notes"
```

In the app directory, save the answers, run the test and build the site.

```sh
"$EXACT_WEB_BAKE" snapshot . > answers.json && mv answers.json rust/answers.json
exact test
exact --static-web build . --out dist
```

Commit `rust/answers.json`. Run the tool again after you change the crate, its name, or the name, arguments or types of a query. An Exact update can also need fresh answers. A change to the views alone does not. iOS and Linux read the saved file, and stop with `Rust snapshot failed` when it is missing or no longer matches. `exact test` uses the file when there is one, and otherwise runs the crate. The web always runs the crate, so it needs the tool.

### Limits

- The crate is one file, `rust/src/lib.rs`, that uses only the standard library and the two Exact crates. It cannot read a file, the clock or the network.
- Every `resource` that Rust answers needs arguments that are known when you build.
- The app has no `app.ts`: a crate in `rust/` with saved answers cannot share the app with one.
- A saved file holds up to 1,024 answers and 16 MiB.

## Live queries

Live queries suit data that depends on what the person does. They run in `exact test`, in a session you open with `exact open`, on Linux and in standalone Android, macOS, iOS and Windows apps. On the web, a Rust crate answers them beside `app.ts` in [trusted browser sources](../../@main/web/DATA.md#send-the-parts-from-rust).

On Linux the app can also have [canvases that its own Rust and shaders draw](../../@main/contract/reference/docs/recipes/gpu-module.md#build-for-linux).

For [context menus](interactions.md#a-menu-on-selectable-text) on Linux, install the two presenters of such an app with the `context-menus` feature, from your Exact checkout:

```sh
cargo install --locked --profile linux --path host/linux --features query-clock,context-menus --bin exact-linux-queries --bin exact-linux-timed-queries
```

A row that a query returns opens its menu by a right click, the Menu key or Shift+F10. When a new answer removes the row, the menu closes and its commands no longer run.

```contract
type Article = {
  id: number,
  title: string,
}

component App:
  state page = 1
  action next:
    page = page + 1
  resource articles = articles(page) as shape Article[]
  view:
    main:
      column gap=12 padding=16:
        for article in articles key=article.id:
          text article.title testId=`article-${article.id}`
        button "Next page" press=next testId="next"
```

This form has two crates. `data/` holds the code, and `logic/` exports it. Use the same `app.json` as above with `rust.module.package` set to `reader-logic`. Leave out the `rust/` directory.

| File | Contents |
| --- | --- |
| `data/Cargo.toml` | A library named `reader-data` with `exact-data-seam = { path = "../../exact/data/seam" }` as its only dependency |
| `data/src/lib.rs` | The `DataSource` |
| `logic/Cargo.toml` | A `cdylib` named `reader-logic` that depends on `reader-data = { path = "../data" }` and `exact-logic-abi = { path = "../../exact/logic/abi" }` |
| `logic/src/lib.rs` | `exact_logic_abi::export!(reader_data::Reader, reader_data::Reader);` |

`data/src/lib.rs` answers with the plain value, without the field names:

```rust
use exact_data_seam::{DataError, DataSource, Value};

pub struct Reader;

const TITLES: [&str; 5] = [
    "Field notes",
    "Tides this week",
    "A quieter harbor",
    "Reading the wind",
    "Winter moorings",
];
const PAGE: usize = 2;

impl DataSource for Reader {
    fn query(&mut self, source: &str, args: &[Value]) -> Result<Value, DataError> {
        match source {
            "articles" => articles(args),
            other => Err(DataError::UnknownSource(other.into())),
        }
    }
}

fn articles(args: &[Value]) -> Result<Value, DataError> {
    let page = match args {
        [page] => page.as_number(),
        _ => None,
    }
    .filter(|n| *n >= 1.0 && n.fract() == 0.0)
    .ok_or_else(|| DataError::BadArguments("expected a page from 1".into()))?;
    let rows = TITLES
        .iter()
        .enumerate()
        .skip((page as usize - 1).saturating_mul(PAGE))
        .take(PAGE)
        .map(|(i, title)| Value::record(vec![Value::Number((i + 1) as f64), Value::str(title)]))
        .collect();
    Ok(Value::list(rows))
}

#[test]
fn past_the_last_page() {
    for page in [4.0, 1e30] {
        assert_eq!(articles(&[Value::Number(page)]).unwrap(), Value::list(vec![]));
    }
}
```

Run `cargo test --manifest-path data/Cargo.toml` from the app directory. Even a very large page number should give an empty list. To check the button and the titles together, save this as `app.test.contract` and run `exact test`.

```contract-test
test "the next page brings new titles":
  clock settle
  expect text "article-1" == "Field notes"
  tap "next"
  clock settle
  expect text "article-3" == "A quieter harbor"
```

`exact test` compiles the crate first, so the first run is slow. On a Mac with Xcode, use the CLI built from the same checkout as your crates. Run `exact build macos` or `exact build ios --sdk simulator`. For an iOS device, build with `exact build ios --sdk device --unsigned` and sign the bundle separately. Rebuild after editing Rust. Each window runs the queries on its own worker and keeps the same data source as the page changes.

For Android, run `exact build android` from a checkout on macOS or Linux. Use that same checkout for the two Exact dependencies. Rebuild the APK after editing Rust. You can declare `surfaces` in `app.json`.

On Windows, use a CLI built from the same checkout as both Exact dependencies. Install Rust and the Desktop development with C++ workload of Visual Studio Build Tools. From the reader directory, run the following commands in PowerShell.

```powershell
exact check windows
exact build windows
.\target\exact-windows\build\Reader\Reader.exe
```

Press **Next page** to change “Field notes” to “A quieter harbor”. For automatic rebuilds, run `exact dev windows`. It watches the data crate, its local dependencies and the workspace files they use. A socket or terminal thread can [wake the window](#show-values-as-they-arrive) without a button press.

Use this path for resource queries in an app without a collection or signed updates. Except on the web, leave out `app.ts`, `app.ibc` and `host.macos.store`, and do not call the Rust data source from a mutation. A prebuilt host cannot link the crate, so `exact dev ios` builds a standalone app from the checkout. You can use HTTP resources and mutations alongside live queries.

On iOS, macOS, Android and Windows, a resource or mutation can also call [a local module](../../@main/modules/AUTHORING.md). For example, run `exact module new meter`, add `use read from "local/meter"` above `type Article`, and add `mutation answer as shape string` inside `App`. Replace the reader’s `next` action to ask the module for a reading and Rust for the next page.

```text
  action next:
    send answer = read()
    page = page + 1
```

On Linux, an app can also have local modules or `copyText` beside its live queries. It then has no `app.ts`, collection or reminders. Its data crate can [keep a secret](#keep-a-secret) and [use files](#read-and-write-files) as in an app without a module.

A module on Linux saves its files in `app:/data/modules/<name>`. With these methods in the data source, `resource report = report() as shape string` shows the `report.txt` that `local/meter` saved in its `data_dir()`:

```rust
fn grants(&self) -> &str {
    "fs.read app:/data/modules/meter"
}

fn answer(&mut self, _: &mut Store, source: &str, _: &[Value]) -> Result<Answer, DataError> {
    match source {
        "report" => Ok(Answer::Later(storage::request(
            "fs.readFile",
            &[("path", "app:/data/modules/meter/report.txt")],
        ))),
        other => Err(DataError::UnknownSource(other.into())),
    }
}

fn parse(&mut self, _: &mut Store, _: &str, _: &[Value], outcome: Outcome) -> Result<Answer, DataError> {
    let report = storage::file(outcome)?.unwrap_or_default();
    Ok(Value::str(&String::from_utf8_lossy(&report)).into())
}
```

To build for Linux, point both crates at the same Linux SDK, as [Caltrain](caltrain.md#build-for-linux) does.

### Draw a canvas with the same crate

`data/` can also draw a `canvas`. Name each surface and its number of arguments in `canvas_surfaces`, draw it in `draw_2d`, and add `exact_logic_abi::export_draw!(reader_data::Reader);` to `logic/src/lib.rs`. [Caltrain](caltrain.md) draws its line map this way.

- **iOS and Linux** show the drawing. On iOS, an app that draws a canvas cannot send HTTP requests yet.
- **Android** shows only the elements inside the `canvas`. Put there what a person must be able to read.
- **macOS** cannot show a canvas drawn by `data/`, so `exact check macos` refuses an app with `export_draw!`.

On iOS, the type in `export_draw!` must match the type in `export!`. Exact links the crate once and makes a separate `DataSource` for each worker. Pass what the drawing needs as arguments of its surface because the drawing worker and the query worker share no fields.

On iOS, a canvas whose surface is missing from `canvas_surfaces` shows only the elements inside it. The app then builds only if `draw_2d` draws another of its canvases.

A [shader canvas](../../@main/contract/reference/docs/recipes/gpu-shader.md) from `@exact/shader` needs no entry in `canvas_surfaces` and no `export_draw!`. Android draws it, and iOS and macOS draw it as a still picture. On all three, `exact check` refuses the app if it also has a canvas for `draw_2d`.

### Use other crates

`data/` is an ordinary Cargo package in `exact test`, in `exact open`, in standalone Windows, Android and Apple apps and in an app that you build for Linux. It can depend on any crate, take values and dependencies from your Cargo workspace, use your other crates by `path`, and have a `build.rs`.

A crate that Exact does not use itself needs a lock of your own. After you add one, write the lock and commit it:

```sh
cargo generate-lockfile --manifest-path data/Cargo.toml
```

Cargo puts `Cargo.lock` beside `data/Cargo.toml`, or at the root of your workspace. Exact builds the versions in it, and downloads a crate only when Cargo does not have it yet. When the lock misses a crate, the error gives the command that adds it.

Cargo runs in `data/`, so a `.cargo/config.toml` there or in a folder above applies, for example for a private registry or vendored crates. A build script runs again when a file that it names in `cargo:rerun-if-changed` changes, also one outside `data/`. It does not run again when only an environment variable changes.

### Build a Linux package with other crates

`exact build linux` and `exact dev linux` use the same lock, Cargo configuration and toolchain file as `exact test`. The package records the SHA-256 of your `Cargo.lock`, and `exact build linux --json` shows it as `host.app_lock`. A `data/` crate that needs nothing of its own builds from the Linux SDK alone, so its lock is not used. Such a crate has `exact-data-seam` as its only dependency, and no build script, Cargo configuration, patches or values from your workspace. In an app with a canvas, its edition is also 2021.

`exact build linux --release` optimizes the crates. `exact dev linux` builds them unoptimized. It builds again when you save a file in one of your local crates or a file that a build script names in `cargo:rerun-if-changed`, also outside the app directory.

- **Set variables for a build script in `.cargo/config.toml`,** under `[env]`. A Linux build leaves out the variables of your shell, except those that find Cargo and reach the network. In an app with a canvas, a build script also sees `LD_LIBRARY_PATH`, `PKG_CONFIG`, `PKG_CONFIG_PATH`, `PKG_CONFIG_SYSROOT_DIR` and `EXACT_SPIRV_VAL`, which build the canvas.
- **Use one path to the SDK.** It can lead through a symbolic link, but every crate that depends on `exact-data-seam` must use the same path. Otherwise the error gives the line to write.
- **The first build needs a network.** Cargo checks each download against the checksum in the lock and keeps it in the folder that `CARGO_HOME` names. Later builds with the same lock need no network.
- **For a machine without a network,** vendor your crates together with those of the Linux SDK. Give the absolute path of the SDK, and put the configuration that the command prints in `.cargo/config.toml` in the app directory:

```sh
cargo vendor --manifest-path data/Cargo.toml --sync "$(realpath ../linux-sdk)/Cargo.toml"
```

In an app with a canvas and signed updates, keep every file that `data/` reads during the build inside `data/` or your other local crates, because each update checks that they are the same. The build refuses a file from anywhere else, such as one that a build script names in `cargo:rerun-if-changed`.

### Keep state between queries

A `DataSource` with fields starts from its `Default`. Exact makes one when the first query arrives and keeps it for the session, so it can hold a cache, a channel or a connection. On Linux, a query that crashes or takes longer than eight seconds ends that one, and the next query starts from `Default` again. Derive `Default`, or implement it to set up the state:

```rust
#[derive(Default)]
pub struct Reader {
    opened: std::collections::HashSet<u64>,
}
```

For `exact test`, Exact looks in `data/src/lib.rs` for one line that starts with `impl DataSource for`. When the implementation is in another file, name its type in `data/Cargo.toml`. The type and the modules on its path must be `pub`.

```toml
[package.metadata.exact]
data-source = "feeds::Reader"
```

The standalone iOS, macOS, Android and Windows builds take the type from `logic/src/lib.rs`. If you also name it in `Cargo.toml`, the two paths must agree. For a source with state, use `default()` in the export.

```rust
exact_logic_abi::export!(reader_data::feeds::Reader, reader_data::feeds::Reader::default());
```

### Show values as they arrive

A source can wait for new values on a thread of its own, such as a socket or a file watcher, and wake its session when one arrives. The session then runs the mounted queries again, and the view shows the new answers.

Keep a `Native` in the source and return a clone from `native`. Give the thread the handle that `waker` returns:

```rust
use exact_data_seam::{DataError, DataSource, Native, Value};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};

#[derive(Default)]
pub struct Reader {
    native: Native,
    unread: Option<Arc<AtomicU64>>,
}

impl DataSource for Reader {
    fn native(&self) -> Option<Native> {
        Some(self.native.clone())
    }

    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        if source != "unread" {
            return Err(DataError::UnknownSource(source.into()));
        }
        let unread = self.unread.get_or_insert_with(|| {
            let (unread, wake) = (Arc::new(AtomicU64::new(0)), self.native.waker());
            let count = unread.clone();
            std::thread::spawn(move || loop {
                // Read from a socket here.
                std::thread::sleep(std::time::Duration::from_secs(1));
                count.fetch_add(1, Ordering::SeqCst);
                wake.wake_by_ref();
            });
            unread
        });
        Ok(Value::Number(unread.load(Ordering::SeqCst) as f64))
    }
}
```

Store the value before you wake, and return what is stored from `query`. Several wakes can lead to one read, so keep every value that must be seen, such as each line of a log.

- **A wake runs each mounted query of this source again.** HTTP resources and other modules keep what they have.
- **A wake waits for the queries that are running.** It does nothing after the window closes or the source ends. Your thread keeps running until it returns, so let it stop when its connection closes.
- **On Apple Watch a wake does nothing.** The queries run again when their arguments change.

In `exact test`, wait for a value in real time with `clock until state unread == 3 within 5000`.

### Keep a secret

A source can keep small strings, such as a sign-in token, in the secret store of the device. Name each one with a `secret.keep` line in `grants`, and implement `answer` in place of `query`. Its `Store` holds what the device keeps:

```rust
use exact_data_seam::{Answer, DataError, DataSource, Store, Value};

pub struct Reader;

impl DataSource for Reader {
    fn grants(&self) -> &str {
        "secret.keep reader.token"
    }

    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }

    fn answer(&mut self, store: &mut Store, source: &str, _: &[Value]) -> Result<Answer, DataError> {
        match source {
            "signedIn" => {
                if store.get("reader.token").is_none() {
                    store.set("reader.token", &new_token()?)?;
                }
                Ok(Value::Bool(true).into())
            }
            other => self.query(other, &[]).map(Answer::Now),
        }
    }
}
```

`set` keeps a value and `forget` removes it. The host keeps the changes when `answer` returns a value. If it returns an error, or the app no longer waits for this query because an argument changed or the window closed, nothing changes.

- **Write the grants as one string,** quoted or raw, because the build reads them without running your code. A name outside them fails the query with `secret reader.token is not granted`.
- **Exact reads the secrets before each query of the source.** While the device refuses them, every query of the source fails, also one that uses no secret.
- **iOS and macOS** use the Keychain, under the `app.id` in `app.json`. For a Mac app, [sign it as for `exact:secrets`](platforms/macos.md#keep-a-secret-on-the-mac).
- **Linux** uses the desktop keyring. Install the presenter with the `query-secrets` feature, which needs `libsecret`: add it after `query-clock` in the command under [Live queries](#live-queries). An app with a local module or `copyText` needs no such presenter. Its build links the keyring from the Linux SDK, and needs the development files of `libsecret`. A query fails while the keyring is locked or does not run. An app with live activities, a [canvas drawn in Rust](#draw-a-canvas-with-the-same-crate) or signed updates cannot keep a secret in Rust.
- **`exact test`** starts each test with an empty store. Set a value with [`stored secret`](testing.md#steps), or make the next read fail with `fail secret`.
- **Android** seals each value with a key in Android Keystore. A standalone app keeps the values across launches. Clearing the app’s data removes them.
- **Windows** keeps up to 2,560 UTF-8 bytes per value in Credential Manager. Development builds and installed apps have separate entries for the same `app.id`.
- **`exact open` and Apple Watch** refuse the grant or the query by name.

To try this in the reader without a sign-in service, replace `&new_token()?` with `"sample"`. To see which launch saves the value, add `return Ok(Value::Bool(false).into());` just after `store.set`. Use this view and run `exact build android` or `exact build windows`:

```contract
component App:
  resource signedIn = signedIn() as shape bool
  view:
    text (signedIn ? "Found the token" : "Saved the token")
```

A policy after the name, such as `user-presence`, works only in `app.ts`.

### Read and write files

A source can keep files in the folders of its app. Name the paths with `fs.read` and `fs.write` lines in `grants`. Then answer with a request, and finish in `parse`, which gets the result:

```rust
use exact_data_seam::{storage, Answer, DataError, DataSource, Outcome, Store, Value};

pub struct Notes;

impl DataSource for Notes {
    fn grants(&self) -> &str {
        "fs.read app:/data"
    }

    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }

    fn answer(&mut self, _: &mut Store, source: &str, _: &[Value]) -> Result<Answer, DataError> {
        match source {
            "note" => Ok(Answer::Later(storage::request("fs.readFile", &[("path", "app:/data/note.txt")]))),
            other => Err(DataError::UnknownSource(other.into())),
        }
    }

    fn parse(&mut self, _: &mut Store, _: &str, _: &[Value], outcome: Outcome) -> Result<Answer, DataError> {
        // Nothing if there is no such file.
        let note = storage::file(outcome)?.unwrap_or_default();
        Ok(Value::str(&String::from_utf8_lossy(&note)).into())
    }
}
```

To read the note only while signed in, return `"secret.keep reader.token\nfs.read app:/data/note.txt"` from `grants`. In `answer`, change `_: &mut Store` to `store: &mut Store` and put this guard before the `match`.

```rust
if store.get("reader.token").is_none() {
    return Ok(Value::str("").into());
}
```

The same store is available in `parse`. On sign-out, unmount the note resource to cancel any pending read. Call `store.forget("reader.token")?` in a successful query to remove the token for future reads.

`parse` can return another `Answer::Later`, for example to write after it reads. `storage::file` gives the bytes of a file, and `storage::response` gives the result of any other operation as JSON.

| Operation | Arguments beside `path` | Result |
| --- | --- | --- |
| `fs.readFile` | | The bytes |
| `fs.writeFile`, `fs.atomicWriteFile`, `fs.appendFile` | `text`, or `base64` for bytes | `null` |
| `fs.mkdir`, `fs.rm` | | `null` |
| `fs.rename`, `fs.copyFile` | `destination` | `null` |
| `fs.stat` | | `size`, `isFile`, `isDirectory`, `modifiedMs` |
| `fs.readdir` | | The names |

- **A path starts with `app:/data/`, `app:/cache/` or `app:/tmp/`.** Make a folder with `fs.mkdir` before you write in it. On Android, iOS and macOS an `image` can show a picture that you save under `app:/data/`.
- **A query that the app no longer waits for stops at its next operation,** and `parse` does not run. An operation that has started finishes, so replace an important file with `fs.atomicWriteFile`.
- **A path outside the grants** reaches `parse` as an error, such as `fs.read app:/data/note.txt is not granted`. Write the grants as one string, as for a secret.
- **Android, iOS, macOS and Windows** serve these requests in a standalone build. **Linux** needs a presenter with the `query-files` feature: add it after `query-clock` in the command under [Live queries](#live-queries). An app with a local module or `copyText` needs no such presenter. An app with live activities, a [canvas drawn in Rust](#draw-a-canvas-with-the-same-crate) or signed updates cannot use them there.
- **`exact test`** gives each test empty folders.
- **`exact open` and Apple Watch** refuse the grant or the request by name.

## What a query can do

- **Exact calls `answer`, which calls `query` unless you implement it,** `grants` for [secrets](#keep-a-secret), and `native` once for [wakes](#show-values-as-they-arrive). The `DataSource` trait has other methods, and Exact calls only `parse` among them, after a [storage request](#read-and-write-files). Any other request in `Answer::Later` fails the query. The web differs: a source beside `app.ts` [can make HTTP requests and send app files](../../@main/web/DATA.md#send-the-parts-from-rust), and has no wakes, secrets or storage requests.
- **A query returns when it is done.** There is no `async` form. A slow one delays the queries after it, and the screen stays responsive.
- **An error becomes the resource's `Failed` case.** Return `DataError::BadArguments` for a wrong argument. Avoid panics in a query.

[Match the cases of a resource](contract.md#resources-and-mutations) shows how a view handles a failure.

For a Mac app that needs local writes, `host.macos.store` selects a separate interface in `store.rs`.
