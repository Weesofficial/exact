#!/bin/sh
set -eu

# Build a release ARM Android APK for any Exact Contract app using the hybrid HWUI host.
# Usage: ./android/hybrid/build.sh <app-dir> [--abis <list>] [--out <apk>] [--pkg <package>] [--name <label>] [--profile <web|release|host-dev>] [--core] [--tier2] [--back-to-first-tab] [--offline] [--allow-cleartext] [--origin <from>=<to>] [--steps] [--all-features]
# `--offline` omits both network permissions and refuses features that require them.
# `--all-features` builds a development host that later edits reuse. Do not share its APK.
# `--steps` prints the steps alone, without the notes of the tools or the sizes of the APK.
# `--origin` sends requests whose URL starts with <from> to <to> instead (a local replay server
# reached through `adb reverse`). It is local-dev only: it needs `--allow-cleartext`, and the
# verifier refuses the rewrite in a release APK. Without it the APK carries no rewrite.

root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
if [ $# -lt 1 ]; then
    echo "usage: $0 <app-dir> [--abis <list>] [--out <apk>] [--pkg <package>] [--name <label>] [--profile <web|release|host-dev>] [--core] [--tier2] [--back-to-first-tab] [--offline] [--allow-cleartext] [--origin <from>=<to>] [--steps] [--all-features]" >&2
    exit 2
fi

app_dir=$(CDPATH= cd -- "$1" && pwd)
shift
out_apk=""
play_input=""
pkg=""
app_name=""
profile="web"
use_core="0"
force_tier2="0"
back_to_first_tab="0"
offline=0
allow_cleartext="0"
origin=""
origin_set="0"
report=1
all_features=0
unset abis

while [ $# -gt 0 ]; do
    case "$1" in
        --play-input) play_input="$2"; shift 2 ;;
        --abis) abis=${2-}; shift; [ $# -eq 0 ] || shift ;;
        --out) out_apk="$2"; shift 2 ;;
        --pkg) pkg="$2"; shift 2 ;;
        --name) app_name="$2"; shift 2 ;;
        --profile) profile="$2"; shift 2 ;;
        --core) use_core="1"; shift ;;
        --back-to-first-tab) back_to_first_tab="1"; shift ;;
        --tier2) force_tier2="1"; shift ;;
        --offline) offline=1; shift ;;
        --allow-cleartext) allow_cleartext="1"; shift ;;
        --steps) report=0; shift ;;
        --all-features) all_features=1; shift ;;
        --origin) origin="${2-}"; origin_set="1"; shift 2 ;;
        *) echo "unknown flag: $1" >&2; exit 2 ;;
    esac
done
if [ "$origin_set" = "1" ]; then
    if [ "$allow_cleartext" != "1" ]; then
        echo "--origin is a local-dev rewrite; pass it with --allow-cleartext" >&2
        exit 2
    fi
    origin_from="${origin%%=*}"
    origin_to="${origin#*=}"
    case "$origin" in
        *=*) ;;
        *) origin_from="" ;;
    esac
    if [ -z "$origin_from" ] || [ -z "$origin_to" ]; then
        echo "--origin takes <from>=<to> with both sides non-empty, got: '$origin'" >&2
        exit 2
    fi
fi

installed=0
storage="$root/target/android"
export_kit="${EXACT_ANDROID_EXPORT:-}"
if [ -d "$root/android/hosts" ]; then
    installed=1
    storage="${XDG_CACHE_HOME:-$HOME/.cache}/exact/android"
    if [ -n "$play_input$export_kit" ] || [ "$use_core" != 1 ]; then
        echo "Use a source builder to prepare Play inputs or export a host." >&2
        exit 2
    fi
fi
. "$root/android/hybrid/delivery.sh"
. "$root/android/hybrid/offline.sh"
# The steps have a descriptor of their own. R8 and other tools print notes to standard output.
exec 3>&1
[ "$report" = 1 ] || exec > /dev/null
# Cargo is silent for minutes when a tool is new or the checkout has moved. A caller can capture
# standard output.
compile_tools() {
    tools="${CARGO_TARGET_DIR:-$root/target}/host-dev"
    revision=$(git -C "$root" rev-parse HEAD 2>/dev/null || true)
    if [ ! -x "$tools/exact-core-link" ] || [ "$revision" != "$(cat "$tools/.revision" 2>/dev/null)" ]; then
        echo "Compiling the build tools. This can take a few minutes, and later builds reuse them." >&3
    fi
    cargo build --quiet --offline --manifest-path "$root/Cargo.toml" --profile host-dev --bins "$@" || return
    echo "$revision" > "$tools/.revision"
}
host_tool() (
    name=$1
    shift
    if [ "$installed" = 1 ]; then
        exec "$root/bin/android/$name" "$@"
    fi
    export EXACT_ROOT="$root"
    # `exact` holds the code of these programs and runs it itself.
    [ -z "${EXACT_ANDROID_TOOLS:-}" ] || exec "$EXACT_ANDROID_TOOLS" --android-tool "$name" "$@"
    exec "${CARGO_TARGET_DIR:-$root/target}/host-dev/$name" "$@"
)
out_dir=$storage
if [ -n "$out_apk" ]; then out_dir=$(dirname -- "$out_apk"); fi
mkdir -p "$out_dir" "$storage"

# Built alone, each tool would select other features of the crates they share and compile them again.
[ "$installed${EXACT_ANDROID_TOOLS:-}" != 0 ] || compile_tools -p exact-android-tool -p contract -p exact-core-link

# The package and numeric fields cannot contain colons. The label can.
format=apk
if [ -n "$play_input" ]; then format=play; fi
settings=$(host_tool exact-android-tool hybrid-manifest "$app_dir" "$format")
IFS=: read -r app_abis app_id version_code version_name rest <<EOF
$settings
EOF
. "$root/android/hybrid/abis.sh"
pkg_override=$pkg
pkg=$(printf '%s' "${pkg:-$app_id}" | tr '-' '_')
app_name="${app_name:-${settings#*:*:*:*:}}"

android_recipe() {
    # An app with sounds has a second library beside the first.
    sound=""
    [ "$has_sounds" = 0 ] || sound="${1%/*}/libexact_sound.so"
    # The version script's contents matter. Its absolute producer path does not.
    python3 -I - "$stage" "$1" "$sound" "$links" "$profile" "$rustflags" "$cargo_feature_flags" "$api_level" <<'PYEOF'
from hashlib import sha256
from pathlib import Path
import sys
stage = Path(sys.argv[1])
key = sha256()
sound, links = sys.argv[3:5]
key.update(b"product" if links else b"dynamic")
for arg in sys.argv[5:-1]:
    key.update(arg.encode() + b"\0")
# Preserve the published API 29 host recipes.
minimum = sys.argv[-1]
if minimum != "29":
    key.update(b"min-sdk=" + minimum.encode() + b"\0")
if links:
    key.update(sha256(Path(links).read_bytes()).digest())
for path in (stage / "jni.map", sys.argv[2], sound):
    if path:
        key.update(sha256(Path(path).read_bytes()).digest())
print(key.hexdigest())
PYEOF
}
# The pinned part groups libraries by emitter flags. Only a library whose
# digest completes the recipe for this plan and profile can enter the APK.
select_android_library() (
    for dir in "$1"/*; do
        lib="$dir/libexact_android.so"
        [ -f "$lib" ] || continue
        [ "$has_sounds" = 0 ] || [ -f "$dir/libexact_sound.so" ] || continue
        if [ "$(android_recipe "$lib")" = "${dir##*/}" ]; then
            cp "$lib" "$2" || exit 1
            [ "$has_sounds" = 0 ] || cp "$dir/libexact_sound.so" "${2%/*}/" || exit 1
            [ "$(android_recipe "$2")" = "${dir##*/}" ] && exit 0
            exit 1
        fi
    done
    return 1
)
out_apk="${out_apk:-$storage/$pkg.apk}"

out_dir=$(CDPATH= cd -P -- "$out_dir" && pwd)
out_apk="$out_dir/$(basename -- "$out_apk")"
stage=$(mktemp -d "$out_dir/.exact-stage.XXXXXX")
nv_stage=""
trap 'rm -rf "$stage" ${nv_stage:+"$nv_stage"}' EXIT
mkdir -p "$stage/assets" "$stage/unstripped" "$stage/classes" "$stage/dex"

if [ -n "$play_input" ] && [ -e "$play_input" ]; then
    echo "Remove $play_input before you export Play inputs to it" >&2
    exit 2
fi
if [ -n "$play_input" ] && [ "$profile:$use_core:$allow_cleartext:$origin_set:$development" != "release:1:0:0:0" ]; then
    echo "Play needs a core release without cleartext traffic, a local origin or development features" >&2
    exit 2
fi

run_locked_cdylib_build() {
    if [ -n "$play_input" ]; then
        export CARGO_PROFILE_RELEASE_DEBUG=line-tables-only
        export RUSTFLAGS="$RUSTFLAGS -C link-arg=-Wl,--build-id=sha1"
    fi
    python3 - "$@" <<'PYEOF'
import fcntl, json, os, shutil, subprocess, sys
from pathlib import Path
lock_path, dest_so, links, version_script, *cmd = sys.argv[1:]
# Cargo splits RUSTFLAGS at spaces. Clang splits -Wl arguments at commas.
flags = os.environ.pop("RUSTFLAGS").split()
if version_script:
    flags.extend(["-C", "link-arg=-Xlinker", "-C", f"link-arg=--version-script={version_script}"])
os.environ["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(flags)
os.makedirs(os.path.dirname(lock_path), exist_ok=True)
with open(lock_path, "w") as lf:
    fcntl.flock(lf.fileno(), fcntl.LOCK_EX)
    if "exact_lent_fonts" in flags:
        # A fresh stage path in Cargo's arguments would relink the renderer for every app.
        directory = "-L" + str(Path(dest_so).parent)
        Path(lock_path).with_suffix(".rsp").write_text(json.dumps(directory, ensure_ascii=False))
    if links:
        # Cargo tracks both the include! path and its mtime across builds.
        path = Path(lock_path).with_name("core-links.rs")
        source = Path(links).read_bytes()
        if not path.exists() or path.read_bytes() != source:
            path.write_bytes(source)
        os.environ["EXACT_CORE_LINKS"] = str(path)
    proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, text=True)
    found = None
    assert proc.stdout is not None
    for line in proc.stdout:
        try:
            msg = json.loads(line)
        except Exception:
            sys.stdout.write(line)
            continue
        if msg.get("reason") == "compiler-artifact":
            target = msg.get("target", {})
            if "cdylib" in target.get("crate_types", []):
                for fn in msg.get("filenames", []):
                    if fn.endswith(".so"):
                        found = fn
        elif msg.get("reason") == "compiler-message":
            rendered = msg.get("message", {}).get("rendered")
            if rendered:
                sys.stderr.write(rendered)
    rc = proc.wait()
    if rc != 0:
        sys.exit(rc)
    if not found or not os.path.isfile(found):
        sys.stderr.write(f"cargo build produced no cdylib .so artifact (found={found!r})\n")
        sys.exit(1)
    shutil.copyfile(found, dest_so)
PYEOF
}

host_os=$(uname -s)
case "$host_os" in
    Linux)
        ndk_host="linux-x86_64"
        default_sdk="$HOME/Android/Sdk"
        ;;
    Darwin)
        ndk_host="darwin-x86_64"
        default_sdk="$HOME/Library/Android/sdk"
        ;;
    *)
        echo "unsupported build host OS: $host_os" >&2
        exit 2
        ;;
esac

sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$default_sdk}}"
build_tools=$(ls -d "$sdk"/build-tools/* | sort -V | tail -1)
platform=$(ls -d "$sdk"/platforms/android-* | sort -V | tail -1)
ndk=$(ls -d "$sdk"/ndk/[0-9]* | sort -V | tail -1)
strip_bin="$ndk/toolchains/llvm/prebuilt/$ndk_host/bin/llvm-strip"
ar_bin="$ndk/toolchains/llvm/prebuilt/$ndk_host/bin/llvm-ar"

. "$root/android/hybrid/kotlin.sh"
require_build_tools
require_kotlin
require_signing_key

r8_jar="${R8_JAR:-/Applications/Android Studio.app/Contents/plugins/android/lib/r8.jar}"
if [ ! -f "$r8_jar" ] && [ -f "$sdk/cmdline-tools/latest/lib/r8.jar" ]; then
    r8_jar="$sdk/cmdline-tools/latest/lib/r8.jar"
fi
android_jar="$platform/android.jar"

echo "[1/6] Compiling Contract plan from $app_dir/app.contract..." >&3
# `--json` reports refusals and warnings as one value, before the plan-size prose; it is shown
# only when the build refuses.
if ! host_tool contract \
    build "$app_dir/app.contract" --target android -o "$stage/assets/app.plan" --json > "$stage/contract.json"; then
    cat "$stage/contract.json" >&2
    exit 1
fi
# The crate of the one world of app.json (LLP 1225.001 D2), or of the app's surfaces and shader
# canvases (LLP 1009, LLP 1181).
host_tool exact-android-tool \
    gen-world-table "$app_dir" "$stage/assets/app.plan" "$stage/world-table" > "$stage/world-table.meta"

world_crate=$(awk -F= '$1=="world_package"{print $2}' "$stage/world-table.meta")
world_game=$(awk -F= '$1=="world_stem"{print $2}' "$stage/world-table.meta")
has_surfaces=$(awk -F= '$1=="surfaces"{print $2}' "$stage/world-table.meta")
vulkan_optional=$(awk -F= '$1=="vulkan_optional"{print $2}' "$stage/world-table.meta")
has_uniform=$(awk -F= '$1=="uniform"{print $2}' "$stage/world-table.meta")
# What libexact_surface.so draws. Most apps have no such library.
drawn=""
if [ "$has_surfaces" = 1 ]; then
    drawn="the app's surfaces"
elif [ -n "$world_game" ]; then
    drawn="world=$world_game ($world_crate)"
fi
world_cfgs=$(awk -F= '$1=="world_multi_touch" && $2==1{print " --cfg exact_game_two_contacts --cfg exact_game_multi_touch"}' "$stage/world-table.meta")
if [ -n "$export_kit" ] && [ "$use_core:$drawn:$play_input:${CARGO_TARGET_DIR:-}" != "1:::" ]; then
    echo "Export a core APK without worlds, surfaces or Cargo target directory overrides." >&2
    exit 2
fi

if [ "$origin_set" = "1" ]; then
    printf '%s\n%s\n' "$origin_from" "$origin_to" > "$stage/assets/exact-origin.txt"
fi
stage_event_streams
host_tool exact-android-tool \
    gen-launch-exls "$stage/assets/app.plan" "$stage/assets/launch.exls" "$EXACT_EVENT_STREAMS" >/dev/null

# A `collection` compiles to a second asset, which names its records beside the plan.
if [ -f "$stage/assets/app.collection" ]; then has_collection=1; else has_collection=0; fi

has_app_code=0
app_code_ts=0
app_code_http=0
app_code_dev=0
app_code_kotlin=0
if [ -f "$app_dir/app.rs" ] || [ -f "$app_dir/app.c" ] || [ -f "$app_dir/app.swift" ] || [ -f "$app_dir/app.kt" ]; then
    app_code_pack=0
    if [ "$installed" = 1 ] || [ -n "$export_kit" ]; then app_code_pack=1; fi
    host_tool exact-android-tool app-code-info \
        "$app_dir" "$stage/assets/app.plan" "$has_collection" "$app_code_pack" > "$stage/app-code.meta"
    has_app_code=$(awk -F= '$1=="has_app_code"{print $2}' "$stage/app-code.meta")
    app_code_ts=$(awk -F= '$1=="needs_ts"{print $2}' "$stage/app-code.meta")
    app_code_http=$(awk -F= '$1=="sends_http"{print $2}' "$stage/app-code.meta")
    app_code_kotlin=$(awk -F= '$1=="is_kotlin"{print $2}' "$stage/app-code.meta")
fi

nv_stage=$(mktemp -d "${TMPDIR:-/tmp}/.exact-nv-stage.XXXXXX")
nv_stage=$(CDPATH= cd -P -- "$nv_stage" && pwd)
. "$root/android/hybrid/icons.sh"
. "$root/android/hybrid/widgets.sh"
set -- "$stage/assets/app.plan" "$app_dir" "$nv_stage/src"
# With all plain HTTP permitted, the bytecode has nothing to add.
if [ "$allow_cleartext" = 0 ] && [ -s "$stage/assets/app.ibc" ]; then set -- "$@" "$stage/assets/app.ibc"; fi
if [ "$offline" = 1 ]; then set -- "$@" --offline; fi
if [ "$allow_cleartext" = 1 ]; then set -- "$@" --allow-cleartext; fi
EXACT_AAPT2="$build_tools/aapt2" EXACT_ANDROID_JAR="$android_jar" EXACT_ANDROID_PACKAGE="$pkg" \
    R8_JAR="$r8_jar" KOTLIN_STDLIB="$kotlin_stdlib" host_tool exact-android-tool \
    stage-native-views "$@" > "$stage/providers.meta"
. "$root/android/hybrid/provider-flags.sh"
check_compilers

for name in ExactModules.json ExactResources.json ExactNotices.txt ExactKeep.json; do
    if [ -f "$nv_stage/src/$name" ]; then
        cp "$nv_stage/src/$name" "$stage/assets/"
    fi
done
# The file of each row is there when the modules of the app have that part.
for row in \
    has_open_url:url/OpenUrlGrants.kt \
    has_quiet_push:quiet-push \
    has_share_pictures:SharedPngs.kt \
    has_show_file:ShownFiles.kt \
    has_canvas_capture:capture/CaptureGrants.kt \
    has_local_calls:calls.kt \
    has_launch:launch.kt \
    has_clipboard_html:WriteHtml.kt \
    has_clipboard_png:WritePng.kt \
    has_live_updates:activities/Declared.kt \
    has_audio_level:PlaybackLevel.kt \
    has_native_views:nv_entry.kt
do
    if [ -f "$nv_stage/src/${row#*:}" ]; then eval "${row%%:*}=1"; else eval "${row%%:*}=0"; fi
done

. "$root/android/hybrid/plan-features.sh"
. "$root/android/hybrid/rust-queries.sh"
if [ "$has_app_code" = 1 ]; then
    has_ibc=$app_code_ts
    # An app to give to someone opens only the library in its APK.
    if [ "$development$profile$installed$export_kit" = 1host-dev0 ]; then app_code_dev=1; fi
fi
app_ibc=$has_ibc app_vectors=$has_vectors
dev_host=0
# An edit of a development build compiles no host for a feature that the last build lacked
# (LLP 1172.008.002 D1). The engine that shapes all text cannot draw pills, so its apps keep a
# host of their own.
if [ "$all_features$profile$installed$has_tier2$drawn$export_kit" = 1host-dev00 ]; then
    dev_host=1 child_order=1 gestures=1 viewport_scheme=1 has_inputs=1 has_keyboard=1
    [ "$sound_session" != 0 ] || sound_session=ambient
    for feature in $plan_variables; do
        case $feature in
            # These add a permission, a service or a declaration to the manifest, or another activity.
            has_background_playback | has_frame_tabs | has_media_artwork | has_share | has_tier2 | has_video_picture) ;;
            has_native_slots) has_native_slots=$has_native_views ;;
            has_*) eval "$feature=1" ;;
        esac
    done
fi
. "$root/android/hybrid/sounds.sh"
languages_source=clock/PreferredLanguagesStub.kt
if [ "$has_catalogs" = 1 ]; then
    languages_source=clock/PreferredLanguages.kt
fi
# The installed version travels with the launch sample before the first frame.
version_source=clock/InstalledVersionStub.kt
if [ "$has_bundle_version" = "1" ]; then
    has_wall_clock=1
    version_source=clock/InstalledVersion.kt
fi
if [ "$material_sp" != 0 ]; then
    has_font_typography=1
    cp "$root/android/hybrid/app/src/material/WindowFont.kt" "$stage/WindowFont.kt"
    printf '\nprivate val materialSp = intArrayOf(%s)\n' "$material_sp" >> "$stage/WindowFont.kt"
fi
rm -f "$stage/assets/app.plan.map.json" "$stage/assets/app.bundle.json" "$stage/assets/app.bundle.mjs" "$stage/assets"/.app.*.exact-publication.lock
if [ -d "$nv_stage/src/assets" ]; then
    cp -R "$nv_stage/src/assets/." "$stage/assets/"
fi
has_app_http=0
has_app_upload=0
has_app_download=0
has_app_secrets=0
has_app_direct=0
if [ "$app_ibc" = "1" ]; then
    if [ ! -s "$stage/assets/app.ibc" ]; then
        echo "error: app sources require nonempty assets/app.ibc" >&2
        exit 1
    fi
    host_tool exact-android-tool ibex-features "$stage/assets/app.ibc" "$app_dir" >> "$stage/providers.meta"
    has_app_http=$(provider_flag app_http)
    has_app_upload=$(provider_flag app_upload)
    has_app_download=$(provider_flag app_download)
    has_app_secrets=$(provider_flag app_secrets)
    has_app_direct=$(provider_flag app_direct)
else
    if [ "$rust_queries" = 1 ]; then has_app_secrets=$(provider_flag app_secrets); fi
    rm -f "$stage/assets/app.ibc"
fi
if [ "$app_code_http" = 1 ]; then
    has_app_http=1
fi
app_http=$has_app_http app_upload=$has_app_upload app_download=$has_app_download
if [ "$dev_host" = 1 ]; then has_app_http=1 has_app_upload=1 has_app_download=1 has_app_direct=1; fi
if [ "$app_vectors" = "1" ]; then
    host_tool exact-android-tool \
        bake-vectors "$stage/assets/app.plan" "$stage/assets/vectors.bin" >/dev/null
fi
has_scene_admission=0
if [ "$has_color_scheme" = "1" ] || [ "$has_accent_color" = "1" ] || [ "$has_caret_color" = "1" ] || [ "$has_head" = "1" ]; then
    has_scene_admission=1
fi
if [ "$has_fonts" = "1" ]; then
    host_tool exact-core-link \
        --font-stacks "$stage/assets/app.plan" "$stage/assets/font-stacks.json" >/dev/null
fi
if [ "$force_tier2" = 1 ] || [ "$has_uniform" = 1 ]; then
    has_tier2="1"
fi
delivery_assets
exclude_libs=" -C link-arg=-Wl,--exclude-libs,ALL"
# That option would hide the sanitizer's entry points, which a dependency defines.
[ "$has_clipboard_html$has_clipboard_png" = 00 ] || exclude_libs=""
rustflags="--cfg exact_android_canvas --cfg exact_native"
if [ "$has_quiet_push" = 1 ]; then
    rustflags="--cfg exact_quiet_push $rustflags"
fi
query_flags
rustflags="$rustflags -C link-arg=-Wl,--gc-sections -C link-arg=-Wl,--icf=all$frame_flags -C link-arg=-Wl,--pack-dyn-relocs=android+relr -C link-arg=-Wl,--use-android-relr-tags$exclude_libs -C link-arg=-Wl,-z,max-page-size=16384"
if [ "$material_backdrop" = 1 ]; then
    rustflags="--cfg exact_material_backdrop $rustflags"
fi
if [ "$bound_shapes" = 1 ]; then
    rustflags="--cfg exact_bound_shapes $rustflags"
fi
if [ "$bound_dashes" = 1 ]; then
    rustflags="--cfg exact_bound_dashes $rustflags"
fi
if [ "$vector_loops" = 1 ]; then
    rustflags="--cfg exact_vector_loops $rustflags"
fi
if [ "$bound_outlines" = 1 ]; then
    rustflags="--cfg exact_bound_path $rustflags"
fi
if [ "$material_sp" != 0 ]; then
    rustflags="--cfg exact_material_type $rustflags"
fi
if [ "$has_text_box" = 1 ]; then
    has_font_typography=1
    rustflags="--cfg exact_text_box $rustflags"
fi
if [ "$has_text_decoration" = 1 ]; then
    rustflags="--cfg exact_text_decoration $rustflags"
fi
# Scene rows that the app and its link tool are both built with.
scene_cfg=""
if [ "$has_hover_look" = 1 ]; then scene_cfg="$scene_cfg --cfg exact_hover_look"; fi
if [ "$has_text_language" = 1 ]; then
    has_font_typography=1
    scene_cfg="$scene_cfg --cfg exact_text_language"
fi
if [ "$has_scroll_clip" = 1 ]; then scene_cfg="$scene_cfg --cfg exact_scroll_clip"; fi
if [ "$has_text_line_ink" = 1 ]; then scene_cfg="$scene_cfg --cfg exact_text_line_ink"; fi
rustflags="$rustflags$scene_cfg"
# A pill stands among styled runs, and its icon can be a picture that only the running app names.
if [ "$has_atoms" = 1 ]; then
    has_images=1
    has_markdown=1
    rustflags="--cfg exact_inline_atoms $rustflags"
fi
if [ "$has_markdown" = 1 ]; then
    has_paragraphs=1
    rustflags="--cfg exact_markdown_labels $rustflags"
fi
# The image store shows what such a source answers.
if [ "$has_source_pictures" = 1 ]; then
    has_images=1
fi
if [ "$has_video_poster" = 1 ]; then
    has_images=1
    rustflags="--cfg exact_video_poster $rustflags"
fi
if [ "$has_field_decorations" = 1 ]; then
    rustflags="--cfg exact_field_decorations $rustflags"
fi
if [ "$has_atom_press" = 1 ]; then
    rustflags="--cfg exact_atom_press $rustflags"
fi
if [ "$has_images" = "1" ]; then
    rustflags="--cfg exact_typography --cfg exact_canvas_images $rustflags"
fi
if [ "$has_image_events" = "1" ]; then
    rustflags="--cfg exact_android_image_events $rustflags"
fi
if [ "$has_fonts" = "1" ] || [ "$has_font_typography" = "1" ]; then
    rustflags="--cfg exact_typography $rustflags"
fi
if [ "$has_scene_admission" = "1" ]; then
    rustflags="--cfg exact_scene_admission $rustflags"
fi
field_scheme=0
if [ "$has_color_scheme$has_keyboard" = 11 ]; then
    field_scheme=1
    rustflags="--cfg exact_field_scheme $rustflags"
fi
if [ "$has_caret_color" = "1" ]; then
    rustflags="--cfg exact_caret_color $rustflags"
fi
if [ "$has_clock" = "1" ]; then
    rustflags="--cfg exact_clock $rustflags"
fi
for option in \
    "$has_catalogs:--cfg exact_localized" \
    "$has_wall_clock:--cfg exact_wall_clock" \
    "$has_event_streams:--cfg exact_event_streams --cfg exact_packaged_streams" \
    "$has_socket_streams:--cfg exact_socket_streams" \
    "$has_page:--cfg exact_page" \
    "$has_live_updates:--cfg exact_activities" \
    "$has_delivery_refusals:--cfg exact_update_refusals" \
    "$has_collection:--cfg exact_collection" \
    "$has_frame_counts:--cfg exact_frame_counts" \
    "$has_reduced_motion:--cfg exact_reduced_motion" \
    "$has_display_corner:--cfg exact_display_corner" \
    "$has_screen_turn:--cfg exact_screen_turn" \
    "$has_pointers:--cfg exact_pointers" \
    "$has_resize:--cfg exact_geometry_observers" \
    "$has_video_policy:--cfg exact_video_policy" \
    "$has_video_alpha:--cfg exact_video_alpha" \
    "$has_video_part:--cfg exact_video_part" \
    "$has_video_start:--cfg exact_video_start" \
    "$has_background_playback:--cfg exact_now_playing" \
    "$has_frames:--cfg exact_android_frames" \
    "$has_video:--cfg exact_video" \
    "$has_audio:--cfg exact_audio" \
    "$has_player_events:--cfg exact_audio_reports" \
    "$has_media_seek:--cfg exact_media_seek" \
    "$has_video_picture:--cfg exact_video_picture" \
    "$has_canvas_capture:--cfg exact_canvas_capture" \
    "$has_show_file:--cfg exact_show_file" \
    "$has_file_input:--cfg exact_file_input --cfg exact_file_cancel --cfg exact_file_error" \
    "$has_show_picker:--cfg exact_show_picker" \
    "$has_motion_transaction:--cfg exact_motion_transaction" \
    "$has_motion_results:--cfg exact_motion_results --cfg exact_reveal_results" \
    "$((has_motion_results * gestures)):--cfg exact_motion_tracks" \
    "$has_audio_level:--cfg exact_audio_level" \
    "$has_field_commands:--cfg exact_field_commands" \
    "$has_markdown_field:--cfg exact_markdown_field" \
    "$has_event_facts:--cfg exact_event_facts" \
    "$has_focus_pairs:--cfg exact_focus_pairs" \
    "$has_list_reveals:--cfg exact_list_reveals" \
    "$has_list_strip:--cfg exact_list_strip" \
    "$has_list_transitions:--cfg exact_list_transitions" \
    "$has_forget:--cfg exact_forget" \
    "$has_reveal_results:--cfg exact_reveal_results" \
    "$has_scroll_metrics:--cfg exact_scroll_metrics" \
    "$has_point_reads:--cfg exact_point_reads" \
    "$has_page_scroll:--cfg exact_page_scroll" \
    "$has_interest:--cfg exact_interest" \
    "$has_invokers:--cfg exact_invokers" \
    "$has_focus_groups:--cfg exact_focus_groups" \
    "$has_key_routes:--cfg exact_key_routes" \
    "$has_key_shortcuts:--cfg exact_android_shortcuts" \
    "$has_access_actions:--cfg exact_access_actions" \
    "$has_access_sets:--cfg exact_access_sets" \
    "$has_button_value:--cfg exact_access_options" \
    "$has_descriptions:--cfg exact_advisory" \
    "$has_keyboard_dismissal:--cfg exact_keyboard_dismissal" \
    "$has_scroll_drags:--cfg exact_scroll_drags" \
    "$has_tile_reorder:--cfg exact_tile_reorder" \
    "$has_snap_changes:--cfg exact_snap_changes" \
    "$has_pinch:--cfg exact_pinch" \
    "$has_load_sizes:--cfg exact_load_sizes" \
    "$has_pointer_events:--cfg exact_pointer_events" \
    "$has_pull_refresh:--cfg exact_pull_refresh" \
    "$has_scroll_zoom:--cfg exact_scroll_zoom" \
    "$has_image_fade:--cfg exact_image_fade" \
    "$has_source_pictures:--cfg exact_source_pictures" \
    "$has_select:--cfg exact_select_control" \
    "$has_live_options:--cfg exact_live_options" \
    "$has_option_groups:--cfg exact_option_groups" \
    "$has_option_lines:--cfg exact_option_lines" \
    "$has_toggles:--cfg exact_android_toggles --cfg exact_control_label" \
    "$has_slider:--cfg exact_android_slider --cfg exact_slider_text" \
    "$has_own_spinbutton:--cfg exact_own_spinbutton --cfg exact_slider_text" \
    "$has_text_groups:--cfg exact_android_groups" \
    "$has_text_selection:--cfg exact_android_selection" \
    "$has_selection_events:--cfg exact_selection_events" \
    "$has_sizing_titles:--cfg exact_sizing_titles" \
    "$has_popover_anchor:--cfg exact_popover_anchor" \
    "$has_dialog_backdrop:--cfg exact_dialog_backdrop" \
    "$has_full_size_sheets:--cfg exact_full_size_sheets" \
    "$has_sheet_stops:--cfg exact_sheet_stops" \
    "$has_native_slots:--cfg exact_native_slots" \
    "$has_page_keyframes:--cfg exact_page_keyframes" \
    "$has_context:--cfg exact_context_events"
do
    if [ "${option%:*}" = 1 ]; then
        rustflags="${option#*:} $rustflags"
    fi
done
if [ "$has_dialogs" = "1" ]; then
    rustflags="--cfg exact_dialogs $rustflags"
fi
if [ "$has_route_sheets" = 1 ]; then
    rustflags="--cfg exact_route_sheets $rustflags"
fi
if [ "$has_popovers" = 1 ]; then
    rustflags="--cfg exact_popovers $rustflags"
fi
if [ "$has_date_picker" = 1 ]; then
    rustflags="--cfg exact_date_input $rustflags"
fi
if [ "$has_inputs" = "1" ]; then
    rustflags="--cfg exact_single_line_inputs $rustflags"
fi
if [ "$has_composition" = "1" ]; then
    rustflags="--cfg exact_composition $rustflags"
fi
if [ "$has_field_sizing" = "1" ]; then
    rustflags="--cfg exact_field_sizing $rustflags"
fi
if [ "$has_vertical_input" = "1" ]; then
    rustflags="--cfg exact_vertical_input $rustflags"
fi
if [ "$has_routes" = "1" ]; then
    rustflags="--cfg exact_back_fence $rustflags"
fi
if [ "$has_colour_roles" = "1" ]; then
    rustflags="--cfg exact_dynamic_colours $rustflags"
else
    rustflags="--cfg exact_no_scene_colours $rustflags"
fi
for option in \
    "$child_order:android_child_order" \
    "$has_placement:android_placement" \
    "$has_press_detail:press_detail" \
    "$has_exit_motion:exit_motion" \
    "$has_keyframes:android_keyframes" \
    "$has_drag_timelines:android_drag_timelines" \
    "$has_layout_motion:layout_motion" \
    "$has_open_url:android_open_url" \
    "$has_delivery:android_delivery" \
    "$has_orientationlock:orientationlock" \
    "$has_share:android_share" \
    "$has_share_pictures:android_share_pictures" \
    "$has_shared_elements:shared_elements" \
    "$has_sounds:sounds" \
    "$has_restoration_state:restoration_state" \
    "$has_root_settings:root_settings" \
    "$has_shared_settings:shared_settings" \
    "$has_swipe_rows:swipe_rows" \
    "$has_swipe_toggles:swipe_toggles" \
    "$has_wakelock:wakelock" \
    "$has_window_requests:window_requests" \
    "$has_widgets:widget_values" \
    "$has_box_lists:box_transforms" \
    "$has_transforms:transforms" \
    "$has_gradients:gradients" \
    "$has_background_layers:background_layers" \
    "$has_backdrop_blur:backdrop_blur"
do
    if [ "${option%%:*}" = 1 ]; then
        rustflags="--cfg exact_${option#*:} $rustflags"
    fi
done
if [ "$has_hrefs" = "1" ]; then
    rustflags="--cfg exact_hrefs $rustflags"
fi
vector_cfg=""
if [ "$has_vectors" = "1" ]; then
    vector_cfg="--cfg exact_vectors"
    if [ "$has_images" = "1" ]; then
        vector_cfg="$vector_cfg --cfg exact_vector_images"
    fi
    rustflags="$vector_cfg $rustflags"
fi
if [ "$has_native_views" = "1" ]; then
    rustflags="--cfg exact_native_views $rustflags"
fi
# Requests of `app.ts` share the queue of the calls to app-owned modules.
if [ "$has_local_calls" = 1 ] || { [ "$has_ibc" = 1 ] && [ "$has_app_http" = 1 ]; }; then
    rustflags="--cfg exact_local_calls $rustflags"
    [ "$has_local_calls" = 1 ] || rustflags="--cfg exact_no_module_calls $rustflags"
fi
if [ "$has_app_code" = 1 ]; then
    rustflags="--cfg exact_app_library $rustflags"
    [ "$app_code_dev" = 0 ] || rustflags="--cfg exact_app_code_dev $rustflags"
    [ "$has_ibc$has_app_direct" != 11 ] || rustflags="--cfg exact_app_direct $rustflags"
fi
if [ "$has_app_http" = 1 ]; then
    rustflags="--cfg exact_app_http $rustflags"
fi
if [ "$has_app_upload" = 1 ]; then
    rustflags="--cfg exact_app_upload $rustflags"
fi
if [ "$has_app_download" = 1 ]; then
    rustflags="--cfg exact_app_download $rustflags"
fi
if [ "$has_app_secrets" = 1 ]; then
    rustflags="--cfg exact_app_secrets $rustflags"
fi
if [ "$profile" = host-dev ]; then
    rustflags="--cfg exact_android_diagnostics $rustflags"
fi
cargo_feature_flags=""
if [ "$back_to_first_tab" = "1" ]; then
    cargo_feature_flags="--features back-to-first-tab"
fi
if [ "$has_native_views$has_local_calls$has_event_streams" != 000 ]; then
    cargo_feature_flags="$cargo_feature_flags --features app-modules"
    if [ "$profile" != host-dev ] && [ "$lossless_changes" = 0 ]; then
        rustflags="--cfg exact_no_lossless_changes $rustflags"
    fi
    if [ "$profile" != host-dev ] && [ "$shared_streams" = 0 ]; then
        rustflags="--cfg exact_no_shared_streams $rustflags"
    fi
fi
if [ "$has_tier2" = "1" ]; then
    rustflags="--cfg exact_tier2_text --cfg exact_typography $rustflags"
    cargo_feature_flags="$cargo_feature_flags --features tier2-text"
fi
for option in \
    "$has_paragraphs:inline-text" \
    "$has_ibc:ibex-carrier" \
    "$has_clipboard:clipboard-writer" \
    "$has_clipboard_html:clipboard-html" \
    "$has_clipboard_png:clipboard-png" \
    "$has_status_bar:status-bar" \
    "$has_border_patterns:border-patterns" \
    "$has_shadows:box-shadows" \
    "$has_hit_slop:hit-slop" \
    "$has_image_blur:image-blur" \
    "$has_press:press" \
    "$has_uniform:uniform" \
    "$has_select:select" \
    "$has_toggles:toggles"; do
    if [ "${option%:*}" = 1 ]; then
        cargo_feature_flags="$cargo_feature_flags --features ${option#*:}"
    fi
done
jni_map_file="$storage/jni.map"
if [ "$has_image_sizes" = "1" ]; then
    rustflags="--cfg exact_android_image_sizes $rustflags"
fi
if [ "$has_haptics" = 1 ]; then
    rustflags="--cfg exact_android_haptics $rustflags"
fi
if [ "$has_surfaces" = 1 ]; then
    rustflags="--cfg exact_android_surfaces $rustflags"
    if [ -n "$surface_features" ]; then
        rustflags="--cfg exact_android_surface_ime $rustflags"
    fi
fi
if [ "$has_set_scheme" = 1 ]; then
    rustflags="--cfg exact_app_scheme $rustflags"
fi
# Each option names its part of the version map and the JNI functions that it exports.
has_ibex_http=0
[ "${has_app_http:-0}${has_ibc:-0}" != 11 ] || has_ibex_http=1
has_library_http=0
[ "${has_app_http:-0}${has_app_code:-0}" != 11 ] || has_library_http=1
jni_exports="Java_exact_android_Native_*; Java_exact_android_WindowScheme_*;"
for option in \
    "$has_dialogs:dialogs:Java_exact_android_DialogNative_*;" \
    "$has_quiet_push:quiet-push:Java_exact_android_QuietPush_matches;" \
    "$has_popovers:popovers:Java_exact_android_PopoverNative_dismissPopover;" \
    "$has_list_transitions:list-transitions:Java_exact_android_ListNative_*;" \
    "$has_keyframes:keyframes:Java_exact_android_KeyframesNative_*;" \
    "$has_layout_motion:layout:Java_exact_android_LayoutNative_*;" \
    "$has_exit_motion:exit:Java_exact_android_ExitNative_*;" \
    "$((has_motion_results * gestures)):motion-results:Java_exact_android_MotionResultsNative_*;" \
    "$has_page_keyframes:page-keyframes:Java_exact_android_PageKeyframesNative_sample;" \
    "$rust_queries:queries:Java_exact_android_RustSources_*;" \
    "$has_app_code:app-code:Java_exact_android_AppCodeNative_*;" \
    "$has_ibc:ibc:Java_exact_android_IbexNative_*;" \
    "$has_colour_roles:colours:Java_exact_android_DynamicPaletteNative_*;" \
    "$has_hrefs:hrefs:Java_exact_android_HrefNative_*;" \
    "$has_native_views:native-views:Java_exact_android_ExactNativeViewHost_nativeCapability; Java_exact_android_NativeMeasurement_report; Java_exact_android_SlotNative_*;" \
    "$has_local_calls:calls:Java_exact_android_LocalCalls_*;" \
    "$has_ibex_http:http:Java_exact_android_AppHttpNative_*;" \
    "$has_library_http:library-http:Java_exact_android_LibraryHttpNative_*;" \
    "$has_app_secrets:secrets:Java_exact_android_KeptSecretsNative_install;" \
    "$has_clipboard:clipboard:Java_exact_android_ClipboardNative_*;" \
    "$has_clipboard_html:html:Java_exact_modules_exact_1clipboard_ExactClipboardSanitizer_sanitizeHtml; Java_exact_modules_exact_1clipboard_ExactClipboardSanitizer_plainText;" \
    "$has_clipboard_png:png:Java_exact_modules_exact_1clipboard_ExactClipboardSanitizer_sanitizePng;" \
    "$has_root_settings:settings:Java_exact_android_SettingsNative_createApp;" \
    "$has_delivery:delivery:Java_exact_android_ExactDelivery_bindRelease;" \
    "$((has_delivery * has_delivery_refusals)):refusals:Java_exact_android_RefusalNative_*;" \
    "$has_orientationlock:orientation:Java_exact_android_orientation_OrientationNative_observe;" \
    "$has_wakelock:wake:Java_exact_android_power_WakeNative_takeDelta;" \
    "$has_window_requests:window:Java_exact_android_power_WindowNative_*;" \
    "$has_event_streams:streams:Java_exact_android_StreamNative_*;" \
    "$has_wall_clock:wall-clock:Java_exact_android_WallClockNative_*;" \
    "$has_page:page:Java_exact_android_PageNative_set;" \
    "$has_live_updates:activities:Java_exact_android_LiveUpdateNative_*;" \
    "$has_uniform:uniform:Java_exact_android_UniformScenes_*; exact_uniform_font;" \
    "$has_collection:collection:Java_exact_android_CollectionNative_bind;" \
    "$has_frame_counts:frame-counts:Java_exact_android_FrameCountNative_*;" \
    "$has_player_events:player:Java_exact_android_PlayerNative_report;" \
    "$has_video_picture:picture:Java_exact_android_PictureNative_unavailable;" \
    "$has_reduced_motion:motion:Java_exact_android_MotionNative_set;" \
    "$has_display_corner:corner:Java_exact_android_CornerNative_set;" \
    "$has_screen_turn:turn:Java_exact_android_ScreenTurnNative_set;" \
    "$has_pointers:pointers:Java_exact_android_PointersNative_set;" \
    "$((has_dialogs * has_point_reads)):layers:Java_exact_android_LayerNative_show;" \
    "$has_set_scheme:scheme:Java_exact_android_SchemeNative_take;" \
    "$has_composition:composition:Java_exact_android_CompositionNative_report;" \
    "$has_atoms:atoms:Java_exact_android_AtomNative_tokens;" \
    "$has_markdown_field:markdown:Java_exact_android_MarkdownNative_*;" \
    "$has_focus_groups:focus-groups:Java_exact_android_FocusNative_order;" \
    "$has_key_routes:keys:Java_exact_android_KeyNative_send;" \
    "$has_image_sizes:images:Java_exact_android_images_ImageNative_report;" \
    "$has_placement:placement:Java_exact_android_PlacementNative_*;" \
    "$has_open_url:url:Java_exact_android_OpenUrlNative_take;" \
    "$has_surfaces:surfaces:Java_exact_android_SurfaceNative_*;" \
    "$has_haptics:haptics:Java_exact_android_HapticNative_take;" \
    "$has_sounds:sounds:Java_exact_android_SoundNative_*;" \
    "$has_widgets:widgets:Java_exact_android_WidgetValuesNative_*;"
do
    if [ "${option%%:*}" = 1 ]; then
        option=${option#*:}
        jni_map_file="${jni_map_file%.map}-${option%%:*}.map"
        jni_exports="$jni_exports ${option#*:}"
    fi
done
# A file name can have at most 255 bytes, and a development host has nearly every option.
if [ ${#jni_map_file} -gt $((${#storage} + 200)) ]; then
    jni_map_file="$storage/jni-$(printf '%s' "$jni_exports" | cksum | tr ' ' -).map"
fi
printf '{\n  global: %s\n  local: *;\n};\n' "$jni_exports" > "$stage/jni.map"
if ! cmp -s "$stage/jni.map" "$jni_map_file" 2>/dev/null; then
    jni_map_tmp=$(mktemp "$storage/.jni-map.XXXXXX")
    cp "$stage/jni.map" "$jni_map_tmp"
    mv "$jni_map_tmp" "$jni_map_file"
fi
# Admit every plan at build time (P13), including the generic engine.
link_extra_flags=""
if [ "$use_core" = 1 ] && [ "$profile" = host-dev ] && [ "$has_native_views$has_local_calls" != "00" ]; then
    link_extra_flags="--app-module-development"
fi
if [ "$has_images" = "1" ]; then
    link_extra_flags="$link_extra_flags --images"
fi
if [ "$has_tier2" = "1" ]; then
    link_extra_flags="$link_extra_flags --tier2"
fi
# The emitter must admit the same native properties as the device or boot fails.
# Each selection builds in its own directory to isolate compiler flags.
link_cfg="--cfg exact_android_canvas --cfg exact_native"
if [ "$has_placement" = "1" ]; then
    link_cfg="$link_cfg --cfg exact_android_placement"
fi
if [ -n "$vector_cfg" ]; then link_cfg="$link_cfg $vector_cfg"; fi
if [ "$has_images" = "1" ]; then
    link_cfg="$link_cfg --cfg exact_typography --cfg exact_canvas_images"
fi
if [ "$has_fonts" = "1" ] || [ "$has_font_typography" = "1" ]; then
    link_cfg="$link_cfg --cfg exact_typography"
fi
if [ "$has_scene_admission" = "1" ]; then
    link_cfg="$link_cfg --cfg exact_scene_admission"
fi
if [ "$has_tier2" = "1" ]; then
    link_cfg="$link_cfg --cfg exact_tier2_text --cfg exact_typography"
fi
if [ "$has_colour_roles" != "1" ]; then
    link_cfg="$link_cfg --cfg exact_no_scene_colours"
fi
link_cfg="$link_cfg$scene_cfg"
selection="${has_images}-${has_vectors}-${has_tier2}-${has_fonts}-${has_font_typography}-${has_scene_admission}-${has_colour_roles}-${has_text_language}-${has_scroll_clip}-${has_text_line_ink}-${has_hover_look}-${has_placement}"
if [ "$has_open_url" = 1 ]; then
    link_cfg="$link_cfg --cfg exact_android_open_url"
    selection="$selection-url"
fi
link_dir="$root/target/android/core-link-$selection"
if [ "$installed" = 1 ]; then
    key=$(python3 -I -c 'import hashlib,sys;print(hashlib.sha256(sys.argv[1].encode()).hexdigest())' "$link_cfg")
    emitter="$root/bin/android/$key/android-link"
    if [ -n "$drawn" ] || [ ! -x "$emitter" ]; then
        echo "This toolchain lacks Android selection $selection ($profile). Select a release that includes these features." >&2
        exit 1
    fi
    # shellcheck disable=SC2086
    "$emitter" "$stage/assets/app.plan" "$stage/core-links.rs" $link_extra_flags
else
    # shellcheck disable=SC2086
    (
        # Each selection builds its own copy of a tool that runs once per build and writes one file.
        # Keep that copy small and quick to build. An exported kit ships it optimized.
        export CARGO_TARGET_DIR="$link_dir" RUSTFLAGS="$link_cfg" CARGO_INCREMENTAL=0 EXACT_ANDROID_TOOLS=
        [ -n "$export_kit" ] || export CARGO_PROFILE_HOST_DEV_OPT_LEVEL=0
        compile_tools -p exact-core-link
        host_tool exact-core-link "$stage/assets/app.plan" "$stage/core-links.rs" $link_extra_flags
    )
fi
# Published module previews read layout through the dynamic engine. So does an app with signed
# updates, which bring another plan, or with a collection, whose engine adds records to the plan.
links=""
stub_gestures=0
if [ "$use_core" = 1 ] && [ "$dev_host$has_delivery$has_collection" = 000 ] && {
    [ "$profile" != host-dev ] || [ "$has_native_views$has_local_calls" = "00" ] ||
        { [ -z "$export_kit" ] && [ "$installed" = 0 ]; }
}; then
    links="$stage/core-links.rs"
    if [ "$has_ibc" = 1 ] && [ "$profile" != host-dev ]; then
        host_tool exact-android-tool ibex-links "$stage/assets/app.ibc" >> "$links"
    fi
    rustflags="--cfg exact_core_product $rustflags"
    if [ "$viewport_scheme" = 1 ]; then
        rustflags="--cfg exact_viewport_scheme $rustflags"
    fi
    if [ "$has_pan" = 1 ]; then
        rustflags="--cfg exact_canvas_pans $rustflags"
    fi
else
    # The general engine sends the root field in every dialog row, even without routed sheets.
    # It also retains layout pans, viewport readers and the keyboard's focus for a later plan.
    has_pan=1 has_focus_stops=1
    has_route_sheets=1
    has_full_size_sheets=1
    has_sheet_stops=1
    viewport_scheme=1
fi
# A development host can receive another plan. Typography publishes TextStyle
# even for a literal label, while the fixed publisher carries only Text and Font.
if [ "$profile" != host-dev ] && [ -n "$links" ]; then
    case " $rustflags " in *" exact_typography "*) text_root=0 ;; esac
    if [ "$text_root" = 1 ]; then
        rustflags="--cfg exact_text_root $rustflags"
    fi
    if [ "$has_markdown" = 0 ]; then
        rustflags="--cfg exact_no_markdown $rustflags"
    fi
fi
if [ "$profile" = host-dev ]; then
    field_length=1
    tap_positions=1
    has_image_data=1
elif [ "$gestures" = 0 ]; then
    stub_gestures=1
    rustflags="--cfg exact_no_gestures $rustflags"
fi
if [ "$field_length" = 1 ]; then
    rustflags="--cfg exact_field_length $rustflags"
fi
sysroot=""
if [ "$profile" = web ] && [ "$installed" = 0 ]; then sysroot=$(rustc --print sysroot 2>/dev/null || true); fi
# All packages build and copy the same Cargo cdylib.
android_lock="$root/target/android/android-target.lock"
# Cargo compiles the host again for flags it has not seen.
compiled="$storage/compiled-$(printf '%s\n' "${CARGO_TARGET_DIR:-}" "$profile" "$rustflags" "$cargo_feature_flags" | cksum | tr ' ' -)"
# shellcheck disable=SC2086
printf '%s\n' $rustflags | sed -n 's/^exact_//p' | sort -u > "$stage/features"
if [ "$installed" = 0 ] && [ ! -e "$compiled" ]; then
    which="with the features this app uses"
    if [ "$dev_host" = 1 ]; then
        which="for development, with features for later edits"
    elif [ "$all_features$has_tier2" = 11 ]; then
        echo "This app has text that the full text engine draws, so it needs a host of its own." >&3
    fi
    echo "Compiling the Android host $which. This takes a few minutes, and later builds reuse it." >&3
    if [ -f "$storage/features" ]; then
        echo "Features that only this build or only the last one has: $(comm -3 "$storage/features" "$stage/features" | tr -d '\t' | paste -sd ' ' -)" >&3
    fi
elif [ "$installed" = 0 ] && [ -n "$links" ] && ! cmp -s "$links" "$storage/core-links.rs"; then
    echo "Compiling part of the Android host again, because the edit changed the code that this app links." >&3
fi
if [ "$abis" != arm64-v8a ] && { [ -f "$nv_stage/src/RustModule.kt" ] || [ -d "$nv_stage/src/jni" ]; }; then
    echo "Native modules with arm64-v8a libraries require host.android.abis set to [\"arm64-v8a\"] or --abis arm64-v8a." >&2
    exit 2
fi
if [ -n "$drawn" ]; then
    if [ "$(uname -s)" = Linux ] && [ -z "${EXACT_SPIRV_VAL:-}" ] && command -v bun >/dev/null 2>&1; then
        eval "$(bun "$root/gpu/scripts/vulkan-environment.mjs")"
    fi
    if [ "$has_surfaces" = 1 ]; then
        EXACT_VULKAN_MANIFEST_SHA256=$(host_tool exact-android-tool bake-surfaces "$app_dir" \
            "$stage/assets/app.plan" "$stage/world-table" "$root/target/android/world-target-$pkg")
        export EXACT_VULKAN_MANIFEST_SHA256
    else
        . "$root/android/hybrid/bake-world.sh"
    fi
fi
common_flags=$rustflags
for abi in $(printf '%s' "$abis" | tr ',' ' '); do
    mkdir -p "$stage/lib/$abi"
    select_target
    echo "[2/6] Building libexact_android.so ($rust_target, profile=$profile)..." >&3
    if [ "$installed" = 1 ]; then
        if ! select_android_library "$root/android/hosts/$key" "$stage/unstripped/libexact_android.so"; then
            echo "No verified Android library for selection $selection ($profile, minimum API $api_level) and these native links. Select a toolchain release with this host." >&2
            exit 1
        fi
    elif [ "$rust_queries" = 1 ]; then
        query_library
    elif [ "$profile" = "web" ] && [ -n "$sysroot" ] && [ -d "$sysroot/lib/rustlib/src/rust/library/std" ]; then
        # Subshell prevents POSIX sh function-prefix assignments from leaking RUSTFLAGS into later cargo steps.
        (
            # shellcheck disable=SC2086
            export RUSTC_BOOTSTRAP=1 \
                RUSTFLAGS="$rustflags -Zunstable-options -C panic=immediate-abort"
            run_locked_cdylib_build "$android_lock" "$stage/unstripped/libexact_android.so" "$links" "$jni_map_file" \
                cargo build --manifest-path "$root/Cargo.toml" --profile "$profile" \
                --config "profile.${profile}.strip=false" -p exact-android $cargo_feature_flags \
                --target "$rust_target" --message-format=json-render-diagnostics \
                -Z build-std=std,panic_abort
        )
    else
        (
            # shellcheck disable=SC2086
            export RUSTFLAGS="$rustflags"
            run_locked_cdylib_build "$android_lock" "$stage/unstripped/libexact_android.so" "$links" "$jni_map_file" \
                cargo build --manifest-path "$root/Cargo.toml" --profile "$profile" \
                --config "profile.${profile}.strip=false" -p exact-android $cargo_feature_flags \
                --target "$rust_target" --message-format=json-render-diagnostics
        )
    fi
    [ "$installed" = 1 ] || { : > "$compiled" && cp "$stage/features" "$storage/features"; }
    strip_library android

    delivery_library
    sound_library
    widget_library
    if [ "$has_app_code" = 1 ]; then
        echo "[2b/6] Building libexact_app_code.so ($rust_target, profile=$profile)..." >&3
        app_code_mode=dev
        [ "$profile" = host-dev ] || app_code_mode=release
        # Builds for two devices can run at once.
        app_code_work="${EXACT_APP_CODE_WORK:-$storage/app-code-$pkg}"
        host_tool exact-android-tool build-app-code \
            "$app_dir" "$app_code_work" "$rust_target" "$api_level" "$app_code_mode" \
            "$stage/lib/$abi/libexact_app_code.so"
    fi
    if [ -f "$nv_stage/src/RustModule.kt" ]; then
        . "$root/android/hybrid/rust-modules.sh"
    fi
    if [ "$has_uniform" = 1 ]; then
        . "$root/android/hybrid/uniform.sh"
    fi
    if [ -n "$drawn" ]; then
        echo "[2b/6] Building per-app libexact_surface.so for $drawn..." >&3
        require_ndk
        world_lock="$root/target/android/world-target-$pkg.lock"
        (
            export CARGO_TARGET_DIR="$root/target/android/world-target-$pkg"
            # `-z defs` refuses a direct call to a platform function newer than the app's minimum API.
            export RUSTFLAGS="--cfg exact_baked_shaders$world_cfgs -C link-arg=-Wl,-z,max-page-size=${page_size:-16384} -C link-arg=-Wl,-z,defs"
            run_locked_cdylib_build "$world_lock" "$stage/unstripped/libexact_surface.so" "" "" \
                cargo build --offline --manifest-path "$stage/world-table/Cargo.toml" ${surface_features:-} \
                --release --target "$rust_target" \
                --message-format=json-render-diagnostics \
                --config "$root/toolchain/device/release.toml" \
                --config 'profile.release.overflow-checks=true' \
                --config 'profile.release.panic="unwind"'
        )
        if [ -x "$strip_bin" ]; then
            "$strip_bin" --strip-all -o "$stage/lib/$abi/libexact_surface.so" "$stage/unstripped/libexact_surface.so"
        else
            cp "$stage/unstripped/libexact_surface.so" "$stage/lib/$abi/libexact_surface.so"
        fi
    fi

    if [ "$abis" != "$abi" ]; then
        mkdir "$stage/unstripped/$abi"
        mv "$stage/unstripped/"*.so "$stage/unstripped/$abi/"
    fi
done

echo "[3/6] Compiling Kotlin/Java sources..." >&3
widget_painters
has_ibc=$app_ibc has_app_http=$app_http has_app_upload=$app_upload has_app_download=$app_download
has_ibex_http=0
[ "$has_app_http$has_ibc" != 11 ] || has_ibex_http=1
has_library_http=0
[ "$has_app_http$has_app_code" != 11 ] || has_library_http=1
set --
host_dir="$root/android/hybrid/app/src/main/java/exact/android"
. "$root/android/hybrid/host-sources.sh"
if [ "$has_video_part" = 1 ]; then
    [ "$profile" = host-dev ] && diagnostics=true || diagnostics=false
    printf 'package exact.android\ninternal const val VIDEO_PART_DIAGNOSTICS = %s\n' "$diagnostics" > "$stage/VideoDiagnostics.kt"
    set -- "$@" "$stage/VideoDiagnostics.kt"
fi
if [ "$has_markdown" = 1 ]; then
    set -- "$@" "$host_dir/atoms/TextRuns.kt"
fi
if [ "$has_atoms" = 1 ]; then
    set -- "$@" "$host_dir/atoms/FieldAtoms.kt"
fi
case "$has_gradients$has_background_layers" in
    10) set -- "$@" "$host_dir/gradients/BackgroundLayersStub.kt" ;;
    11) set -- "$@" "$host_dir/gradients/BackgroundLayers.kt" ;;
esac
if [ "$has_key_routes$has_key_shortcuts$has_surfaces" != 000 ]; then
    set -- "$@" "$host_dir/keyboard/KeyNames.kt"
fi
case $has_event_streams$has_socket_streams in
    10) set -- "$@" "$host_dir/streams/SocketStreamStub.kt" ;;
    11) set -- "$@" "$host_dir/streams/SocketStream.kt" ;;
esac
if [ "$has_wall_clock" = "1" ]; then
    case $(sed -n 's/^offset_wake=//p' "$stage/providers.meta") in
        1) set -- "$@" "$host_dir/clock/OffsetWake.kt" ;;
        0) set -- "$@" "$host_dir/clock/OffsetWakeStub.kt" ;;
        *) echo "Update exact-android-tool to report the offset wake." >&2; exit 1 ;;
    esac
    # An edit of a development build can add the first read of the hours.
    case $dev_host$(sed -n 's/^chosen_hours=//p' "$stage/providers.meta") in
        10 | ?1) set -- "$@" "$host_dir/clock/ChosenHours.kt" ;;
        00) set -- "$@" "$host_dir/clock/ChosenHoursStub.kt" ;;
        *) echo "Update exact-android-tool to report the chosen hours." >&2; exit 1 ;;
    esac
    set -- "$@" "$host_dir/clock/ExactWallClock.kt" "$host_dir/$version_source" "$host_dir/$languages_source"
fi
if [ "$has_frames" = 1 ]; then
    set -- "$@" "$host_dir"/frames/*.kt
    if [ "$has_frame_tabs" = 1 ]; then
        set -- "$@" "$host_dir/frames/tabs/FrameTabs.kt"
    else
        set -- "$@" "$host_dir/frames/tabs/FrameTabsStub.kt"
    fi
    [ "$has_video" = 1 ] || set -- "$@" "$host_dir/video/VideoGeometry.kt"
fi
if [ "$has_video" = "1" ]; then
    set -- "$@" "$host_dir/video/VideoGeometry.kt" "$host_dir/video/VideoPositions.kt" "$host_dir/video/ExactVideoHost.kt"
    if [ "$has_video_controls" = "1" ]; then
        set -- "$@" "$host_dir/video/ExactVideoControls.kt"
    else
        set -- "$@" "$host_dir/video/ExactVideoControlsStub.kt"
    fi
fi
if [ "$has_video_picture" = 1 ]; then
    set -- "$@" "$host_dir/video/PictureInsets.kt"
fi
if [ "$has_audio" = "1" ]; then
    set -- "$@" "$host_dir/audio/ExactAudioHost.kt"
fi
if [ "$has_video$has_audio" != "00" ]; then
    set -- "$@" "$host_dir/media/MediaSource.kt"
    [ "$has_images" = 1 ] || set -- "$@" "$host_dir/images/AppFiles.kt"
    if [ "$has_background_playback" = "1" ]; then
        set -- "$@" "$host_dir/media/PlaybackService.kt"
        if [ "$has_media_artwork" = "1" ]; then
            set -- "$@" "$host_dir/media/MediaArtwork.kt"
        else
            set -- "$@" "$host_dir/media/MediaArtworkStub.kt"
        fi
    else
        set -- "$@" "$host_dir/media/PlaybackServiceStub.kt"
    fi
fi
if [ "$has_ibc" = "1" ]; then
    set -- "$@" "$root/android/hybrid/app/src/main/java/exact/android/ibex/ExactIbexBoot.kt"
fi
if [ "$rust_queries" = 1 ]; then
    if [ "$query_files" = 1 ]; then
        set -- "$@" "$host_dir/sources/QueryFolders.kt"
    else
        set -- "$@" "$host_dir/sources/QueryFoldersStub.kt"
    fi
fi
if [ "$has_ibc" = 1 ] || [ "$rust_queries" = 1 ]; then
    if [ "$has_app_secrets" = 1 ]; then
        set -- "$@" "$host_dir/ibex/KeptSecrets.kt"
    else
        set -- "$@" "$host_dir/ibex/KeptSecretsStub.kt"
    fi
fi
if [ "$has_app_upload" = 1 ]; then
    set -- "$@" "$host_dir/ibex/AppUpload.kt"
    [ "$has_images$has_video$has_audio" != 000 ] || set -- "$@" "$host_dir/images/AppFiles.kt"
elif [ "$has_ibex_http" = 1 ]; then
    set -- "$@" "$host_dir/ibex/AppUploadStub.kt"
fi
if [ "$has_app_download" = 1 ]; then
    set -- "$@" "$host_dir/ibex/AppDownload.kt"
elif [ "$has_ibex_http" = 1 ]; then
    set -- "$@" "$host_dir/ibex/AppDownloadStub.kt"
fi
if [ "$has_clipboard" = "1" ]; then
    set -- "$@" "$root/android/hybrid/app/src/main/java/exact/android/clipboard/ExactClipboardWriter.kt" \
        "$root/modules/packages/clipboard/android/ClipboardText.kt"
fi
if [ "$has_hrefs" = "1" ]; then
    set -- "$@" "$root/android/hybrid/app/src/main/java/exact/android/links/ExactExternalLink.kt"
fi
if [ "$has_colour_roles" = "1" ]; then
    set -- "$@" "$root/android/hybrid/app/src/main/java/exact/android/colours/ExactDynamicPalette.kt"
fi
if [ "$has_vectors" = "1" ]; then
    set -- "$@" "$root/android/hybrid/app/src/main/java/exact/android/vectors/ExactVectorRenderer.kt"
fi
if [ "$has_dialogs" = "1" ]; then
    set -- "$@" \
        "$root/android/hybrid/app/src/main/java/exact/android/dialogs/ExactDialogHost.kt" \
        "$root/android/hybrid/app/src/main/java/exact/android/dialogs/Alerts.kt" \
        "$root/android/hybrid/app/src/main/java/exact/android/dialogs/SheetDetentState.kt" \
        "$root/android/hybrid/app/src/main/java/exact/android/dialogs/SheetPredictiveBackState.kt"
fi
if [ "$has_routes" = "1" ]; then
    set -- "$@" "$host_dir"/predictiveback/*.kt
fi
[ "$has_delivery" = 0 ] || set -- "$@" "$host_dir"/delivery/*.kt "$host_dir/delivery/refusals/$refusals_source"
if [ "$has_local_calls" = 1 ]; then
    set -- "$@" "$host_dir"/localcalls/*.kt
    if [ "$has_native_views" = 0 ]; then
        set -- "$@" "$root/android/hybrid/app/src/main/java/exact/android/nativeviews/ExactNativeApi.kt"
    fi
fi
if [ "$has_native_views" = "1" ]; then
    set -- "$@" "$host_dir"/nativeviews/*.kt
fi
if [ "$has_symbols" = 1 ]; then
    set -- "$@" "$host_dir/symbols/ExactSymbolRenderer.kt"
fi
if [ "$has_images" = "1" ]; then
    for imf in "$root"/android/hybrid/app/src/main/java/exact/android/images/*.kt; do
        # host-sources.sh takes this file or its stub.
        [ "${imf##*/}" != SourcePictures.kt ] || continue
        if [ "$has_image_sizes" != "1" ] && [ "${imf##*/}" = ImageSizes.kt ]; then
            continue
        fi
        if [ "$has_image_data" = 0 ] && [ "${imf##*/}" = ImageData.kt ]; then
            imf="$host_dir/images/stubs/ImageDataStub.kt"
        fi
        if [ "$has_image_events" != "1" ]; then
            case "${imf##*/}" in
                ImageEvents.kt) continue ;;
                ImageResults.kt) imf="$root/android/hybrid/compile/ImageResultsStub.kt" ;;
            esac
        fi
        set -- "$@" "$imf"
    done
fi
if [ "$has_surfaces" = 1 ] || [ "$has_video_alpha" = 1 ]; then
    set -- "$@" "$host_dir/texture/TextureHolder.kt"
fi
if [ "$has_tier2" = "1" ]; then
    set -- "$@" "$host_dir"/tier2/*.kt
fi
if [ -n "$world_game" ]; then
    set -- "$@" "$host_dir/world/ExactWorldHost.kt"
elif [ "$has_surfaces" = 1 ]; then
    set -- "$@" "$host_dir/world/$surface_keyboard" "$host_dir/world/ExactSurfaceHost.kt" "$host_dir/world/SurfaceNative.kt"
fi
[ "$has_quiet_push" = 0 ] || set -- "$@" "$host_dir/push/QuietPush.kt"
if [ "$has_native_views$has_local_calls" = 00 ]; then
    for name in ExactProtocol LauncherIcons; do
        [ ! -f "$nv_stage/src/$name.kt" ] || set -- "$@" "$nv_stage/src/$name.kt"
    done
elif [ -f "$nv_stage/src/ExactProtocol.kt" ]; then
    set -- "$@" "$root/android/hybrid/compile/ExactProtocol.kt"
fi
printf '%s\0' "$@" > "$stage/kt-sources.list"

. "$root/android/hybrid/host-products.sh"

if host_dex load; then
    echo "Reusing verified host DEX." >&3
    rm "$stage/dex-key"
else
    [ -f "$r8_jar" ] || require_build_tools d8
    if [ "$has_native_views$has_local_calls" != "00" ] && [ "$has_frame_tabs" = 0 ] &&
        host_product classes load; then
        echo "Reusing verified Android host classes and provider API." >&3
        rm "$stage/classes-key"
    else
        compile_host "$@"
    fi

    if [ "$has_native_views$has_local_calls$has_frame_tabs$has_share_pictures$has_show_file" != "00000" ]; then
        mkdir -p "$stage/app-module-classes"
        app_module_cp="$android_jar:$kotlin_stdlib"
        for lib in "$nv_stage/exact-native-api.jar" "$nv_stage"/src/*.jar; do
            [ -f "$lib" ] || continue
            app_module_cp="$app_module_cp:$lib"
        done
        set --
        for nvf in "$nv_stage"/src/*.kt "$nv_stage"/src/provider_*/; do
            [ -e "$nvf" ] || continue
            # The host compiled these itself when it has no provider API.
            case "$has_native_views$has_local_calls/${nvf##*/}" in 00/ExactProtocol.kt | 00/LauncherIcons.kt) continue ;; esac
            set -- "$@" "$nvf"
        done
        compile_kotlin app_java -module-name exact-app-modules \
            -classpath "$app_module_cp" -d "$stage/app-module-classes" "$@"
    fi

    set -- "$stage/app-classes.jar"
    if [ "$app_code_kotlin" = 1 ]; then
        set -- "$@" "$app_code_work/kotlin/exact-app.jar" "$app_code_work/kotlin/app.jar"
    fi
    if [ -d "$stage/app-module-classes" ]; then
        (cd "$stage/app-module-classes" && zip -q -r "$stage/app-modules.jar" .)
        if [ -d "$nv_stage/src/META-INF/services" ]; then
            (cd "$nv_stage/src" && zip -q "$stage/app-modules.jar" META-INF/services/*)
        fi
        set -- "$@" "$stage/app-modules.jar"
        for lib in "$nv_stage"/src/*.jar; do
            [ ! -f "$lib" ] || set -- "$@" "$lib"
        done
    fi
    dex_kotlin_stdlib="$kotlin_stdlib"
    if [ "$app_code_kotlin" = 1 ] && [ -n "${EXACT_KOTLIN_HOME:-}" ] && [ -f "$EXACT_KOTLIN_HOME/lib/kotlin-stdlib.jar" ]; then
        dex_kotlin_stdlib="$EXACT_KOTLIN_HOME/lib/kotlin-stdlib.jar"
    fi
    app_code_kotlin_dev=0
    if [ "$app_code_kotlin" = 1 ] && [ "$app_code_dev" = 1 ]; then app_code_kotlin_dev=1; fi
    if [ -f "$r8_jar" ]; then
        set -- --release --min-api "$api_level" --lib "$android_jar" \
            --pg-conf "$root/android/hybrid/app/proguard-rules.pro" --output "$stage/dex" "$@"
        for option in "$has_ibc:ibex" "$has_app_code:app-code" "$app_code_dev:app-code-dev" "$app_code_kotlin:app-code-kotlin" "$app_code_kotlin_dev:app-code-kotlin-dev" "$has_hrefs:hrefs" "$has_delivery:delivery" "$has_widgets:widgets"; do
            if [ "${option%%:*}" = 1 ]; then
                set -- "$@" --pg-conf "$root/android/hybrid/app/proguard-${option#*:}.pro"
            fi
        done
        if [ -f "$nv_stage/src/consumer-marker" ]; then
            python3 -I "$root/android/hybrid/consumer_rules.py" "$nv_stage/src" \
                "$stage/app-modules.jar" "$dex_kotlin_stdlib"
            set -- "$@" --pg-conf "$nv_stage/src/consumer.pro"
        fi
        for rules in activities layouts; do
            [ ! -f "$nv_stage/src/$rules.pro" ] || set -- "$@" --pg-conf "$nv_stage/src/$rules.pro"
        done
        if [ -n "$play_input" ]; then
            set -- "$@" --pg-map-output "$stage/unstripped/mapping.txt"
        fi
        app_java -cp "$r8_jar" com.android.tools.r8.R8 "$@" "$dex_kotlin_stdlib"
    else
        "$build_tools/d8" \
            --release \
            --min-api "$api_level" \
            --lib "$android_jar" \
            --output "$stage/dex" \
            "$@" \
            "$dex_kotlin_stdlib"
    fi
fi

. "$root/android/hybrid/package-apk.sh"
