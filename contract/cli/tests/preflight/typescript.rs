use super::*;

#[test]
fn typescript_cannot_import_a_call_that_needs_a_live_press() {
    let app = App::new();
    app.write(
        "app.contract",
        "component App\n  view\n    text \"Hello\"\n",
    );
    app.manifest(&json!({"app": {"id": "example.hello", "name": "Hello"},
        "packages": ["@exact/clipboard"], "grants": ["clipboard.read"]}));
    for source in [
        "import { readText } from '@exact/clipboard';\n",
        "export { readText } from '@exact/clipboard';\n",
        "import * as clip from '@exact/clipboard';\nexport const paste = () => clip.readText();\n",
        "import * as clip from '@exact/clipboard';\nconst { readText: read } = clip;\nexport { read };\n",
    ] {
        app.write("app.ts", source);
        let errors = app.run(PREFLIGHT, 1);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0]["code"], "contract-ts-press", "{errors:?}");
    }
}

#[test]
fn a_package_read_or_stream_belongs_in_a_resource() {
    let app = App::new();
    app.write(
        "app.contract",
        "component App:\n  view:\n    text \"Hello\"\n",
    );
    app.manifest(&json!({"app": {"id": "example.exits", "name": "Exits"},
        "packages": ["@exact/device"]}));
    for name in ["exitReasons", "networkChanges"] {
        for source in [
            format!("import {{ {name} }} from '@exact/device';"),
            format!("import * as device from '@exact/device'; export const read = () => device.{name}();"),
        ] {
            app.write("app.ts", &source);
            let error = refusal(&app, "android").expect(&source);
            assert!(error.contains("contract-module-kind") && error.contains(name)
                && error.contains("Contract resource"), "{error}");
        }
    }
    app.write(
        "app.ts",
        "import * as device from '@exact/device'; export { device };",
    );
    assert_eq!(refusal(&app, "web"), None);
}

#[test]
fn typescript_reads_a_stream_of_the_apps_module_on_linux_and_windows() {
    let app = App::new();
    app.write(
        "app.contract",
        "component App:\n  view:\n    text \"Hello\"\n",
    );
    app.manifest(&json!({"app": {"id": "example.lens", "name": "Lens"},
        "packages": ["local/lens"]}));
    std::fs::create_dir_all(app.0.join("modules/lens/rust")).unwrap();
    app.write("modules/lens/rust/lib.rs", "");
    app.write(
        "modules/lens/module.contract",
        "type Frame = { pixels: bytes }\nmodule:\n  stream frames: Frame lossless(2)\n  value last: number\n",
    );
    for source in [
        "import { frames } from 'local/lens';\nexport const go = async () => { for await (const _ of frames()) return 1; };\n",
        "import * as lens from 'local/lens';\nexport const go = async () => { for await (const _ of lens.frames()) return 1; };\n",
    ] {
        app.write("app.ts", source);
        for host in ["linux", "windows"] {
            assert_eq!(refusal(&app, host), None, "{host}");
        }
        for host in ["ios", "macos", "android", "web"] {
            let error = refusal(&app, host).expect(host);
            assert!(error.contains("contract-module-kind"), "{error}");
            assert!(error.contains("`frames`") && error.contains("only on Linux and Windows"), "{error}");
        }
    }
    app.write(
        "app.ts",
        "import { last } from 'local/lens';\nexport { last };\n",
    );
    let error = refusal(&app, "linux").unwrap();
    assert!(
        error.contains("contract-module-kind") && !error.contains("Windows"),
        "{error}"
    );
}

#[test]
fn a_native_host_refuses_the_clipboard_statement_from_typescript() {
    let app = App::new();
    app.write(
        "app.contract",
        "component App\n  view\n    text \"Hello\"\n",
    );
    app.manifest(&json!({"app": {"id": "example.hello", "name": "Hello"},
        "packages": ["@exact/clipboard"], "grants": ["clipboard.write"]}));
    for source in [
        "import { writeText } from '@exact/clipboard';\n",
        "import * as clip from '@exact/clipboard';\nexport const copy = () => clip.writeText({ text: '' });\n",
    ] {
        app.write("app.ts", source);
        assert_eq!(refusal(&app, "web"), None);
        for host in ["ios", "macos", "android", "linux"] {
            let error = refusal(&app, host).expect(host);
            assert!(error.contains("contract-module-target-unsupported"), "{error}");
        }
    }
}

#[test]
fn a_whole_module_import_is_refused_only_for_a_call_that_it_reads() {
    let app = App::new();
    app.write(
        "app.contract",
        "component App\n  view\n    text \"Hello\"\n",
    );
    app.manifest(&json!({"app": {"id": "example.hello", "name": "Hello"},
        "packages": ["@exact/media"], "grants": ["media.microphone", "media.camera"]}));
    let media = |body: &str| {
        let source = format!("import * as media from '@exact/media';\n{body}\n");
        app.write("app.ts", &source);
        refusal(&app, "web")
    };
    assert_eq!(
        media("export const go = () => media.startAudioRecording();"),
        None
    );
    for body in [
        "export const go = () => media.stopVideoRecording();",
        "const { stopVideoRecording: go } = media;\nexport { go };",
        "export { media };",
    ] {
        let error = media(body).expect(body);
        assert!(
            error.contains("contract-module-target-unsupported"),
            "{error}"
        );
        assert!(error.contains("`video`"), "{error}");
    }
}

/// The refusal of a build for `host`.
pub(super) fn refusal(app: &App, host: &str) -> Option<String> {
    let entry = app.0.join("app.contract");
    match contract::compile_path_for_build(&entry, Default::default(), Some(host)) {
        Ok(built) => built.compiled.0.err().map(|error| format!("{error:?}")),
        Err(error) => Some(format!("{error:?}")),
    }
}

#[test]
fn an_apple_host_refuses_a_recording_started_from_typescript() {
    let app = App::new();
    app.write(
        "app.contract",
        "component App\n  view\n    text \"Hello\"\n",
    );
    app.manifest(&json!({"app": {"id": "example.hello", "name": "Hello"},
        "packages": ["@exact/media"], "grants": ["media.microphone"]}));
    for source in [
        "import { startAudioRecording } from '@exact/media';\n",
        "import * as media from '@exact/media';\nexport const go = () => media.startAudioRecording();\n",
    ] {
        app.write("app.ts", source);
        for host in ["ios", "macos"] {
            let error = refusal(&app, host).expect(host);
            assert!(error.contains("contract-ts-press"), "{error}");
        }
    }
    app.write(
        "app.ts",
        "import { startAudioRecording } from '@exact/media';\n",
    );
    assert_eq!(refusal(&app, "web"), None);
}

#[test]
fn a_linux_host_refuses_a_reminder_sent_from_typescript() {
    let app = App::new();
    app.write(
        "app.contract",
        "component App\n  view\n    text \"Hello\"\n",
    );
    app.manifest(&json!({"app": {"id": "example.hello", "name": "Hello"},
        "packages": ["@exact/notifications"], "grants": ["notifications.deliver"]}));
    for source in [
        "import { scheduleLocal } from '@exact/notifications';\n",
        "import { cancelLocal } from '@exact/notifications';\n",
        "import { setAppBadge } from '@exact/notifications';\n",
        "import { clearAppBadge } from '@exact/notifications';\n",
        "import * as n from '@exact/notifications';\nexport const go = () => n.scheduleLocal({ id: 'a', title: 'b' });\n",
    ] {
        app.write("app.ts", source);
        let error = refusal(&app, "linux").expect(source);
        assert!(error.contains("runs only from Contract"), "{error}");
    }
    app.write(
        "app.ts",
        "import { scheduleLocal } from '@exact/notifications';\n",
    );
    assert_eq!(refusal(&app, "macos"), None);
    // The refusal is about TypeScript. Contract can still send a reminder.
    app.write("app.ts", "export const count = () => 1;\n");
    app.write(
        "app.contract",
        "use scheduleLocal from \"@exact/notifications\"\ncomponent App\n  action go\n    scheduleLocal(id=\"a\", title=\"b\")\n  view\n    button \"Go\" press=go\n",
    );
    assert_eq!(refusal(&app, "linux"), None);
}

#[test]
fn a_host_refuses_a_namespace_that_can_reach_a_call_it_cannot_make() {
    let app = App::new();
    app.write(
        "app.contract",
        "component App\n  view\n    text \"Hello\"\n",
    );
    app.manifest(&json!({"app": {"id": "example.hello", "name": "Hello"},
        "packages": ["@exact/media"], "grants": ["media.microphone", "media.camera"],
        "apple": {"permissions": {"NSCameraUsageDescription": "Films.", "NSMicrophoneUsageDescription": "Records."}}}));
    let import = "import * as media from '@exact/media';\n";
    for rest in [
        "const m = media;\nexport const go = () => m.startAudioRecording();\n",
        "export const go = (name: 'startAudioRecording') => media[name]();\n",
        "const { stopAudioRecording, ...rest } = media;\nexport { rest };\n",
        "const key = 'startAudioRecording';\nconst { [key]: start } = media;\nexport { start };\n",
        "export { media };\n",
    ] {
        app.write("app.ts", &format!("{import}{rest}"));
        let error = refusal(&app, "ios").expect(rest);
        assert!(error.contains("contract-ts-press"), "{rest}: {error}");
        assert!(error.contains("by name"), "{rest}: {error}");
    }
    // Another function's `media` is not the package.
    let shadow = "const twice = (media: number) => media * 2;\n";
    let start = "export const go = () => (media).startAudioRecording();\n";
    app.write("app.ts", &format!("{import}{shadow}{start}"));
    let error = refusal(&app, "ios").expect("a shadowed name");
    assert!(error.contains("must run directly from a press"), "{error}");
    app.write(
        "app.ts",
        "import * as data from './data';\nexport const all = data;\n",
    );
    for forward in [
        "export * from '@exact/media';\n",
        "export * as media from '@exact/media';\n",
        "export * from 'other';\nexport * from '@exact/media';\n",
        "export * from 'other';\nexport * from './media';\n",
    ] {
        app.write("media.ts", "export * from '@exact/media';\n");
        app.write("data.ts", forward);
        let error = refusal(&app, "ios").expect(forward);
        assert!(error.contains("contract-ts-press"), "{forward}: {error}");
    }
    for allowed in [
        "export const stop = () => media.stopAudioRecording();\n",
        "const { stopAudioRecording: stop } = media;\nexport { stop };\n",
        "export type Start = typeof media.startAudioRecording;\nexport const stop = () => media.stopAudioRecording();\n",
        "const f = (media: { startAudioRecording(): void }) => media.startAudioRecording();\nexport { f };\n",
    ] {
        app.write("app.ts", &format!("{import}{allowed}"));
        assert_eq!(refusal(&app, "ios"), None, "{allowed}");
    }
}
