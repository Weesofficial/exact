#!/bin/sh
set -eu

# Build a release ARM64 Android APK for any Exact Contract app using the hybrid HWUI host.
# Usage: ./android/hybrid/build.sh <app-dir> [--out <apk>] [--pkg <package>] [--name <label>] [--profile <web|release|host-dev>] [--core] [--tier2] [--back-to-first-tab] [--allow-cleartext] [--origin <from>=<to>]
# `--origin` sends requests whose URL starts with <from> to <to> instead (a local replay server
# reached through `adb reverse`). It is local-dev only: it needs `--allow-cleartext`, and the
# verifier refuses the rewrite in a release APK. Without it the APK carries no rewrite.

root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
if [ $# -lt 1 ]; then
    echo "usage: $0 <app-dir> [--out <apk>] [--pkg <package>] [--name <label>] [--profile <web|release|host-dev>] [--core] [--tier2] [--back-to-first-tab] [--allow-cleartext] [--origin <from>=<to>]" >&2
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
allow_cleartext="0"
origin=""
origin_set="0"

while [ $# -gt 0 ]; do
    case "$1" in
        --play-input) play_input="$2"; shift 2 ;;
        --out) out_apk="$2"; shift 2 ;;
        --pkg) pkg="$2"; shift 2 ;;
        --name) app_name="$2"; shift 2 ;;
        --profile) profile="$2"; shift 2 ;;
        --core) use_core="1"; shift ;;
        --back-to-first-tab) back_to_first_tab="1"; shift ;;
        --tier2) force_tier2="1"; shift ;;
        --allow-cleartext) allow_cleartext="1"; shift ;;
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

if [ -f "$app_dir/delivery.json" ]; then
    echo "warning: The Android hybrid builder omits delivery.json, so this build cannot receive signed updates. See toolchain/guides/app.md." >&2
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
host_tool() (
    name=$1
    shift
    if [ "$installed" = 1 ]; then
        exec "$root/bin/android/$name" "$@"
    fi
    exec cargo run --quiet --offline --manifest-path "$root/Cargo.toml" --profile host-dev \
        -p "$name" --bin "$name" -- "$@"
)
out_dir=$storage
if [ -n "$out_apk" ]; then out_dir=$(dirname -- "$out_apk"); fi
mkdir -p "$out_dir" "$storage"

# The package and numeric fields cannot contain colons. The label can.
format=apk
if [ -n "$play_input" ]; then format=play; fi
settings=$(host_tool exact-android-tool hybrid-manifest "$app_dir" "$format")
IFS=: read -r app_id version_code version_name rest <<EOF
$settings
EOF
pkg_override=$pkg
pkg=$(printf '%s' "${pkg:-$app_id}" | tr '-' '_')
app_name="${app_name:-${settings#*:*:*:}}"

android_recipe() {
    # The version script's contents matter. Its absolute producer path does not.
    python3 -I - "$stage" "$1" "$links" "$profile" "$rustflags" "$cargo_feature_flags" "$api_level" <<'PYEOF'
from hashlib import sha256
from pathlib import Path
import sys
stage = Path(sys.argv[1])
key = sha256()
key.update(b"product" if sys.argv[3] else b"dynamic")
for arg in sys.argv[4:-1]:
    key.update(arg.encode() + b"\0")
# Preserve the published API 29 host recipes.
minimum = sys.argv[-1]
if minimum != "29":
    key.update(b"min-sdk=" + minimum.encode() + b"\0")
if sys.argv[3]:
    key.update(sha256(Path(sys.argv[3]).read_bytes()).digest())
for path in (stage / "jni.map", Path(sys.argv[2])):
    key.update(sha256(path.read_bytes()).digest())
print(key.hexdigest())
PYEOF
}
# The pinned part groups libraries by emitter flags. Only a library whose
# digest completes the recipe for this plan and profile can enter the APK.
select_android_library() (
    for dir in "$1"/*; do
        lib="$dir/libexact_android.so"
        [ -f "$lib" ] || continue
        if [ "$(android_recipe "$lib")" = "${dir##*/}" ]; then
            cp "$lib" "$2" || exit 1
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
mkdir -p "$stage/assets" "$stage/lib/arm64-v8a" "$stage/unstripped" "$stage/classes" "$stage/dex"

if [ -n "$play_input" ] && [ "$profile:$use_core:$allow_cleartext:$origin_set" != "release:1:0:0" ]; then
    echo "Play needs a core release without cleartext traffic or a local origin" >&2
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
ndk=$(ls -d "$sdk"/ndk/* | sort -V | tail -1)
strip_bin="$ndk/toolchains/llvm/prebuilt/$ndk_host/bin/llvm-strip"
ar_bin="$ndk/toolchains/llvm/prebuilt/$ndk_host/bin/llvm-ar"

. "$root/android/hybrid/kotlin.sh"
# Packaging always needs these three tools. A host DEX built without R8 also needs d8.
require_build_tools() {
    for sdk_tool in aapt2 zipalign apksigner "$@"; do
        [ -x "$build_tools/$sdk_tool" ] && continue
        echo "Missing $sdk_tool in $sdk/build-tools. Run sdkmanager 'build-tools;37.0.0'" >&2
        exit 2
    done
}
require_ndk() {
    [ -x "$clang" ] && return
    echo "The Android NDK lacks aarch64-linux-android$api_level-clang. Set host.android.minSdkVersion to a supported API or install an NDK for API $api_level." >&2
    if [ "$api_level" -le 35 ]; then
        echo "Run sdkmanager 'ndk;27.1.12297006'" >&2
    fi
    exit 2
}
require_build_tools
require_kotlin

# Fail-closed single-"world" app.json parsing + per-app world-table crate generation (LLP 1225.001 D2).
host_tool exact-android-tool \
    gen-world-table "$app_dir" "$stage/world-table" > "$stage/world-table.meta"

world_crate=$(awk -F= '$1=="world_package"{print $2}' "$stage/world-table.meta")
world_game=$(awk -F= '$1=="world_stem"{print $2}' "$stage/world-table.meta")
if [ -n "$export_kit" ] && [ "$use_core:$world_game:$play_input:${CARGO_TARGET_DIR:-}" != "1:::" ]; then
    echo "Export a core APK without worlds or Cargo target directory overrides." >&2
    exit 2
fi

r8_jar="${R8_JAR:-/Applications/Android Studio.app/Contents/plugins/android/lib/r8.jar}"
if [ ! -f "$r8_jar" ] && [ -f "$sdk/cmdline-tools/latest/lib/r8.jar" ]; then
    r8_jar="$sdk/cmdline-tools/latest/lib/r8.jar"
fi
android_jar="$platform/android.jar"

echo "[1/6] Compiling Contract plan from $app_dir/app.contract..."
# `--json` reports refusals and warnings as one value, before the plan-size prose; it is shown
# only when the build refuses.
if ! host_tool contract \
    build "$app_dir/app.contract" --target android -o "$stage/assets/app.plan" --json > "$stage/contract.json"; then
    cat "$stage/contract.json" >&2
    exit 1
fi
if [ "$origin_set" = "1" ]; then
    printf '%s\n%s\n' "$origin_from" "$origin_to" > "$stage/assets/exact-origin.txt"
fi
host_tool exact-android-tool \
    gen-launch-exls "$stage/assets/app.plan" "$stage/assets/launch.exls" >/dev/null

nv_stage=$(mktemp -d "${TMPDIR:-/tmp}/.exact-nv-stage.XXXXXX")
nv_stage=$(CDPATH= cd -P -- "$nv_stage" && pwd)
EXACT_AAPT2="$build_tools/aapt2" EXACT_ANDROID_JAR="$android_jar" EXACT_ANDROID_PACKAGE="$pkg" \
    KOTLIN_STDLIB="$kotlin_stdlib" host_tool exact-android-tool \
    stage-native-views "$stage/assets/app.plan" "$app_dir" "$nv_stage/src" > "$stage/providers.meta"
provider_flag() {
    value=$(sed -n "s/^$1=//p" "$stage/providers.meta")
    case "$value" in
        0|1) echo "$value" ;;
        *) echo "Update exact-android-tool to report $1 as 0 or 1." >&2; exit 1 ;;
    esac
}
has_inputs=$(provider_flag single_line_inputs)
has_keyboard=$(provider_flag keyboard)
child_order=$(provider_flag child_order)
material_backdrop=$(provider_flag material_backdrop)
text_root=$(provider_flag text_root)
tap_positions=$(provider_flag tap_positions)
gestures=$(provider_flag gestures)
field_length=$(provider_flag field_length)
viewport_scheme=$(provider_flag viewport_scheme)
api_level=$(sed -n 's/^min_sdk=//p' "$stage/providers.meta")
: "${api_level:?Update exact-android-tool to report the app minimum API}"
clang="$ndk/toolchains/llvm/prebuilt/$ndk_host/bin/aarch64-linux-android${api_level}-clang"
[ "$installed" = 1 ] || require_ndk
for name in ExactModules.json ExactResources.json ExactNotices.txt; do
    if [ -f "$nv_stage/src/$name" ]; then
        cp "$nv_stage/src/$name" "$stage/assets/"
    fi
done
has_open_url=0
if [ -f "$nv_stage/src/url/OpenUrlGrants.kt" ]; then
    has_open_url=1
fi
has_local_calls=0
if [ -f "$nv_stage/src/calls.kt" ]; then
    has_local_calls=1
fi
has_native_views=0
if [ -f "$nv_stage/src/nv_entry.kt" ]; then
    has_native_views=1
fi

echo "[2/6] Building libexact_android.so (aarch64-linux-android, profile=$profile)..."
# Decode the plan once. The answers follow the query order.
host_tool exact-core-link \
    --has-images --has-clock --has-wall-clock --has-catalogs --has-app-sources --has-video --has-video-controls --has-transforms --has-gradients --has-backdrop-blur --has-status-bar-style --has-box-shadows --has-scene-overflow --has-rounded-clips --has-scroll-snap --has-layout-motion --has-list-reveals --has-field-commands --has-list-placement --has-press-detail "--has-clipboard-writer=$app_dir/app.json" --has-hrefs --has-link-role --has-vectors --has-fonts \
    --has-font-typography --has-text-decoration --has-text-box --material-sp --has-color-scheme --has-caret-color --has-accent-color --has-colour-roles --has-progress --has-dialogs --has-route-sheets --has-popovers --has-invokers --has-date-picker --has-select --has-routes --tier2-text --has-markdown --has-paragraphs --has-inline-controls --has-wakelock --has-root-settings --has-field-sizing --has-image-events --has-pan --has-image-sizes --has-page --has-bundle-version --has-reduced-motion --has-haptic-commands --has-composition-end \
    "$stage/assets/app.plan" > "$stage/plan-flags"
read -r has_images has_clock has_wall_clock has_catalogs has_ibc has_video has_video_controls has_transforms has_gradients has_backdrop_blur has_status_bar has_shadows has_scene_overflow has_rounded_clips has_scroll_snap has_layout_motion has_list_reveals has_field_commands has_placement has_press_detail has_clipboard has_hrefs has_link_role has_vectors has_fonts \
    has_font_typography has_text_decoration has_text_box material_sp has_color_scheme has_caret_color has_accent_color has_colour_roles has_progress has_dialogs has_route_sheets has_popovers has_invokers has_date_picker has_select has_routes has_tier2 has_markdown has_paragraphs has_inline_controls has_wakelock has_root_settings has_field_sizing has_image_events has_pan has_image_sizes has_page has_bundle_version has_reduced_motion has_haptics has_composition < "$stage/plan-flags"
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
if [ "$has_ibc" = "1" ]; then
    if [ ! -s "$stage/assets/app.ibc" ]; then
        echo "error: app sources require nonempty assets/app.ibc" >&2
        exit 1
    fi
else
    rm -f "$stage/assets/app.ibc"
fi
if [ "$has_vectors" = "1" ]; then
    host_tool exact-android-tool \
        bake-vectors "$stage/assets/app.plan" "$stage/assets/vectors.bin" >/dev/null
fi
has_scene_admission=0
if [ "$has_color_scheme" = "1" ] || [ "$has_accent_color" = "1" ] || [ "$has_caret_color" = "1" ]; then
    has_scene_admission=1
fi
if [ "$has_fonts" != "1" ] && [ -d "$app_dir/assets/fonts" ] && [ ! -L "$app_dir/assets/fonts" ]; then
    if find "$app_dir/assets/fonts" -maxdepth 4 -type f \( -iname '*.ttf' -o -iname '*.otf' \) -print -quit 2>/dev/null | grep -q .; then
        has_fonts="1"
    fi
fi
if [ "$has_fonts" = "1" ]; then
    host_tool exact-core-link \
        --font-stacks "$stage/assets/app.plan" "$stage/assets/font-stacks.json" >/dev/null
fi
if [ "$force_tier2" = "1" ]; then
    has_tier2="1"
fi
rustflags="--cfg exact_android_canvas --cfg exact_native -C force-unwind-tables=no -C link-arg=-Wl,--gc-sections -C link-arg=-Wl,--icf=all -C link-arg=-Wl,--no-eh-frame-hdr -C link-arg=-Wl,--pack-dyn-relocs=android+relr -C link-arg=-Wl,--use-android-relr-tags -C link-arg=-Wl,--exclude-libs,ALL -C link-arg=-Wl,-z,max-page-size=16384"
if [ "$material_backdrop" = 1 ]; then
    rustflags="--cfg exact_material_backdrop $rustflags"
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
    "$has_page:--cfg exact_page" \
    "$has_reduced_motion:--cfg exact_reduced_motion" \
    "$has_video:--cfg exact_video" \
    "$has_field_commands:--cfg exact_field_commands" \
    "$has_list_reveals:--cfg exact_list_reveals" \
    "$has_invokers:--cfg exact_invokers" \
    "$has_select:--cfg exact_select_control"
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
    "$has_layout_motion:layout_motion" \
    "$has_open_url:android_open_url" \
    "$has_root_settings:root_settings" \
    "$has_wakelock:wakelock"
do
    if [ "${option%%:*}" = 1 ]; then
        rustflags="--cfg exact_${option#*:} $rustflags"
    fi
done
if [ "$has_transforms" = "1" ]; then
    rustflags="--cfg exact_transforms $rustflags"
fi
if [ "$has_gradients" = "1" ]; then
    rustflags="--cfg exact_gradients $rustflags"
fi
if [ "$has_backdrop_blur" = "1" ]; then
    rustflags="--cfg exact_backdrop_blur $rustflags"
fi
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
if [ "$has_local_calls" = 1 ]; then
    rustflags="--cfg exact_local_calls $rustflags"
fi
if [ "$profile" = host-dev ]; then
    rustflags="--cfg exact_android_diagnostics $rustflags"
fi
cargo_feature_flags=""
if [ "$back_to_first_tab" = "1" ]; then
    cargo_feature_flags="--features back-to-first-tab"
fi
if [ "$has_native_views$has_local_calls" != "00" ]; then
    cargo_feature_flags="$cargo_feature_flags --features app-modules"
fi
if [ "$has_tier2" = "1" ]; then
    rustflags="--cfg exact_tier2_text --cfg exact_typography $rustflags"
    if [ "$has_markdown" = "1" ]; then
        rustflags="--cfg exact_markdown_runs $rustflags"
    fi
    cargo_feature_flags="$cargo_feature_flags --features tier2-text"
fi
for option in \
    "$has_paragraphs:inline-text" \
    "$has_ibc:ibex-carrier" \
    "$has_clipboard:clipboard-writer" \
    "$has_status_bar:status-bar" \
    "$has_shadows:box-shadows" \
    "$has_select:select"; do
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
# Each option names its part of the version map and the JNI functions that it exports.
jni_exports="Java_exact_android_Native_*; Java_exact_android_WindowScheme_*;"
for option in \
    "$has_dialogs:dialogs:Java_exact_android_DialogNative_*;" \
    "$has_popovers:popovers:Java_exact_android_PopoverNative_dismissPopover;" \
    "$has_layout_motion:layout:Java_exact_android_LayoutNative_*;" \
    "$has_ibc:ibc:Java_exact_android_IbexNative_*;" \
    "$has_colour_roles:colours:Java_exact_android_DynamicPaletteNative_*;" \
    "$has_hrefs:hrefs:Java_exact_android_HrefNative_*;" \
    "$has_native_views:native-views:Java_exact_android_ExactNativeViewHost_nativeCapability; Java_exact_android_NativeMeasurement_report;" \
    "$has_local_calls:calls:Java_exact_android_LocalCalls_*;" \
    "$has_clipboard:clipboard:Java_exact_android_ClipboardNative_*;" \
    "$has_root_settings:settings:Java_exact_android_SettingsNative_createApp;" \
    "$has_wakelock:wake:Java_exact_android_power_WakeNative_takeDelta;" \
    "$has_wall_clock:wall-clock:Java_exact_android_WallClockNative_*;" \
    "$has_page:page:Java_exact_android_PageNative_set;" \
    "$has_reduced_motion:motion:Java_exact_android_MotionNative_set;" \
    "$has_composition:composition:Java_exact_android_CompositionNative_finish;" \
    "$has_image_sizes:images:Java_exact_android_images_ImageNative_report;" \
    "$has_placement:placement:Java_exact_android_PlacementNative_*;" \
    "$has_open_url:url:Java_exact_android_OpenUrlNative_take;" \
    "$has_haptics:haptics:Java_exact_android_HapticNative_take;"
do
    if [ "${option%%:*}" = 1 ]; then
        option=${option#*:}
        jni_map_file="${jni_map_file%.map}-${option%%:*}.map"
        jni_exports="$jni_exports ${option#*:}"
    fi
done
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
selection="${has_images}-${has_vectors}-${has_tier2}-${has_fonts}-${has_font_typography}-${has_scene_admission}-${has_colour_roles}-${has_placement}"
if [ "$has_open_url" = 1 ]; then
    link_cfg="$link_cfg --cfg exact_android_open_url"
    selection="$selection-url"
fi
link_dir="$root/target/android/core-link-$selection"
if [ "$installed" = 1 ]; then
    key=$(python3 -I -c 'import hashlib,sys;print(hashlib.sha256(sys.argv[1].encode()).hexdigest())' "$link_cfg")
    emitter="$root/bin/android/$key/android-link"
    if [ -n "$world_game" ] || [ ! -x "$emitter" ]; then
        echo "This toolchain lacks Android selection $selection ($profile). Select a release that includes these features." >&2
        exit 1
    fi
    # shellcheck disable=SC2086
    "$emitter" "$stage/assets/app.plan" "$stage/core-links.rs" $link_extra_flags
else
    # shellcheck disable=SC2086
    (
        export CARGO_TARGET_DIR="$link_dir" RUSTFLAGS="$link_cfg"
        host_tool exact-core-link "$stage/assets/app.plan" "$stage/core-links.rs" $link_extra_flags
    )
fi
# Published module previews read layout through the dynamic engine.
links=""
stub_gestures=0
if [ "$use_core" = 1 ] && {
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
    # A reloaded plan can introduce a layout pan or a viewport reader.
    has_pan=1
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
if [ "$installed" = 1 ]; then
    if ! select_android_library "$root/android/hosts/$key" "$stage/unstripped/libexact_android.so"; then
        echo "No verified Android library for selection $selection ($profile, minimum API $api_level) and these native links. Select a toolchain release with this host." >&2
        exit 1
    fi
elif [ "$profile" = "web" ] && [ -n "$sysroot" ] && [ -d "$sysroot/lib/rustlib/src/rust/library/std" ]; then
    # Subshell prevents POSIX sh function-prefix assignments from leaking RUSTFLAGS into later cargo steps.
    (
        # shellcheck disable=SC2086
        export RUSTC_BOOTSTRAP=1 \
            CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$clang" \
            CC_aarch64_linux_android="$clang" \
            AR_aarch64_linux_android="$ar_bin" \
            RUSTFLAGS="$rustflags -Zunstable-options -C panic=immediate-abort"
        run_locked_cdylib_build "$android_lock" "$stage/unstripped/libexact_android.so" "$links" "$jni_map_file" \
            cargo build --manifest-path "$root/Cargo.toml" --profile "$profile" \
            --config "profile.${profile}.strip=false" -p exact-android $cargo_feature_flags \
            --target aarch64-linux-android --message-format=json-render-diagnostics \
            -Z build-std=std,panic_abort
    )
else
    (
        # shellcheck disable=SC2086
        export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$clang" \
            CC_aarch64_linux_android="$clang" \
            AR_aarch64_linux_android="$ar_bin" \
            RUSTFLAGS="$rustflags"
        run_locked_cdylib_build "$android_lock" "$stage/unstripped/libexact_android.so" "$links" "$jni_map_file" \
            cargo build --manifest-path "$root/Cargo.toml" --profile "$profile" \
            --config "profile.${profile}.strip=false" -p exact-android $cargo_feature_flags \
            --target aarch64-linux-android --message-format=json-render-diagnostics
    )
fi
if [ -x "$strip_bin" ]; then
    "$strip_bin" --strip-all -o "$stage/lib/arm64-v8a/libexact_android.so" "$stage/unstripped/libexact_android.so"
else
    cp "$stage/unstripped/libexact_android.so" "$stage/lib/arm64-v8a/libexact_android.so"
fi

if [ -n "$world_game" ]; then
    echo "[2b/6] Baking Vulkan shaders and building per-app libexact_surface.so for world=$world_game ($world_crate)..."
    require_ndk
    . "$root/android/hybrid/bake-world.sh"
    world_lock="$root/target/android/world-target-$pkg.lock"
    (
        export CARGO_TARGET_DIR="$root/target/android/world-target-$pkg"
        export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$clang"
        export CC_aarch64_linux_android="$clang"
        export RUSTFLAGS="--cfg exact_baked_shaders -C link-arg=-Wl,-z,max-page-size=16384"
        run_locked_cdylib_build "$world_lock" "$stage/unstripped/libexact_surface.so" "" "" \
            cargo build --offline --manifest-path "$stage/world-table/Cargo.toml" \
            --release --target aarch64-linux-android \
            --message-format=json-render-diagnostics \
            --config "$root/toolchain/device/release.toml" \
            --config 'profile.release.overflow-checks=true' \
            --config 'profile.release.panic="unwind"'
    )
    if [ -x "$strip_bin" ]; then
        "$strip_bin" --strip-all -o "$stage/lib/arm64-v8a/libexact_surface.so" "$stage/unstripped/libexact_surface.so"
    else
        cp "$stage/unstripped/libexact_surface.so" "$stage/lib/arm64-v8a/libexact_surface.so"
    fi
fi

echo "[3/6] Compiling Kotlin/Java sources..."
set --
host_dir="$root/android/hybrid/app/src/main/java/exact/android"
for f in "$host_dir"/*.kt; do
    base=$(basename "$f")
    if [ "$base" = HapticsStub.kt ] && [ "$has_haptics" = 1 ]; then
        f="$root/android/hybrid/app/src/main/java/exact/android/haptics/Haptics.kt"
    fi
    if [ "$base" = OpenUrlStub.kt ] && [ "$has_open_url" = 1 ]; then
        set -- "$@" "$nv_stage/src/url/OpenUrlGrants.kt"
        f="$root/android/hybrid/app/src/main/java/exact/android/url/OpenUrl.kt"
    fi
    case "$base" in
        FieldCommandsStub.kt) [ "$has_field_commands" = 0 ] || f="$host_dir/fields/FieldCommands.kt" ;;
        CompositionStub.kt) [ "$has_composition" = 0 ] || f="$host_dir/fields/Composition.kt" ;;
        CaretStub.kt) [ "$has_caret_color" = 0 ] || f="$host_dir/fields/Caret.kt" ;;
        WindowSchemeStub.kt) [ "$viewport_scheme" = 0 ] || f="$host_dir/scheme/WindowScheme.kt" ;;
        ExactDocumentActivityStub.kt) [ ! -f "$nv_stage/src/document-activity" ] || f="$host_dir/window/ExactDocumentActivity.kt" ;;
        GestureController.kt) [ "$stub_gestures" = 0 ] || f="$host_dir/gestures/GestureControllerStub.kt" ;;
        TapPositionsStub.kt) [ "$tap_positions" = 0 ] || f="$host_dir/gestures/TapPositions.kt" ;;
        KeyboardMotionStub.kt) [ "$has_keyboard" = 0 ] || f="$host_dir/keyboard/KeyboardMotion.kt" ;;
        StatusBarStub.kt) [ "$has_status_bar" = 0 ] || f="$host_dir/window/StatusBar.kt" ;;
        BoxShadowStub.kt) [ "$has_shadows" = 0 ] || f="$host_dir/paint/BoxShadow.kt" ;;
        PressDetailStub.kt) [ "$has_press_detail" = 0 ] || f="$host_dir/press/PressDetail.kt" ;;
        TextBoxStub.kt) [ "$has_text_box" = 0 ] || f="$host_dir/text/TextBox.kt" ;;
        TextDecorationStub.kt) [ "$has_text_decoration" = 0 ] || f="$host_dir/text/TextDecoration.kt" ;;
        WheelScrollStub.kt)
            [ "$profile" != host-dev ] && [ "$has_scene_overflow" = 0 ] || f="$host_dir/scroll/WheelScroll.kt"
            ;;
        ScrollSnapStub.kt) [ "$has_scroll_snap" = 0 ] || f="$host_dir/scroll/ScrollSnap.kt" ;;
        PopoverStub.kt) [ "$has_popovers" = 0 ] || f="$host_dir/dialogs/Popover.kt" ;;
        RouteSheetsStub.kt) [ "$has_route_sheets" = 0 ] || f="$host_dir/dialogs/RouteSheets.kt" ;;
        LinkRoleStub.kt) [ "$has_link_role" = 0 ] || f="$host_dir/links/LinkRole.kt" ;;
        GestureController.kt) [ "$stub_gestures" = 0 ] || f="$host_dir/gestures/GestureControllerStub.kt" ;;
        ProgressStub.kt) [ "$has_progress" = 0 ] || f="$host_dir/controls/Progress.kt" ;;
        MaterialBackdropStub.kt) [ "$material_backdrop" = 0 ] || f="$host_dir/glass/MaterialBackdrop.kt" ;;
        ExactPickerHostStub.kt) [ "$has_date_picker" != 1 ] || f="$host_dir/pickers/ExactPickerHost.kt" ;;
        SelectMenuStub.kt) [ "$has_select" != 1 ] || f="$host_dir/pickers/SelectMenu.kt" ;;
        InputEditText.kt) [ "$has_inputs" != 0 ] || f="$host_dir/fields/InputEditTextStub.kt" ;;
    esac
    if [ "$base" = ChildOrderStub.kt ] && [ "$child_order" = 1 ]; then
        f="$root/android/hybrid/app/src/main/java/exact/android/order/ChildOrder.kt"
    fi
    if [ "$base" = SceneOverflowStub.kt ] && [ "$has_native_views$has_scene_overflow" != "00" ]; then
        f="$root/android/hybrid/app/src/main/java/exact/android/scroll/SceneOverflow.kt"
    fi
    if [ "$base" = ListRevealsStub.kt ] && [ "$has_list_reveals" = 1 ]; then
        f="$root/android/hybrid/app/src/main/java/exact/android/lists/ListReveals.kt"
    fi
    if [ "$base" = PlacementStub.kt ] && [ "$has_placement" = 1 ]; then
        f="$root/android/hybrid/app/src/main/java/exact/android/placement/ListPlacement.kt"
    fi
    if [ "$base" = MotionPreferenceStub.kt ] && [ "$has_reduced_motion" = 1 ]; then
        f="$host_dir/motion/MotionPreference.kt"
    fi
    if [ "$base" = LayoutPanStub.kt ] && [ "$has_pan" = 1 ]; then
        f="$root/android/hybrid/app/src/main/java/exact/android/pan/LayoutPan.kt"
    fi
    if [ "$base" = SettingsStub.kt ] && [ "$has_root_settings" = 1 ]; then
        f="$root/android/hybrid/app/src/main/java/exact/android/settings/Settings.kt"
    fi
    if [ "$base" = WakeActivityStub.kt ] && [ "$has_wakelock" = 1 ]; then
        f="$root/android/hybrid/app/src/main/java/exact/android/power/WakeActivity.kt"
    fi
    if [ "$base" = ScreenActivityStub.kt ] && [ -f "$nv_stage/src/natural-orientation" ]; then
        f="$root/android/hybrid/app/src/main/java/exact/android/orientation/ScreenActivity.kt"
    fi
    if [ -n "$world_game" ] && [ "$base" = "ExactWorldHostStub.kt" ]; then
        continue
    fi
    if [ "$base" = "WindowFont.kt" ] && [ "$material_sp" != 0 ]; then
        f="$stage/WindowFont.kt"
    fi
    if [ "$has_paragraphs" = 1 ] && [ "$base" = ParagraphStub.kt ]; then
        f="$host_dir/paragraph/Paragraph.kt"
    fi
    if [ "$has_inline_controls" = 1 ] && [ "$base" = InlineControlsStub.kt ]; then
        f="$host_dir/paragraph/InlineControls.kt"
    fi
    if [ "$has_rounded_clips" = 1 ] && [ "$base" = RoundedClipsStub.kt ]; then
        f="$host_dir/scroll/RoundedClips.kt"
    fi
    if [ "$base" = VirtualHitTestStub.kt ] &&
        [ "$has_inline_controls$has_native_views$has_rounded_clips$has_transforms:$stub_gestures" != 0000:1 ]; then
        f="$host_dir/geometry/VirtualHitTest.kt"
    fi
    if [ "$has_tier2" = "1" ] && [ "$base" = "Tier2HostStub.kt" ]; then
        continue
    fi
    if [ "$has_tier2" != "1" ] && [ "$base" = "Tier2Shaper.kt" ]; then
        continue
    fi
    if [ "$has_clock" = "1" ] && [ "$base" = "DeadlineWakeStub.kt" ]; then
        f="$host_dir/clock/DeadlineWake.kt"
    fi
    if [ "$has_page" = "1" ] && [ "$base" = "ExactPageStub.kt" ]; then
        f="$host_dir/page/ExactPage.kt"
    fi
    if [ "$has_layout_motion" = "1" ] && [ "$base" = "LayoutMotionStub.kt" ]; then
        f="$host_dir/layout/LayoutMotion.kt"
    fi
    if [ "$has_field_sizing" = "1" ] && [ "$base" = "GrowingFieldStub.kt" ]; then
        f="$host_dir/fields/GrowingField.kt"
    fi
    if [ "$has_fonts" = "1" ] && [ "$base" = "ExactFontRegistryStub.kt" ]; then
        f="$host_dir/fonts/ExactFontRegistry.kt"
    fi
    if [ -f "$nv_stage/src/ExactProtocol.kt" ] && [ "$base" = ExactProtocolStub.kt ]; then
        continue
    fi
    # The sources added after this loop replace these stubs. An entry with a folder is the replacement.
    for option in \
        "$has_images:ExactSymbolStub.kt" \
        "$has_images:ImageStoreStub.kt" \
        "$has_image_events:ImageEventsStub.kt" \
        "$has_image_sizes:ImageSizesStub.kt" \
        "$has_wall_clock:ExactWallClockStub.kt" \
        "$has_vectors:ExactVectorRendererStub.kt" \
        "$has_colour_roles:ExactDynamicPaletteStub.kt" \
        "$has_clipboard:ExactClipboardWriterStub.kt" \
        "$has_transforms:transforms/ExactTransforms.kt" \
        "$has_gradients:gradients/ExactGradients.kt" \
        "$has_backdrop_blur:backdrop/ExactBackdropBlur.kt" \
        "$field_scheme:fields/FieldScheme.kt" \
        "$field_length:fields/FieldLength.kt" \
        "$has_hrefs:ExactExternalLinkStub.kt" \
        "$has_ibc:ExactIbexBootStub.kt" \
        "$has_video:ExactVideoHostStub.kt" \
        "$has_dialogs:ExactDialogHostStub.kt" \
        "$has_routes:ExactPredictiveBackStub.kt" \
        "$has_local_calls:ExactLocalCallsStub.kt" \
        "$has_native_views:ExactNativeViewHostStub.kt"
    do
        case $option in
            "1:$base") continue 2 ;;
            1:*/"${base%Stub.kt}.kt") f="$host_dir/${option#1:}" ;;
        esac
    done
    set -- "$@" "$f"
done
if [ "$has_wall_clock" = "1" ]; then
    case $(sed -n 's/^offset_wake=//p' "$stage/providers.meta") in
        1) set -- "$@" "$host_dir/clock/OffsetWake.kt" ;;
        0) set -- "$@" "$host_dir/clock/OffsetWakeStub.kt" ;;
        *) echo "Update exact-android-tool to report the offset wake." >&2; exit 1 ;;
    esac
    set -- "$@" "$host_dir/clock/ExactWallClock.kt" "$host_dir/$version_source" "$host_dir/$languages_source"
fi
if [ "$has_video" = "1" ]; then
    set -- "$@" "$host_dir/video/VideoGeometry.kt" "$host_dir/video/ExactVideoHost.kt"
    [ "$has_images" = 1 ] || set -- "$@" "$host_dir/images/AppFiles.kt"
    if [ "$has_video_controls" = "1" ]; then
        set -- "$@" "$host_dir/video/ExactVideoControls.kt"
    else
        set -- "$@" "$host_dir/video/ExactVideoControlsStub.kt"
    fi
fi
if [ "$has_ibc" = "1" ]; then
    set -- "$@" "$root/android/hybrid/app/src/main/java/exact/android/ibex/ExactIbexBoot.kt"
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
        "$root/android/hybrid/app/src/main/java/exact/android/dialogs/SheetDetentState.kt" \
        "$root/android/hybrid/app/src/main/java/exact/android/dialogs/SheetPredictiveBackState.kt"
fi
if [ "$has_routes" = "1" ]; then
    set -- "$@" "$host_dir"/predictiveback/*.kt
fi
if [ "$has_local_calls" = 1 ]; then
    set -- "$@" "$root/android/hybrid/app/src/main/java/exact/android/localcalls/ExactLocalCalls.kt"
    if [ "$has_native_views" = 0 ]; then
        set -- "$@" "$root/android/hybrid/app/src/main/java/exact/android/nativeviews/ExactNativeApi.kt"
    fi
fi
if [ "$has_native_views" = "1" ]; then
    set -- "$@" "$host_dir"/nativeviews/*.kt
fi
if [ "$has_images" = "1" ]; then
    set -- "$@" "$root/android/hybrid/app/src/main/java/exact/android/symbols/ExactSymbolRenderer.kt"
    for imf in "$root"/android/hybrid/app/src/main/java/exact/android/images/*.kt; do
        if [ "$has_image_sizes" != "1" ] && [ "${imf##*/}" = ImageSizes.kt ]; then
            continue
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
if [ "$has_tier2" = "1" ]; then
    set -- "$@" "$host_dir"/tier2/*.kt
fi
if [ -n "$world_game" ]; then
    printf '%s\0' \
        "$root/android/shell/java/dev/exact/shell/ExactWorldSurface.java" \
        "$root/android/shell/java/dev/exact/shell/ExactWorldGlyphs.java" > "$stage/java-sources.list"
    set -- "$@" "$root/android/hybrid/app/src/main/java/exact/android/world/ExactWorldHost.kt"
fi
if [ -f "$nv_stage/src/ExactProtocol.kt" ]; then
    if [ "$has_native_views$has_local_calls" = "00" ]; then
        set -- "$@" "$nv_stage/src/ExactProtocol.kt"
    else
        set -- "$@" "$root/android/hybrid/compile/ExactProtocol.kt"
    fi
fi
printf '%s\0' "$@" > "$stage/kt-sources.list"

# Only the DEX depends on the minimum API. A class hit restores both host jars
# together and never restores providers, SDKs, R or DEX.
host_product() {
    EXACT_HOST_CACHE="${storage:-$root/target/android}" python3 -I - "$1" "$2" "$stage" "$nv_stage" "$root" "$kotlinc" \
        "$kotlin_compiler_cp" "$kotlin_stdlib" "$android_jar" "$r8_jar" "$api_level" <<'PYEOF'
from hashlib import sha256
from pathlib import Path
import os, shutil, sys, tempfile

kind, mode, stage, modules, root, runner, compiler_cp, stdlib, android, r8, minimum = sys.argv[1:]
stage, modules, root = Path(stage), Path(modules), Path(root)
if any(os.getenv(k) for k in ("JAVACMD", "JAVA_OPTS", "JAVA_TOOL_OPTIONS", "_JAVA_OPTIONS",
                               "JDK_JAVA_OPTIONS", "JDK_JAVAC_OPTIONS", "KOTLIN_RUNNER", "KOTLIN_COMPILER",
                               "KOTLIN_TOOL", "KOTLIN_HOME", "KOTLINC", "ZIPOPT")):
    sys.exit(1)
java = Path(shutil.which("java") or "").resolve()
jdk = java.parent.parent
if os.getenv("JAVA_HOME") and (Path(os.environ["JAVA_HOME"]) / "bin/java").resolve() != java:
    sys.exit(1)

recipe = root / "android/hybrid"
inputs = [recipe / "build.sh", java, jdk / "lib/modules", Path(stdlib), Path(android)]
inputs.extend(sorted((jdk / "lib/server").glob("libjvm.*")))
if compiler_cp:
    inputs.extend(map(Path, compiler_cp.split(os.pathsep)))
else:
    kotlin = Path(runner).resolve()
    libs = kotlin.parent.parent / "lib"
    if not (libs / "kotlin-compiler.jar").is_file():
        sys.exit(1)
    inputs.extend([kotlin, *sorted(libs.glob("*.jar"))])
if kind == "dex":
    inputs.extend([Path(r8), recipe / "app/proguard-rules.pro", recipe / "app/proguard-ibex.pro",
                   recipe / "app/proguard-hrefs.pro"])
    outputs = [stage / "dex/classes.dex"]
else:
    outputs = [stage / "app-classes.jar", modules / "exact-native-api.jar"]
    if (stage / "java-sources.list").exists():
        javac = Path(shutil.which("javac") or "").resolve()
        if javac != jdk / "bin/javac":
            sys.exit(1)
        inputs.append(javac)
for language in ["kt", "java"]:
    sources = stage / (language + "-sources.list")
    if language == "kt" or sources.exists():
        inputs.extend(Path(os.fsdecode(p)) for p in sources.read_bytes().split(b"\0") if p)

key = sha256(kind.encode())
if kind == "dex":
    key.update(minimum.encode())
for path in inputs:
    key.update(os.fsencode(path) + b"\0")
    digest = sha256()
    try:
        with path.open("rb") as f:
            for chunk in iter(lambda: f.read(1024 * 1024), b""):
                digest.update(chunk)
    except OSError:
        sys.exit(1)
    key.update(digest.digest())

before = stage / (kind + "-key")
cache = Path(os.environ["EXACT_HOST_CACHE"]) / ("host." + kind)
try:
    if mode == "load":
        before.write_bytes(key.digest())
        if not cache.is_file() or cache.stat().st_size > 32 * 1024 * 1024:
            sys.exit(1)
        record = cache.read_bytes()
        key.update(record[32:])
        if record[:32] != key.digest():
            sys.exit(1)
        body = record[32:]
        for output in outputs:
            length = int.from_bytes(body[:4], "little")
            if not length or length + 4 > len(body):
                sys.exit(1)
            output.write_bytes(body[4:4+length])
            body = body[4+length:]
        if body:
            sys.exit(1)
    else:
        if before.read_bytes() != key.digest():
            sys.exit(1)
        if kind == "dex" and list(outputs[0].parent.glob("*.dex")) != outputs:
            sys.exit(1)
        body = bytearray()
        for output in outputs:
            content = output.read_bytes()
            body.extend(len(content).to_bytes(4, "little"))
            body.extend(content)
        key.update(body)
        with tempfile.TemporaryDirectory(dir=cache.parent) as tmp:
            fresh = Path(tmp) / cache.name
            fresh.write_bytes(key.digest() + body)
            fresh.replace(cache)
except OSError:
    sys.exit(1)
PYEOF
}

# A whole DEX can only stand in for an app with no native providers.
host_dex() {
    [ "$profile" = host-dev ] && [ "$has_native_views$has_local_calls" = "00" ] && [ -z "$world_game$kotlin_compiler_jar" ] && [ -f "$r8_jar" ] || return 1
    host_product dex "$1"
}

compile_kotlin() {
    jvm=$1
    shift
    # Both launchers must use only the standard library passed on the classpath.
    set -- -jvm-target 17 -no-stdlib -no-reflect "$@"
    if [ -n "$kotlin_compiler_jar" ]; then
        "$jvm" -cp "$kotlin_compiler_cp" org.jetbrains.kotlin.cli.jvm.K2JVMCompiler "$@"
    elif [ -f "$kotlinc" ] && [ ! -x "$kotlinc" ]; then
        bash "$kotlinc" "$@"
    else
        "$kotlinc" "$@"
    fi
}

compile_host() {
    if [ -n "$world_game" ]; then
        xargs -0 javac -source 17 -target 17 -cp "$android_jar" -d "$stage/classes" < "$stage/java-sources.list"
    fi
    compile_kotlin java -classpath "$android_jar:$kotlin_stdlib:$stage/classes" \
        -d "$stage/classes" "$@"

    if [ "$has_native_views$has_local_calls" != "00" ]; then
        mkdir -p "$nv_stage/api/exact/android" "$nv_stage/api/META-INF"
        for cls in \
            ExactActivityResult ExactOperationEntry ExactModule ExactModuleEntry ExactModuleContext ExactTicket ExactFrameTick \
            ExactNativeEvents ExactNativeInstance ExactNativeFactory ExactNativeApiKt; do
            for cf in "$stage/classes/exact/android/${cls}.class" "$stage/classes/exact/android/${cls}"'$'*.class; do
                if [ -f "$cf" ]; then
                    cp "$cf" "$nv_stage/api/exact/android/"
                fi
            done
        done
        for km in "$stage"/classes/META-INF/*.kotlin_module; do
            if [ -f "$km" ]; then
                cp "$km" "$nv_stage/api/META-INF/"
            fi
        done
        (cd "$nv_stage/api" && zip -q -r "$nv_stage/exact-native-api.jar" .)
        if [ -f "$nv_stage/src/ExactProtocol.kt" ]; then
            rm "$stage/classes/exact/android/ExactProtocolKt.class"
        fi
    fi
    if [ "$has_image_sizes" = 0 ]; then
        rm -f "$stage/classes/exact/android/images/ImageSizesStubKt.class" "$stage/classes/exact/android/images/ImageSizesStub.class"
    fi
    # These hold only constants, inlined functions or type aliases: no DEX needs them.
    (
        cd "$stage/classes/exact/android"
        rm -f ImageEventsStubKt.class images/ImageResultsStubKt.class LayoutPanStubKt.class \
            LinkRoleStubKt.class \
            SettingsStubKt.class ScrollSnapStubKt.class orientation/ScreenActivityStubKt.class \
            HapticsStubKt.class \
            power/WakeActivityStubKt.class StatusBarStubKt.class BoxShadowStubKt.class \
            PopoverStubKt.class RouteSheetsStubKt.class RoundedClipsStubKt.class VirtualHitTestStubKt.class \
            InlineControlsStubKt.class OpenUrlStubKt.class ExactGradientsStubKt.class \
            ExactBackdropBlurStubKt.class CanvasEffectsKt.class SceneOverflowStubKt.class \
            TextBoxStubKt.class TextDecorationStubKt.class TextDecorationKt.class CaretStubKt.class \
            TapPositionsStubKt.class ExactPickerHostStubKt.class CompositionStubKt.class FieldCommandsStubKt.class ListRevealsStubKt.class \
            SelectMenuStubKt.class \
            ExactLocalCallsStubKt.class OffsetWakeStubKt.class ExactWallClockStubKt.class PreferredLanguagesStubKt.class \
            ExactPageStubKt.class WindowSchemeStubKt.class MotionPreferenceStubKt.class KeyboardMotionStubKt.class \
            ProgressStubKt.class \
            MaterialBackdropStubKt.class ChildOrderStubKt.class ExactControlsStubKt.class \
            FieldSchemeStubKt.class ExactDynamicPaletteStubKt.class \
            InputEditTextStubKt.class GrowingFieldStubKt.class FieldLengthStubKt.class \
            WheelScrollStubKt.class ExactDocumentActivityStubKt.class \
            PressDetailStubKt.class ExactExternalLinkStubKt.class
    )
    if [ "$has_field_commands$has_list_reveals" = "00" ]; then
        rm -f "$stage/classes/exact/android/SceneCommandsKt.class"
    fi
    if [ "$has_placement" = 0 ]; then
        rm -f "$stage/classes/exact/android/PlacementStubKt.class" \
            "$stage/classes/exact/android/PlacementStub.class" \
            "$stage/classes/exact/android/PlacementNative.class"
    fi
    if [ "$has_native_views" = "0" ]; then
        # All stub helpers in ExactNativeViewHostStub.kt are inline; remove the unreferenced
        # facade class so D8 fallback builds also ship zero native-view or stub classes (P9).
        rm -f "$stage/classes/exact/android/ExactNativeViewHostStubKt.class"
    fi
    (cd "$stage/classes" && zip -q -r "$stage/app-classes.jar" .)
}

# A provider edit invokes two short-lived JVMs. Avoid optimizing the compilers themselves.
app_java() {
    if [ "$profile" = host-dev ] && [ "$has_native_views$has_local_calls" != "00" ] &&
        java -XX:TieredStopAtLevel=1 -XX:+UseSerialGC -version >/dev/null 2>&1; then
        set -- -XX:TieredStopAtLevel=1 -XX:+UseSerialGC "$@"
    fi
    java "$@"
}

if host_dex load; then
    echo "Reusing verified host DEX."
    rm "$stage/dex-key"
else
    [ -f "$r8_jar" ] || require_build_tools d8
    if [ "$has_native_views$has_local_calls" != "00" ] && host_product classes load; then
        echo "Reusing verified Android host classes and provider API."
        rm "$stage/classes-key"
    else
        compile_host "$@"
    fi

    if [ "$has_native_views$has_local_calls" != "00" ]; then
        mkdir -p "$stage/app-module-classes"
        app_module_cp="$android_jar:$kotlin_stdlib:$nv_stage/exact-native-api.jar"
        for lib in "$nv_stage"/src/*.jar; do
            [ -f "$lib" ] || continue
            app_module_cp="$app_module_cp:$lib"
        done
        set --
        for nvf in "$nv_stage"/src/*.kt; do
            [ -f "$nvf" ] || continue
            set -- "$@" "$nvf"
        done
        compile_kotlin app_java -module-name exact-app-modules \
            -classpath "$app_module_cp" -d "$stage/app-module-classes" "$@"
    fi

    has_app_modules_jar=0
    if [ -d "$stage/app-module-classes" ]; then
        (cd "$stage/app-module-classes" && zip -q -r "$stage/app-modules.jar" .)
        has_app_modules_jar=1
    fi
    if [ -f "$r8_jar" ]; then
        set -- --release --min-api "$api_level" --lib "$android_jar" \
            --pg-conf "$root/android/hybrid/app/proguard-rules.pro"
        if [ "$has_ibc" = "1" ]; then
            set -- "$@" --pg-conf "$root/android/hybrid/app/proguard-ibex.pro"
        fi
        if [ "$has_hrefs" = "1" ]; then
            set -- "$@" --pg-conf "$root/android/hybrid/app/proguard-hrefs.pro"
        fi
        if [ -f "$nv_stage/src/activities.pro" ]; then
            set -- "$@" --pg-conf "$nv_stage/src/activities.pro"
        fi
        if [ -n "$play_input" ]; then
            set -- "$@" --pg-map-output "$stage/unstripped/mapping.txt"
        fi
        set -- "$@" --output "$stage/dex" "$stage/app-classes.jar"
        if [ "$has_app_modules_jar" = "1" ]; then
            set -- "$@" "$stage/app-modules.jar"
            for lib in "$nv_stage"/src/*.jar; do
                [ -f "$lib" ] || continue
                set -- "$@" "$lib"
            done
        fi
        app_java -cp "$r8_jar" com.android.tools.r8.R8 "$@" "$kotlin_stdlib"
    else
        set -- "$stage/app-classes.jar"
        if [ "$has_app_modules_jar" = "1" ]; then
            set -- "$@" "$stage/app-modules.jar"
            for lib in "$nv_stage"/src/*.jar; do
                [ -f "$lib" ] || continue
                set -- "$@" "$lib"
            done
        fi
        "$build_tools/d8" \
            --release \
            --min-api "$api_level" \
            --lib "$android_jar" \
            --output "$stage/dex" \
            "$@" \
            "$kotlin_stdlib"
    fi
fi

echo "[4/6] Packaging APK..."
manifest="$root/android/hybrid/app/src/main/AndroidManifest.xml"
if [ -f "$nv_stage/src/AndroidManifest.xml" ]; then
    manifest="$nv_stage/src/AndroidManifest.xml"
fi

python3 - "$manifest" "$stage/AndroidManifest.xml" "$pkg" "$app_name" "$world_game" "$allow_cleartext" "$api_level" <<'PYEOF'
from pathlib import Path
import sys
from xml.sax.saxutils import quoteattr
source, output, package, label, game, cleartext, minimum = sys.argv[1:]
xml = Path(source).read_text().replace('"EXACT_PACKAGE"', quoteattr(package))
xml = xml.replace('android:minSdkVersion="29"', f'android:minSdkVersion="{minimum}"')
if game:
    xml = xml.replace('<application', '<uses-feature android:name="android.hardware.vulkan.version" android:version="0x401000" android:required="true" />\n    <application', 1)
if cleartext == '1':
    xml = xml.replace('<application', '<application android:usesCleartextTraffic="true"', 1)
Path(output).write_text(xml.replace('"EXACT_APP_NAME"', quoteattr(label)))
PYEOF

if { [ "$has_images" = "1" ] || [ "$has_video" = "1" ] || [ "$has_fonts" = "1" ]; } && [ -d "$app_dir/assets" ] && [ ! -L "$app_dir/assets" ]; then
    python3 - "$app_dir/assets" "$stage/assets/app_assets" "$has_images" "$has_video" "$has_fonts" <<'PYEOF'
import os, shutil, sys
src_root, dst_root, has_images, has_video, has_fonts = sys.argv[1], sys.argv[2], sys.argv[3] == "1", sys.argv[4] == "1", sys.argv[5] == "1"
ALLOWED_EXT = set()
if has_images:
    ALLOWED_EXT.update({".png", ".jpg", ".jpeg", ".webp", ".gif", ".bmp", ".heic", ".heif"})
if has_video:
    ALLOWED_EXT.update({".mp4", ".m4v"})
if has_fonts:
    ALLOWED_EXT.update({".ttf", ".otf"})
for dirpath, dirnames, filenames in os.walk(src_root, followlinks=False):
    dirnames[:] = sorted(d for d in dirnames if not d.startswith(".") and not os.path.islink(os.path.join(dirpath, d)))
    for fn in sorted(filenames):
        if fn.startswith("."):
            continue
        full = os.path.join(dirpath, fn)
        if os.path.islink(full) or not os.path.isfile(full):
            continue
        if os.path.splitext(fn)[1].lower() not in ALLOWED_EXT:
            continue
        if has_video and os.path.splitext(fn)[1].lower() in {".mp4", ".m4v"} and os.path.splitext(fn)[1] not in {".mp4", ".m4v", ".MP4", ".M4V"}:
            raise SystemExit(f"bundled video `{fn}` must use lowercase `.mp4`/`.m4v` extension")
        if has_fonts and os.path.splitext(fn)[1].lower() in {".ttf", ".otf"} and os.path.splitext(fn)[1] not in {".ttf", ".otf", ".TTF", ".OTF"}:
            raise SystemExit(f"bundled font `{fn}` must use `.ttf`/`.otf` extension (no mixed case)")
        rel = os.path.relpath(full, src_root)
        dest = os.path.join(dst_root, rel)
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        shutil.copyfile(full, dest)
PYEOF
fi

# A Play worker needs the original module inputs. Stop before APK linking and signing.
if [ -n "$play_input" ]; then
    host_tool exact-android-tool check-hybrid-entries --play-input "$stage"
    mkdir "$play_input"
    cp -R "$stage/assets" "$stage/lib" "$stage/dex" "$stage/unstripped" "$play_input/"
    cp "$stage/AndroidManifest.xml" "$play_input/"
    if [ -f "$nv_stage/src/resources.zip" ]; then
        cp "$nv_stage/src/resources.zip" "$nv_stage/src/resource-ids.txt" "$play_input/"
    fi
    exit 0
fi

# Reuse the IDs compiled into the selected libraries' R classes.
set --
if [ -f "$nv_stage/src/resources.zip" ]; then
    set -- --stable-ids "$nv_stage/src/resource-ids.txt" "$nv_stage/src/resources.zip"
fi
if [ -n "$version_code" ]; then
    set -- "$@" --version-code "$version_code"
fi
if [ -n "$version_name" ]; then
    set -- "$@" --version-name "$version_name"
fi
"$build_tools/aapt2" link \
    -I "$android_jar" \
    --manifest "$stage/AndroidManifest.xml" \
    -A "$stage/assets" \
    -0 .plan \
    -0 .ibc \
    -0 .bin \
    -0 .shaders \
    -0 .assets \
    -0 .name \
    -0 .exls \
    -0 .json \
    -0 .mp4 \
    -0 .m4v \
    -0 .MP4 \
    -0 .M4V \
    -0 .ttf \
    -0 .otf \
    -0 .TTF \
    -0 .OTF \
    -o "$stage/unsigned.apk" "$@"

(
    cd "$stage"
    cp dex/classes*.dex .
    zip -q -0 -u unsigned.apk classes*.dex
    zip -q -0 -u unsigned.apk lib/arm64-v8a/libexact_android.so
    if [ -f lib/arm64-v8a/libexact_surface.so ]; then
        zip -q -0 -u unsigned.apk lib/arm64-v8a/libexact_surface.so
    fi
)

host_tool exact-android-tool check-hybrid-entries "$stage/unsigned.apk"
"$build_tools/zipalign" -f -P 16 4 "$stage/unsigned.apk" "$stage/aligned.apk"

keystore="$storage/debug.keystore"
if [ ! -f "$keystore" ]; then
    keytool -genkeypair -v -keystore "$stage/debug.keystore" -storepass android -keypass android \
        -alias exact -keyalg RSA -keysize 2048 -validity 10000 \
        -dname "CN=Exact,O=Exact,C=US" >/dev/null 2>&1
    mv -n "$stage/debug.keystore" "$keystore" 2>/dev/null || true
fi

echo "[5/6] Signing staged APK (v2/v3 only)..."
"$build_tools/apksigner" sign \
    --v1-signing-enabled false \
    --ks "$keystore" \
    --ks-pass pass:android \
    --ks-key-alias exact \
    --key-pass pass:android \
    --out "$stage/signed.apk" \
    "$stage/aligned.apk"

echo "[6/6] Verifying staged APK (exact-android-tool verify-hybrid)..."
set -- \
    verify-hybrid "$stage/signed.apk" \
    --app-dir "$app_dir" \
    --unstripped-android "$stage/unstripped/libexact_android.so"
if [ -n "$pkg_override" ]; then
    set -- "$@" --package "$pkg_override"
fi
if [ -n "$world_game" ]; then
    set -- "$@" --unstripped-surface "$stage/unstripped/libexact_surface.so"
fi
if [ "$has_native_views" = "1" ]; then
    set -- "$@" --expect-native-views
else
    set -- "$@" --no-native-views
fi
if [ "$allow_cleartext" = "1" ]; then
    set -- "$@" --allow-cleartext
fi
if [ "$has_colour_roles" = "1" ]; then set -- "$@" --expect-dynamic-colours; fi
if [ "$profile" = host-dev ]; then set -- "$@" --host-dev; fi
host_tool exact-android-tool "$@"

if [ -n "$export_kit" ]; then
    mkdir "$export_kit"
    cp "$root"/target/host-dev/contract "$root"/target/host-dev/exact-core-link \
        "$root"/target/host-dev/exact-android-tool "$export_kit/"
    cp "$link_dir/host-dev/exact-core-link" "$export_kit/android-link"
    cp "$stage/unstripped/libexact_android.so" "$export_kit/"
    printf '%s\n' "$link_cfg" > "$export_kit/selection"
    android_recipe "$export_kit/libexact_android.so" > "$export_kit/recipe"
    git -C "$root" rev-parse HEAD > "$export_kit/commit"
fi
mv "$stage/signed.apk" "$out_apk"
if [ -f "$stage/classes-key" ] && ! host_product classes save; then
    echo "Published $out_apk without updating the Android host classes." >&2
fi
if [ -f "$stage/dex-key" ] && ! host_dex save; then
    echo "Published $out_apk without updating the host DEX cache." >&2
fi
ls -lh "$out_apk" "$stage/lib/arm64-v8a/"*.so "$stage/dex/classes.dex"
