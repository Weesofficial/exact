//! The host of an app's own surfaces, between a stand-in view, page and threads.
use super::*;

const HOST: &str = "app/src/main/java/exact/android/world/ExactSurfaceHost.kt";

/// A fault of the host that the test must refuse: its name, and a text to replace once.
const SEEDS: [(&str, &str, &str); 130] = [
    ("mid_selection", "anchor = boundary(start)", "anchor = start"),
    ("mid_mark", "val high = boundary(maxOf(start, end))", "val high = maxOf(start, end)"),
    ("mid_replace", "commitRange(boundary(minOf(start, end)),", "commitRange(minOf(start, end),"),
    ("hide_on_down", "if (!pressing) finishSurfacePress()", "finishSurfacePress()"),
    ("drag_returns", "0 until event.historySize) {", "0 until 0) {"),
    ("revive_editor", "!tap && surface !== editor", "false"),
    ("skip_draft", "if (left != 0 || right != 0)", "if (false)"),
    ("lose_selection", "to else high", "to else low"),
    ("lose_selected_text", "null else draft.substring(low, high)", "null else null"),
    ("surrounding_end", "draft.substring(start, end)", "draft.substring(start)"),
    ("ignore_replace", "return commitRange(boundary(minOf(start, end)), boundary(maxOf(start, end)), text)", "return true"),
    ("half_emoji", "if (start < low && splitsPair(start)) start--", ""),
    ("keep_previous_keyboard", "changed || connection?.composing != true", "changed"),
    ("lose_live_draft", "changed || connection?.composing != true", "true"),
    ("resize_each_frame", "page.scene.keyboardMotion.isMoving", "false"),
    ("paused_editor", "        if (SURFACE_KEYBOARD) for (current in mounted) page.leaveEditor(current.surface)", ""),
    ("closed_editor", "            retire()\n            super.closeConnection()", "            super.closeConnection()"),
    ("all_type", "node.flags and OPENS_KEYBOARD == 0", "false"),
    ("drag_types", "downX.isFinite()", "true"),
    ("covered_editor", "        editor = null\n", ""),
    ("no_reveal", "        reveal?.let { page.revealField(it) }", ""),
    ("stale_connection", "connection === this", "true"),
    ("lost_range", "mark(draft, low, high)", "mark(draft, 0, high)"),
    ("split_pair", "start + text.length", "start + Character.codePointCount(text, 0, text.length)"),
    ("lost_finish", "mark(draft, -1, -1)", "mark(\"\", -1, -1)"),
    ("wrong_units", "delete(before, after, true)", "delete(after, before, false)"),
    ("lost_enter", "commitText(\"\\n\", 1)", "true"),
    ("first_tool", "event.getToolType(index)", "event.getToolType(0)"),
    ("hover_button", "buttons = 0", "buttons = event.buttonState"),
    ("stale_exit_modifiers", "if (event != null) finger.meta = event.metaState", ""),
    ("lost_exit", "hovered = finger", "hovered = null"),
    ("lost_layout", "surface.key(code, key, meta, true)", "surface.key(code, code, meta, true)"),
    ("lost_modifiers", "surface.key(old.code, old.key, meta, false)", "surface.key(old.code, old.key, 0, false)"),
    ("alt_stays", "event.unicodeChar != 0", "false"),
    ("takes_meta", "val claims = !event.isMetaPressed", "val claims = true"),
    ("unnamed_key", "if (code.isEmpty()) null else reader.keyOf(event)", "reader.keyOf(event) ?: \"\""),
    ("lost_release", " || event.repeatCount == 0)", ")"),
    ("lost_accent", "accent = character and", "accent = 0 and"),
    ("chord_takes_accent", "if (chord) return String(Character.toChars(character))", ""),
    ("refused_key_takes_accent", "            reader.accent = accent\n", ""),
    ("tab_stays", "event.keyCode == KeyEvent.KEYCODE_TAB && event.isCtrlPressed", "false"),
    ("button_and_canvas", "if (page.isFocused) blur(0)", "Unit"),
    ("wheel_modifiers", "/ page.density, event.metaState)", "/ page.density, 0)"),
    ("late_key", "!event.isMetaPressed && page.surfaces.any { it.input.key(event) } || super", "super"),
    ("chord_twice", "!event.isMetaPressed && page.surfaces", "page.surfaces"),
    ("page_key", "!focused || !page.isFocused", "!page.isFocused"),
    ("back_touch", "page.predictiveBackTakes(event)", "false"),
    ("page_hears_all", "page.handleTouch(event, hit.scrolling())", "page.handleTouch(event, null)"),
    ("page_keeps_scroll", "    fun cancel() {\n        unwatch()\n", "    fun cancel() {\n"),
    ("pinch_keeps_scroll", "            unwatch()\n            pinch", "            pinch"),
    ("contact_returns", "        ended = true\n    }\n}", "    }\n}"),
    ("pause_keeps_contact", "        page.cancelSurfaces()\n        resumed", "        resumed"),
    ("covered_key", "        cancel()\n        releaseKeys()\n    }\n\n", "        cancel()\n    }\n\n"),
    ("press_keeps_key", "                releaseKeys(pressing = true)\n                return false", "                return false"),
    ("field_keeps_key", "if (!gained) for (view in surfaces) view.input.releaseKeys()", "Unit"),
    ("window_keeps_key", "            current.view.input.releaseKeys()\n", ""),
    ("released_twice", "        held.clear()\n", ""),
    ("index_as_id", "event.findPointerIndex(finger.id)", "0"),
    ("window_point", "x / page.density, y / page.density", "x, y"),
    ("scroll_keeps_contact", "if (page.draggingScroll)", "if (false)"),
    ("pinch_keeps_contact", "            pointers(MotionEvent.ACTION_CANCEL)\n", ""),
    ("repeated_text", "if (description == text) return", "Unit"),
    ("old_generation", "page.scene.nodes[row.node]?.let(::matches) == true", "page.scene.nodes[row.node] != null"),
    ("lost_reader", "surface.setReading(it)", "Unit"),
    ("one_pane_hears", "mounted.count { it.view.input.touch(event) } > 0", "mounted.any { it.view.input.touch(event) }"),
    (
        "only_one",
        "mounted.count { !it.ending } < 4",
        "mounted.isEmpty()",
    ),
    (
        "failed_pane_counts",
        "mounted.count { !it.ending } < 4",
        "mounted.size < 4",
    ),
    (
        "outgoing_pane_counts",
        "if (shown.none(current.row::isSame)) unmount(current)",
        "if (shown.none(current.row::isSame)) activity.postOwnerResult { unmount(current) }",
    ),
    (
        "first_texture",
        "surfaces.find { it.matches(node) }",
        "surfaces.firstOrNull()",
    ),
    (
        "first_recipient",
        "ExactWorldSurface.POST_ACCEPTED -> continue",
        "ExactWorldSurface.POST_ACCEPTED -> return",
    ),
    ("no_scale", "canvas.scale(width / w, height / h)", "Unit"),
    (
        "failure_keeps_view",
        "                        unmount(next)\n",
        "",
    ),
    (
        "cached_parent",
        "page.scene.markAncestors(row.node, ancestors)",
        "Unit",
    ),
    ("old_parent", "ancestors.clear()", "Unit"),
    ("wrong_mount", " && node.generation == row.generation", ""),
    (
        "cached_frame",
        "        dirty()\n        super.",
        "        super.",
    ),
    ("no_size", "texture.layout(0, 0, w, h)", "Unit"),
    ("square", "if (corners != null) clipPath(corners)", "Unit"),
    (
        "no_clip",
        "if (!ready) canvas.clipRect(0f, 0f, 0f, 0f)",
        "Unit",
    ),
    ("no_invalidation", "        invalidate()\n", ""),
    ("no_draw", "        texture.draw(canvas)", "        Unit"),
    ("stalled", "current.texture.draw(canvas)", "Unit"),
    ("no_limit", "w > limit || h > limit", "false"),
    (
        "changed_args",
        "current != null -> current.setArgs(row.args)",
        "current != null -> Unit",
    ),
    ("first_args", "        next.setArgs(row.args)\n", ""),
    (
        "mounts_again",
        "if (shown.none(current.row::isSame))",
        "if (shown.none { it.isSame(current.row) && it.args.contentEquals(current.row.args) })",
    ),
    ("generation", " && generation == other.generation", ""),
    (
        "args_after_posts",
        "activity.postOwnerResult { show(shown) }",
        "activity.postOwnerResult { activity.postOwnerResult { show(shown) } }",
    ),
    ("lost_text", "held = text\n", "held = null\n"),
    (
        "failure_first",
        "held ?: take()",
        "held ?: if (failure != null && !failed) null else take()",
    ),
    (
        "failure_again",
        "            failed = failed || why != null\n",
        "",
    ),
    (
        "no_retry",
        "for (current in mounted) retry(current.report)",
        "Unit",
    ),
    (
        "no_retry_of_a_refusal",
        "for (report in ended) retry(report)",
        "Unit",
    ),
    (
        "endless_retry",
        "ended = ended.filter { shown.any(it.row::isSame) }",
        "Unit",
    ),
    ("no_drain", "        if (gave) activity.drainOwner()\n", ""),
    ("lives_on", "        last.surface.onDestroy()\n", ""),
    ("view_stays", "        root.removeView(last.view)\n", ""),
    (
        "fifth_is_silent",
        "                        hear(report)\n                    }\n                }\n            }",
        "                    }\n                }\n            }",
    ),
    (
        "refused_again",
        "ended.any { it.row.isSame(row) } -> continue",
        "false -> continue",
    ),
    ("any_name", "current.row.name != name || ", ""),
    ("silent_drop", "\"its earlier messages wait\"", "return"),
    ("after_the_end", "        if (destroyed) return\n", ""),
    (
        "no_start",
        "        if (started) next.run(true)\n",
        "",
    ),
    (
        "no_stop",
        "for (current in mounted) current.run(false)",
        "Unit",
    ),
    (
        "no_first_turn",
        "        activity.owner.execute { activity.sessionHandle.takeIf { it != 0L }?.let(::turned) }\n",
        "",
    ),
    (
        "early_turn",
        "        if (!::activity.isInitialized) return\n",
        "",
    ),
    (
        "never_ready",
        "next.view.ready = true",
        "Unit",
    ),
    (
        "old_picture",
        "if (next !in mounted || next.ending) return\n                next.view.ready = true",
        "page.surfaces.firstOrNull()?.ready = true",
    ),
    (
        "revive_after_failure",
        "                        ended = ended + report\n",
        "",
    ),
    (
        "picture_after_unmount",
        "page.changeSurface(last.view, false)",
        "Unit",
    ),
    ("shader_runs_hidden", "view.onShown(view.painted)", "Unit"),
    ("shader_outlives_activity", "next.run(started && it)", "next.run(it)"),
    ("hidden_shader_restarts", "!current.row.isShader || current.view.painted", "true"),
    ("type_stops_hidden", "if (row.isShader) next.view.onShown", "next.view.onShown"),
    ("full_scale", "?.let(surface::setRenderScale)", ""),
    ("any_scale", ".takeIf { it > 0.0 && it <= 1.0 }?", ""),
    ("vanishing_scale", "?.coerceAtLeast(1f / 8192)", ""),
    ("text_as_scale", " || kind != \"number\"", " || value.size != 8"),
    ("ready_revives", "if (next !in mounted || next.ending) return\n                next.view.ready", "if (next !in mounted) return\n                next.view.ready"),
    ("covers_page", "texture.isOpaque = !ShaderView(row.args).premultiplied", "Unit"),
    ("moves_anyway", "!ValueAnimator.areAnimatorsEnabled()", "false"),
    ("late_motion", "DurationScaleChangeListener { followMotion() }", "DurationScaleChangeListener { }"),
    ("missed_motion", "        started = true\n        followMotion()\n", "        started = true\n"),
    ("motion_listener_stays", "ValueAnimator.unregisterDurationScaleChangeListener(motion)", "Unit"),
    ("shader_takes_touch", "!row.isShader && isCanvasTargetLive", "isCanvasTargetLive"),
    ("early_ready", "if (next.view.ready) record(row.name, json) else early = json", "record(row.name, json)"),
    ("state_from_frame_thread", "if (!row.isShader) {", "if (!row.isShader || next.view.ready) {"),
    ("ready_after_failure", "if (next !in mounted || next.ending) return@postOwnerResult", "if (next !in mounted) return@postOwnerResult"),
    ("silent_shader", "if (row.isShader) fail(row, message)", "Unit"),
    ("silent_fifth_shader", "if (row.isShader) fail(row, why)", "Unit"),
];

/// Each seeded copy has a package of its own, so one compile holds many. All of them at once need
/// more than the compiler's 1 GB.
const BATCH: usize = 38;

#[test]
#[ignore = "compiles the host of an app's own surfaces with kotlinc and runs SurfaceHostTest on the JVM"]
fn an_app_surface_and_its_page_hear_each_other_in_order() {
    let jdk = tools::Jdk::resolve(&["java"]);
    let (kotlinc, stdlib) = tools::kotlin(&jdk);
    let sdk = tools::android_jar(36, true);
    let hybrid = repo_root().join("android/hybrid");
    let stage = TempDir(std::env::temp_dir().join(format!("exact-surface-{}", std::process::id())));
    fs::create_dir(&stage.0).unwrap();
    let doubles = hybrid.join("tests/jvm/surface");
    let shared = [
        "Access",
        "Animation",
        "Android",
        "Clock",
        "Context",
        "Graphics",
        "Json",
        "KeyEvent",
        "Keyboard",
        "Layout",
        "Log",
        "Surface",
        "View",
    ]
    .map(|n| doubles.join(format!("{n}.kt")));
    let sources = [
        hybrid.join(HOST),
        hybrid.join("app/src/main/java/exact/android/world/SurfaceKeyboard.kt"),
        hybrid.join("app/src/main/java/exact/android/keyboard/KeyNames.kt"),
        hybrid.join("app/src/main/java/exact/android/texture/TextureHolder.kt"),
        doubles.join("Host.kt"),
        doubles.join("SurfaceHostTest.kt"),
    ]
    .map(|path| {
        let source = fs::read_to_string(&path).unwrap();
        (path, source)
    });
    // Run the host without its editor too. A field can still open the keyboard beside it.
    let stub = fs::read_to_string(
        hybrid.join("app/src/main/java/exact/android/world/SurfaceKeyboardStub.kt"),
    )
    .unwrap();
    let without_editor = ("stub", sources[1].1.as_str(), stub.as_str());
    let copied = [&SEEDS[..], &[without_editor]].concat();
    for (batch, seeds) in copied.chunks(BATCH).enumerate() {
        let mut compile = kotlinc();
        compile
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(std::env::join_paths([&sdk, &stdlib]).unwrap())
            .args(&shared)
            .args(sources.iter().map(|(path, _)| path));
        for &(name, from, to) in seeds {
            assert_eq!(
                sources[..4]
                    .iter()
                    .map(|(_, s)| s.matches(from).count())
                    .sum::<usize>(),
                1,
                "{name}"
            );
            // Kotlin names the class of `main` after its file.
            let copies = stage.0.join(name);
            fs::create_dir(&copies).unwrap();
            for (index, (path, source)) in sources.iter().enumerate() {
                let package = format!("package exact.android.{name}\n");
                let to = if index < 4 { to } else { from };
                let seeded = source.replacen(from, to, 1);
                let staged = copies.join(path.file_name().unwrap());
                let seeded = seeded.replacen("package exact.android\n", &package, 1);
                fs::write(&staged, seeded).unwrap();
                compile.arg(staged);
            }
        }
        let jar = stage.0.join(format!("surface-{batch}.jar"));
        run_checked(compile.arg("-d").arg(&jar), "kotlinc SurfaceHostTest");
        let run = |package: &str| {
            let mut java = jdk.command("java");
            java.arg("-cp")
                .arg(std::env::join_paths([&jar, &stdlib, &sdk]).unwrap())
                .arg(format!("{package}.SurfaceHostTestKt"));
            java
        };
        let output = run_checked(&mut run("exact.android"), "java SurfaceHostTest");
        assert!(output.contains("SurfaceHostTest passed"), "{output}");
        for (name, ..) in seeds {
            let mut copy = run(&format!("exact.android.{name}"));
            if *name == without_editor.0 {
                let output = run_checked(&mut copy, "java SurfaceHostTest");
                assert!(output.contains("SurfaceHostTest passed"), "{output}");
                continue;
            }
            let output = copy.output().unwrap();
            let why = tools::diagnostic(&output.stderr);
            // The stack of a refusal goes through the test's `main`.
            let refused = !output.status.success() && why.contains("SurfaceHostTestKt.main");
            assert!(refused, "{name} was not refused\n{why}");
        }
    }
}

#[test]
#[ignore = "compiles the surface rasterizer with kotlinc and runs it on the JVM"]
fn surface_glyphs_use_the_page_fonts_and_encode_the_bitmap() {
    let jdk = tools::Jdk::resolve(&["java"]);
    let (kotlinc, stdlib) = tools::kotlin(&jdk);
    let hybrid = repo_root().join("android/hybrid");
    let stage = TempDir(std::env::temp_dir().join(format!("exact-glyphs-{}", std::process::id())));
    fs::create_dir(&stage.0).unwrap();
    let jar = stage.0.join("glyphs.jar");
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&stdlib)
            .arg(hybrid.join("app/src/main/java/exact/android/world/SurfaceNative.kt"))
            .args(
                [
                    "Access",
                    "Android",
                    "Context",
                    "Graphics",
                    "KeyEvent",
                    "Keyboard",
                    "Log",
                    "Surface",
                    "View",
                    "GlyphTest",
                ]
                .map(|n| hybrid.join(format!("tests/jvm/surface/{n}.kt"))),
            )
            .arg("-d")
            .arg(&jar),
        "kotlinc GlyphTest",
    );
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(std::env::join_paths([&jar, &stdlib]).unwrap())
            .arg("exact.android.GlyphTestKt"),
        "java GlyphTest",
    );
}
