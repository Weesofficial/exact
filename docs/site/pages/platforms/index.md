# Choose a platform

Start with `exact dev` on the web. You can keep the same app directory for other platforms. The terminal uses its own view in `terminal.contract`. Each guide lists the tools a platform needs, how to run the app while you work and how to build it.

| Platform | Build on | Run while you work | Status |
| --- | --- | --- | --- |
| [Web](../../../@main/web/AUTHORING.md) | Any computer | `exact dev web` | Most complete |
| [iOS](ios.md) | A Mac with Apple silicon and Xcode | `exact dev ios` | Most complete |
| [macOS](macos.md) | A Mac with Apple silicon and Xcode | `exact dev macos` | Most complete |
| [Android](android.md) | A Mac or Linux computer with the Android SDK | Rebuild and reinstall | Ready to try |
| [Windows](windows.md) | Windows x64 or Arm | `exact dev windows` | Alpha. Refuses more than the others |
| [Terminal](terminal.md) | A Mac or Linux computer | `exact tui dev` | Ready to try |
| [Linux](linux.md) | Linux x86-64 with GTK 4 | `exact dev linux` | Alpha. Refuses more than the others |

`exact setup` checks the main build tools for the web, iOS, macOS, Linux, Windows and Android. It does not check the terminal.

## Check a platform without its tools

Run `exact check` for each platform you plan to ship. It catches unsupported features without a platform SDK or device. Apps with `app.ts` still need the [TypeScript tools](../start.md#typescript-tools) for the macOS, Linux and Windows checks.

Try the app on the target platform too. [Controls on each host](../controls.md) lists the controls that each platform draws and the ones it refuses. For example, Linux draws `input type="color"`, and Android and Windows refuse it.

```sh
exact check web
exact check ios
exact check macos
exact check android
exact check linux
exact check windows
```

The terminal has no `exact check` host. `exact tui build` refuses styles a terminal cannot draw.

## Not there yet

- **Apple TV.** No `exact` command builds for tvOS. For Apple Watch, [put a watch app](../../../@main/contract/reference/APP-JSON.md#an-apple-watch-app) in your iPhone app.
- **Games on Windows.** `exact check windows` refuses a `canvas` that shows a game listed under `worlds` in `app.json`. Build an app with a game for another platform. Windows shows a `canvas` that your own Rust draws, listed under [`surfaces`](../../../@main/contract/reference/APP-JSON.md#packages-and-modules) in `app.json`, and refuses any other. `exactSurface()` needs such a canvas in the app. An app with [`"renderer": "uniform"`](../../../@main/contract/reference/APP-JSON.md#draw-the-app-with-exacts-renderer) cannot have a canvas. [What Windows shows](windows.md#what-windows-shows) lists the other canvas limits.
- **A month or a week on iOS.** `exact check ios` refuses `input type="month"` and `input type="week"`. Use a `select` or a text field.
- **Some controls on Android.** `exact check android` refuses radio buttons, steppers, and inputs for a month, a week or a colour. [What Android shows](android.md#what-android-shows) names another control for most of them.
- **A signed Windows app or an installer.** `exact build windows` writes a folder that runs where you put it. With `--release` it also writes a zip to share. Windows can warn people who download it, because the program is not signed.
