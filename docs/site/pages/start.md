# Run your first Exact app

The [Hello example](https://github.com/expo/exact/tree/main/apps/hello) displays one line of text. Start with the web to check your setup, then try another platform. You can skip the platform and TypeScript tools for Hello on the web.

If you already use Exact 2, keep that checkout and [start in a separate directory](migrate.md).

To have a coding agent build an app, replace the first line of this prompt with your idea.

```prompt Build an app with Exact
Build this app with Exact: <describe the app and the platforms it runs on>.

Read https://exact.expo.dev/docs/start.md and follow it to install `exact` and create the app's directory. Ask before installing any missing tools.

Read https://exact.expo.dev/docs/agents/contract-card.md before writing Contract. In the Exact clone it is `contract/reference/CARD.md`. It lists every function, tag and test step. Look up unfamiliar names with `cargo run --locked -p contract -- vocab <name>` in the Exact clone.

Write the views, state and actions in `app.contract`:
- Write an element as `button "Add" press=add testId="add"`. Indent its children by two spaces under a line that ends with `:`.
- Build a record by its type's name, as in `Item(id=1, name="Milk", done=false)`. Copy one with changes as `item with { done: true }`.
- Give each screen, and each step of a form, its own route. Keep what a person types in the state of that screen and not in the root, so that a reload keeps it and the next person does not see it. If `exact check web` warns with `web.kept-values-disabled`, keep it in a `persist` record that names its owner. See https://exact.expo.dev/docs/learn/forms.md.
- Use `persist` only for a number, string, bool or record, or an option or list of them, in the root component. To keep records across launches, see https://exact.expo.dev/docs/learn/data.md. Collections run in standalone iOS apps and on Android, macOS and Linux. On iOS, an app that keeps a collection without sign-in cannot declare `routes`. The web and Windows refuse collections.
- Give every control, and every value a test reads, a `testId`.

Build one feature at a time. After each one:
1. Run `exact check` and fix every error. For an example of an error, run `exact explain` with its ID, as in `exact explain type-unknown-name`.
2. Add a test to `app.test.contract` and run `exact test`.
3. On macOS or Linux, run `exact verify`, which walks the app's screens, URLs and requests.

At the end, run `exact fmt --canonical`, then `exact check <platform>` for each of `web`, `ios`, `macos`, `android`, `linux` and `windows` that the app runs on. Rerun `exact test`. On macOS or Linux, also rerun `exact verify`. Report what each command printed and explain any claim that `exact verify` lists as false or unknown.

Show me the files to edit and how to open the app on each platform. Use `exact dev` for the web, iOS, macOS, Linux and Windows. For Android and the terminal, follow the platform guides at https://exact.expo.dev/docs/platforms.md.
```

## Install Exact

Exact builds from source. Install [Git](https://git-scm.com), [rustup](https://rustup.rs/) and the version of [Bun](https://bun.com/) in [package.json](https://github.com/expo/exact/blob/main/package.json). You also need a C compiler and linker. On Windows, install the [C++ build tools](platforms/windows.md#install-the-tools) and run the shell commands in Git Bash.

### Get the source

Clone the repository and install the `exact` command.

```sh
git clone https://github.com/expo/exact.git
cd exact
bun install --frozen-lockfile
cargo install --locked --path cli
exact setup
```

The first `cargo` command makes `rustup` fetch the Rust version that [rust-toolchain.toml](https://github.com/expo/exact/blob/main/rust-toolchain.toml) pins. The install takes several minutes and puts `exact` in Cargo's `bin` directory, which `rustup` adds to your `PATH`. Keep the clone because `exact` uses its sources to build apps. To update, run `git pull` in the clone and repeat the `bun install` and `cargo install` commands.

`exact setup` checks for the main build tools on this computer. On a Mac with Xcode selected and the Android SDK installed, the platform list looks like this.

```text
setup (aarch64-apple-darwin)
  web ready (local-no-platform-sdk)
  ios ready (local-xcode)
  macos ready (local-xcode)
  linux unavailable — Linux alpha builds require a Linux x86-64 machine with GTK 4
  windows unavailable — Running and building need Windows. `exact check windows` works on any computer.
  android ready (local-android-sdk)
```

Some guides run commands from the clone with `target/debug/exact` instead of the installed command. `cargo build --locked -p exact-cli --bin exact` builds that copy.

## Install platform tools

For the web, [create an app](#create-an-app) now. For other platforms, follow the guide for your target.

| Platform | Build on | Tools |
| --- | --- | --- |
| [Web](../../@main/web/AUTHORING.md) | Any computer | Nothing more |
| [iOS](platforms/ios.md) | A Mac with Apple silicon | Xcode and the Rust target `aarch64-apple-ios-sim` |
| [macOS](platforms/macos.md) | A Mac with Apple silicon | Xcode |
| [Android](platforms/android.md) | A Mac or Linux computer | JDK 17 or later, the Android SDK and NDK, Kotlin and the Rust target `aarch64-linux-android` |
| [Linux](platforms/linux.md) | Linux x86-64 | GTK 4.14 development files, and the Linux presenters from the clone |
| [Windows](platforms/windows.md) | Windows x64 or Arm | The Visual Studio C++ build tools, and the Windows programs from the clone |
| [Terminal](platforms/terminal.md) | A Mac or Linux computer | `exact-tui-build` and `exact-tui-stub` from the clone |

From the clone, add the Rust targets for the platforms you plan to use. To add both the iOS Simulator and Android targets, run the following command.

```sh
rustup target add aarch64-apple-ios-sim aarch64-linux-android
```

### TypeScript tools

Skip this step for Hello and for terminal apps. Install esbuild and the TypeScript compiler if you use `app.ts` on macOS, Windows, Linux, Android or in a standalone iOS build. Android also needs `exact-ts-build` from the clone.

- The web can build ordinary relative imports such as `./text` without these tools, but reports `web.ts-check-skipped`. You need the tools to import app-owned `local/*` modules or bundle [trusted browser sources](../../@main/web/DATA.md#trusted-browser-sources) from `app.ts`.
- Install the tools for `exact test` if `app.ts` imports other files or the app declares public settings.

On Windows, follow the [PowerShell setup for x64 and Arm](https://github.com/expo/exact/blob/main/host/windows/README.md#calculate-a-table). Stop before the commands that build and run Sheet.

On macOS or Linux, run these commands from the clone. Set `platform` to `darwin-arm64` on Apple silicon or `linux-x64` on Linux x86-64. The last command is only for Android.

```sh
platform=darwin-arm64
tools="${XDG_CACHE_HOME:-$HOME/.cache}/exact/ts-tools"
root="$tools/esbuild-0.28.2-tsc-7.0.2"
mkdir -p "$root"
echo '{}' > "$root/package.json"
bun add --cwd "$root" --exact "@esbuild/$platform@0.28.2" "@typescript/typescript-$platform@7.0.2"
cp -R "$root/node_modules/@esbuild/$platform/bin" "$root/bin"
cp -R "$root/node_modules/@typescript/typescript-$platform/lib" "$root/lib"
cargo install --locked --path js/ts-build --root "$tools"
```

`exact` finds the tools in the cache. Leave `EXACT_TS_TOOLS_DIR` unset to use it. You can ignore Cargo's warning about `PATH` for `exact-ts-build`. Reinstall it after updating the clone. If `exact check macos` or `exact check linux` reports `contract-ts-tools-missing`, check the installation and the [tool search path](typescript.md#check-your-code).

## Create an app

Copy Hello's two files out of the clone into a new directory.

```sh
mkdir ../my-app
cp apps/hello/app.json apps/hello/app.contract ../my-app
cd ../my-app
```

In `app.json`, replace `Hello` with your app's name and `com.exact.hello` with an identifier you own, such as `com.example.myapp`. The [app manifest](../../@main/contract/reference/APP-JSON.md#identity-and-install) lets you keep one `app.id` even if the stores use different identifiers. The table lists the files you can add as your app grows.

| File | Contents |
| --- | --- |
| `app.json` | The app's name and identity, and settings for each platform under `host`. Required. |
| `app.contract` | The app's views, state, routes and actions, written in [Contract](contract.md). Required. |
| `app.ts` | [TypeScript functions](typescript.md) that the app's resources call. |
| `app.forma` | Design tokens for colors and lengths that styles read. |
| `app.test.contract` | Tests that `exact test` runs. |
| `terminal.contract` | The [terminal](platforms/terminal.md) app's view, with sizes in character cells. |

### Build Hello

In `my-app`, build a static copy of Hello.

```sh
exact --static-web build . --out hello-site
```

Open `hello-site/index.html` in your browser. You should see **Hello world**. After you edit the app, run the same command again to replace the site.

## Run the app

Run `exact dev` in the app's directory. It builds the app, serves the web build at a local address such as `http://127.0.0.1:8765` and rebuilds after each saved change. Open pages reload when the site changes. Open the address to see **Hello world**. While it runs, press a key to open the app on another platform.

| Key | Action |
| --- | --- |
| `w` | Open the web build in your browser. |
| `i` | Build the app and open it in the iOS Simulator. |
| `I` | Pick an iOS Simulator, then open the app in it. |
| `m` | Build and open the native macOS app. |
| `r` | Rebuild now. |
| `a` | Turn agent input on or off for the last opened iOS or macOS app. |
| `l` | Show or hide the iOS Simulator's logs. |
| `?` | List the keys. |
| `q` | Quit. |

To start on one platform, name it. Use `exact dev web` for the browser or `exact dev ios` for the iOS Simulator. Use `exact dev macos`, `exact dev linux` or `exact dev windows` to open a native desktop window. Android and the terminal have their own commands in their guides.

## Edit, check and test

To see errors as you type, [set up the Contract language server](editors.md).

Give the greeting a test ID in `app.contract` so a test can find it.

```contract
component Hello:
  view:
    text "Hello world" testId="greeting"
```

Then add `app.test.contract` beside it.

```contract-test
test "Hello greets the world":
  expect text "greeting" == "Hello world"
```

In a second terminal, run these commands in the app's directory. They need no device, simulator or platform SDK. The last two commands require macOS or Linux.

```sh
exact check
exact check ios
exact fmt
exact test
exact verify
```

- `exact check` reports syntax and type errors in `app.contract` and its imports. To see an example of an error, run `exact explain` with its ID, as in `exact explain type-unknown-name`, or look it up in the [compiler diagnostic reference](../../@main/contract/reference/DIAGNOSTICS.md). Pass a platform name, as in `exact check android`, to catch [unsupported features](platforms/index.md#check-a-platform-without-its-tools).
- `exact fmt` formats `app.contract`. Pass a file name to format another file, or `--check` to report without writing.
- `exact test` runs each test in `app.test.contract` in a fresh session and prints `1 tests, 0 failed`.
- `exact verify` explores the app's states and checks for runtime errors, unreachable routes, controls without names, URLs that do not reopen the same state and requests answered out of order.

### Change the message

In `app.contract`, change `Hello world` to `Hello Exact`. Check the new greeting in the browser at the address printed by `exact dev`. Run `exact test` again to see the mismatch. Update the expected text in `app.test.contract` and rerun the test.

## Build for a platform

`exact dev` runs development builds. To produce something to share or install, build for one platform.

| Platform | Command | Output |
| --- | --- | --- |
| Web | `exact --static-web build . --out dist` | A static site in `dist`, ready to [serve and deploy](../../@main/web/AUTHORING.md#serve-and-deploy) |
| iOS | `exact build ios --sdk simulator --host-pack ../ios-host-simulator` | An app bundle in `.exact/build/ios/simulator/`, after you [build the iOS host](platforms/ios.md#build-the-app) |
| macOS | `exact build macos` | An app bundle in `.exact/build/macos/` |
| Android | `exact build android`, with `--profile app-drop` for an APK to share | `.exact/build/android/app.apk`, to install with `adb install -r` |
| Linux | `exact build linux` | An executable in `target/exact-linux/build/`, and a Debian package with `--release` |
| Windows | `exact build windows` | A folder with the app's program in `target/exact-windows/build/`, and a zip of it with `--release` |
| Terminal | `exact tui build terminal.contract app.ts -o my-app` | One executable, after you [write the terminal view and data function](platforms/terminal.md#write-a-terminal-app) |

The [iOS](platforms/ios.md), [Android](platforms/android.md), [macOS](platforms/macos.md), [Linux](platforms/linux.md) and [Windows](platforms/windows.md) guides cover release builds.

See the [command reference](../../@main/cli/REFERENCE.md) or run `exact help build` to look up build options.

## Where to go next

- [Learn Contract: a guide for humans](contract.md)
- [Build a website](../../@main/web/AUTHORING.md)
- [Port an iOS or Android app](porting.md)
- [Choose a platform](platforms/index.md)
- Copy a [recipe](recipes.md) for a common task, such as tabs, a form or a timer
- Explore an example: [Notes](notes.md), [Shop](shop.md), [Stocktake](../../@main/apps/stocktake/README.md) or [server-driven UI](sdui.md)
- Pick a color from a photo in [Frame](frame.md), crop an avatar in [Badge](badge.md) or search for a station in [Caltrain](caltrain.md)
