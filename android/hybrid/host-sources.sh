# build.sh sources this loop to append each Kotlin host file or its stub to the compiler arguments.
for f in "$host_dir"/*.kt; do
    base=$(basename "$f")
    if [ "$base" = CanvasCaptureStub.kt ] && [ "$has_canvas_capture" = 1 ]; then
        set -- "$@" "$nv_stage/src/capture/CaptureGrants.kt"
        [ "$has_images$has_video$has_audio$has_app_upload" != 0000 ] || set -- "$@" "$host_dir/images/AppFiles.kt"
        f="$host_dir/capture/CanvasCapture.kt"
    fi
    if [ "$base" = ShowFileStub.kt ] && [ "$has_show_file" = 1 ]; then
        set -- "$@" "$nv_stage/src/url/ShowFileGrants.kt"
        [ "$has_images$has_video$has_audio$has_app_upload$has_canvas_capture" != 00000 ] ||
            set -- "$@" "$host_dir/images/AppFiles.kt"
        f="$host_dir/url/ShowFile.kt"
    fi
    case "$base" in
        AppCodeStub.kt)
            if [ "$has_app_code" = 1 ]; then
                set -- "$@" "$host_dir/appcode/AppCodeNative.kt"
                if [ "$app_code_dev" = 1 ]; then
                    set -- "$@" "$host_dir/appcode/AppCodeDev.kt"
                    f="$host_dir/appcode/AppCodeKotlinStub.kt"
                    [ "$app_code_kotlin" = 0 ] || f="$host_dir/appcode/AppCodeKotlinDev.kt"
                else
                    f="$host_dir/appcode/AppCode.kt"
                fi
            fi
            ;;
        LibraryHttpStub.kt)
            if [ "$has_library_http" = 1 ]; then
                set -- "$@" "$host_dir/appcode/LibraryHttpEngine.kt"
                f="$host_dir/appcode/LibraryHttp.kt"
            fi
            ;;
        UniformStub.kt)
            [ "$has_uniform" != 1 ] || {
                set -- "$@" "$host_dir/uniform/UniformScreen.kt" "$host_dir/uniform/FieldPictures.kt"
                f="$host_dir/uniform/Uniform.kt"
            }
            ;;
        FieldCommandsStub.kt) [ "$has_field_commands" = 0 ] || f="$host_dir/fields/FieldCommands.kt" ;;
        DisclosureStub.kt) [ "$has_disclosures" = 0 ] || f="$host_dir/fields/Disclosure.kt" ;;
        FocusPairsStub.kt) [ "$has_focus_pairs" = 0 ] || f="$host_dir/fields/FocusPairs.kt" ;;
        CompositionStub.kt) [ "$has_composition" = 0 ] || f="$host_dir/fields/Composition.kt" ;;
        CaretStub.kt) [ "$has_caret_color" = 0 ] || f="$host_dir/fields/Caret.kt" ;;
        WindowSchemeStub.kt) [ "$viewport_scheme" = 0 ] || f="$host_dir/scheme/WindowScheme.kt" ;;
        ExactDocumentActivityStub.kt) [ ! -f "$nv_stage/src/document-activity" ] || f="$host_dir/window/ExactDocumentActivity.kt" ;;
        GestureStyles.kt) [ "$stub_gestures" = 0 ] || continue ;;
        GestureController.kt) [ "$stub_gestures" = 0 ] || f="$host_dir/gestures/GestureControllerStub.kt" ;;
        TapPositionsStub.kt) [ "$tap_positions" = 0 ] || f="$host_dir/gestures/TapPositions.kt" ;;
        KeySurfaceStub.kt) [ "$has_key_routes" = 0 ] || f="$host_dir/keyboard/KeySurface.kt" ;;
        FocusGroupsStub.kt) [ "$has_focus_groups" = 0 ] || f="$host_dir/keyboard/FocusGroups.kt" ;;
        FocusStopsStub.kt) [ "$has_focus_stops" = 0 ] || f="$host_dir/keyboard/FocusStops.kt" ;;
        ShortcutsStub.kt) [ "$has_key_shortcuts" = 0 ] || f="$host_dir/keyboard/Shortcuts.kt" ;;
        KeyboardDismissalStub.kt) [ "$has_keyboard_dismissal" = 0 ] || f="$host_dir/keyboard/KeyboardDismissal.kt" ;;
        KeyboardMotionStub.kt) [ "$has_keyboard" = 0 ] || f="$host_dir/keyboard/KeyboardMotion.kt" ;;
        DisplayCornerStub.kt) [ "$has_display_corner" = 0 ] || f="$host_dir/window/DisplayCorner.kt" ;;
        PointersStub.kt) [ "$has_pointers" = 0 ] || f="$host_dir/window/Pointers.kt" ;;
        ScreenTurnStub.kt) [ "$has_screen_turn" = 0 ] || f="$host_dir/window/ScreenTurn.kt" ;;
        StatusBarStub.kt) [ "$has_status_bar" = 0 ] || f="$host_dir/window/StatusBar.kt" ;;
        BorderPatternStub.kt) [ "$has_border_patterns" = 0 ] || f="$host_dir/paint/BorderPattern.kt" ;;
        ImageFadeStub.kt) [ "$has_image_fade" = 0 ] || f="$host_dir/paint/ImageFade.kt" ;;
        ImageBlurStub.kt) [ "$has_image_blur" = 0 ] || f="$host_dir/paint/ImageBlur.kt" ;;
        BoxShadowStub.kt) [ "$has_shadows" = 0 ] || f="$host_dir/paint/BoxShadow.kt" ;;
        ContextPressStub.kt) [ "$has_context" = 0 ] || f="$host_dir/press/ContextPress.kt" ;;
        EventFactsStub.kt) [ "$has_event_facts" = 0 ] || f="$host_dir/press/EventFacts.kt" ;;
        PressDetailStub.kt) [ "$has_press_detail" = 0 ] || f="$host_dir/press/PressDetail.kt" ;;
        HoverLookStub.kt) [ "$has_hover_look" = 0 ] || f="$host_dir/hover/HoverLook.kt" ;;
        PressFeedbackStub.kt) [ "$has_press" = 0 ] || f="$host_dir/press/PressFeedback.kt" ;;
        LineRoomStub.kt) [ "$has_line_room" = 0 ] || f="$host_dir/text/LineRoom.kt" ;;
        TextBoxStub.kt) [ "$has_text_box" = 0 ] || f="$host_dir/text/TextBox.kt" ;;
        DialPaintsStub.kt) [ "$has_dials" = 0 ] || f="$host_dir/text/DialPaints.kt" ;;
        AtomsStub.kt) [ "$has_atoms$has_markdown" != 01 ] || f="$host_dir/atoms/MarkdownLabels.kt" ;;
        TextDecorationStub.kt) [ "$has_text_decoration" = 0 ] || f="$host_dir/text/TextDecoration.kt" ;;
        TextLineInkStub.kt) [ "$has_text_line_ink" = 0 ] || f="$host_dir/text/TextLineInk.kt" ;;
        ScrollClipStub.kt) [ "$has_scroll_clip" = 0 ] || f="$host_dir/scroll/ScrollClip.kt" ;;
        TextLanguageStub.kt) [ "$has_text_language" = 0 ] || f="$host_dir/text/TextLanguage.kt" ;;
        TextGroupsStub.kt) [ "$has_text_groups" = 0 ] || f="$host_dir/text/TextGroups.kt" ;;
        TextSelectionStub.kt) [ "$has_text_selection" = 0 ] || f="$host_dir/text/TextSelection.kt" ;;
        SelectionEventsStub.kt) [ "$has_selection_events" = 0 ] || f="$host_dir/text/SelectionEvents.kt" ;;
        ShapedSelectionStub.kt) [ "$has_text_selection$has_tier2" != 11 ] || f="$host_dir/text/ShapedSelection.kt" ;;
        WheelScrollStub.kt)
            [ "$profile" != host-dev ] && [ "$has_scene_overflow" = 0 ] || f="$host_dir/scroll/WheelScroll.kt"
            ;;
        # The profile is host-dev also for an APK to give to someone.
        ScreenDumpStub.kt) [ "$development" = 0 ] || f="$host_dir/dump/ScreenDump.kt" ;;
        ScrollDragsStub.kt) [ "$has_scroll_drags" = 0 ] || f="$host_dir/scroll/ScrollDrags.kt" ;;
        SwipeRowsStub.kt) [ "$has_swipe_rows" = 0 ] || f="$host_dir/scroll/SwipeRows.kt" ;;
        TileReorderStub.kt) [ "$has_tile_reorder" = 0 ] || f="$host_dir/gestures/TileReorder.kt" ;;
        PullRefreshStub.kt) [ "$has_pull_refresh" = 0 ] || f="$host_dir/scroll/PullRefresh.kt" ;;
        PointerInputStub.kt) [ "$has_pointer_events" = 0 ] || f="$host_dir/press/PointerInput.kt" ;;
        SnapChangesStub.kt) [ "$has_snap_changes" = 0 ] || f="$host_dir/scroll/SnapChanges.kt" ;;
        SourcePicturesStub.kt) [ "$has_source_pictures" = 0 ] || f="$host_dir/images/SourcePictures.kt" ;;
        LoadSizesStub.kt) [ "$has_load_sizes" = 0 ] || f="$host_dir/geometry/LoadSizes.kt" ;;
        PinchesStub.kt) [ "$has_pinch" = 0 ] || f="$host_dir/gestures/Pinches.kt" ;;
        ScrollZoomStub.kt) [ "$has_scroll_zoom" = 0 ] || f="$host_dir/scroll/ScrollZoom.kt" ;;
        MotionResultsStub.kt) [ "$has_motion_results" = 0 ] || f="$host_dir/motion/MotionResults.kt" ;;
        RevealResultsStub.kt) [ "$has_reveal_results" = 0 ] || f="$host_dir/lists/RevealResults.kt" ;;
        HapticsStub.kt) [ "$has_haptics" = 0 ] || f="$host_dir/haptics/Haptics.kt" ;;
        OpenUrlStub.kt) [ "$has_open_url" = 0 ] || { set -- "$@" "$nv_stage/src/url/OpenUrlGrants.kt"; f="$host_dir/url/OpenUrl.kt"; } ;;
        ShareStub.kt) [ "$has_share" = 0 ] || f="$host_dir/url/Share.kt" ;;
        LaunchQueueStub.kt) [ "$has_share_pictures$has_show_file" = 00 ] || f="$host_dir/url/LaunchQueue.kt" ;;
        SharePicturesStub.kt) [ "$has_share_pictures" = 0 ] || f="$host_dir/url/SharePictures.kt" ;;
        ListStripStub.kt) [ "$has_list_strip" = 0 ] || f="$host_dir/placement/ListStrip.kt" ;;
        ScrollSnapStub.kt) [ "$has_scroll_snap" = 0 ] || f="$host_dir/scroll/ScrollSnap.kt" ;;
        PopoverAnchorStub.kt) [ "$has_popover_anchor" = 0 ] || f="$host_dir/dialogs/PopoverAnchor.kt" ;;
        DialogBackdropStub.kt) [ "$has_dialog_backdrop" = 0 ] || f="$host_dir/dialogs/DialogBackdrop.kt" ;;
        PopoverStub.kt) [ "$has_popovers" = 0 ] || f="$host_dir/dialogs/Popover.kt" ;;
        LayerPlacesStub.kt) [ "$has_dialogs$has_point_reads" != 11 ] || f="$host_dir/dialogs/LayerPlaces.kt" ;;
        FullSizeSheetsStub.kt) [ "$has_full_size_sheets" = 0 ] || f="$host_dir/dialogs/FullSizeSheets.kt" ;;
        SheetStopsStub.kt) [ "$has_sheet_stops" = 0 ] || f="$host_dir/dialogs/SheetStops.kt" ;;
        NativeSlotsStub.kt) [ "$has_native_slots" = 0 ] || f="$host_dir/slots/NativeSlots.kt" ;;
        RouteSheetsStub.kt) [ "$has_route_sheets" = 0 ] || f="$host_dir/dialogs/RouteSheets.kt" ;;
        SharedElementsStub.kt) [ "$has_shared_elements" = 0 ] || f="$host_dir/motion/SharedElements.kt" ;;
        ExitMotionStub.kt)
            [ "$has_exit_motion" = 0 ] || f="$host_dir/motion/ExitMotion.kt"
            [ "$has_exit_motion$has_shared_elements$has_share_pictures" = 000 ] || set -- "$@" "$host_dir/motion/InView.kt"
            ;;
        RouteZoomStub.kt) [ "$has_route_zoom" = 0 ] || f="$host_dir/motion/RouteZoom.kt" ;;
        PageKeyframesStub.kt) [ "$has_page_keyframes" = 0 ] || f="$host_dir/motion/PageKeyframes.kt" ;;
        SoundsStub.kt) [ "$has_sounds" = 0 ] || { set -- "$@" "$stage/SoundSession.kt" "$host_dir/sounds/SoundOutput.kt"; f="$host_dir/sounds/Sounds.kt"; } ;;
        WidgetValuesStub.kt) [ "$has_widgets" = 0 ] || { set -- "$@" "$nv_stage/widgets/Declared.kt" "$host_dir/widget/WidgetText.kt" "$host_dir/widget/WidgetPainter.kt" "$host_dir/widget/WidgetViews.kt" "$host_dir/widget/WidgetChoices.kt" "$host_dir/widget/WidgetPreviews.kt"; [ "$widget_choices" = 0 ] || set -- "$@" "$host_dir/widget/WidgetConfigure.kt"; [ "$has_images" = 1 ] || set -- "$@" "$host_dir/images/ImageShrink.kt"; f="$host_dir/widget/WidgetValues.kt"; } ;;
        LiveUpdateStub.kt) [ "$has_live_updates" = 0 ] || { set -- "$@" "$nv_stage/src/activities/Declared.kt"; f="$host_dir/activities/LiveUpdate.kt"; } ;;
        AccessSetsStub.kt) [ "$has_access_sets" = 0 ] || f="$host_dir/controls/AccessSets.kt" ;;
        ButtonValueStub.kt) [ "$has_button_value" = 0 ] || f="$host_dir/controls/ButtonValue.kt" ;;
        InterestStub.kt) [ "$has_interest" = 0 ] || f="$host_dir/controls/Interest.kt" ;;
        DescriptionStub.kt) [ "$has_descriptions" = 0 ] || f="$host_dir/controls/Description.kt" ;;
        ElementActionsStub.kt) [ "$has_access_actions" = 0 ] || f="$host_dir/press/ElementActions.kt" ;;
        NodeViewsStub.kt) [ "$has_keyboard$has_frames" = 00 ] || f="$host_dir/order/NodeViews.kt" ;;
        LinkRoleStub.kt) [ "$has_link_role" = 0 ] || f="$host_dir/links/LinkRole.kt" ;;
        ProgressStub.kt) [ "$has_progress" = 0 ] || f="$host_dir/controls/Progress.kt" ;;
        StateWordsStub.kt) [ "$has_two_states" = 0 ] || f="$host_dir/controls/StateWords.kt" ;;
        TogglesStub.kt) [ "$has_toggles" = 0 ] || f="$host_dir/controls/Toggles.kt" ;;
        SliderStub.kt) [ "$has_slider" = 0 ] || f="$host_dir/controls/Slider.kt" ;;
        SpinbuttonStub.kt) [ "$has_own_spinbutton" = 0 ] || f="$host_dir/controls/Spinbutton.kt" ;;
        MaterialBackdropStub.kt) [ "$material_backdrop" = 0 ] || f="$host_dir/glass/MaterialBackdrop.kt" ;;
        BoundShapesStub.kt) [ "$bound_shapes" = 0 ] || f="$host_dir/vectors/BoundShapes.kt" ;;
        BoundDashesStub.kt) [ "$bound_dashes" = 0 ] || f="$host_dir/vectors/BoundDashes.kt" ;;
        VectorLoopsStub.kt) [ "$vector_loops" = 0 ] || f="$host_dir/vectors/VectorLoops.kt" ;;
        ExactPickerHostStub.kt) [ "$has_date_picker" != 1 ] || f="$host_dir/pickers/ExactPickerHost.kt" ;;
        FilePickerStub.kt) [ "$has_file_input" != 1 ] || f="$host_dir/pickers/FilePicker.kt" ;;
        ShowPickerStub.kt) [ "$has_show_picker" != 1 ] || f="$host_dir/pickers/ShowPicker.kt" ;;
        TimePickerStub.kt) [ "$has_time_picker" != 1 ] || f="$host_dir/pickers/TimePicker.kt" ;;
        SelectMenuStub.kt)
            if [ "$has_select" = 1 ]; then
                groups=OptionGroupsStub lines=OptionLinesStub
                [ "$has_option_groups" != 1 ] || groups=OptionGroups
                [ "$has_option_lines" != 1 ] || lines=OptionLines
                set -- "$@" "$host_dir/pickers/$groups.kt" "$host_dir/pickers/$lines.kt"
                f="$host_dir/pickers/SelectMenu.kt"
            fi
            ;;
        WindowRequestsStub.kt) [ "$has_window_requests" = 0 ] || f="$host_dir/power/WindowRequests.kt" ;;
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
    if [ "$base" = OrientationActivityStub.kt ] && [ "$has_orientationlock" = 1 ]; then
        f="$root/android/hybrid/app/src/main/java/exact/android/orientation/OrientationActivity.kt"
    fi
    if [ "$base" = ScreenActivityStub.kt ] && [ -f "$nv_stage/src/natural-orientation" ]; then
        f="$root/android/hybrid/app/src/main/java/exact/android/orientation/ScreenActivity.kt"
    fi
    if [ -n "$drawn" ] && [ "$base" = "ExactWorldHostStub.kt" ]; then
        continue
    fi
    # The host of an app's own surfaces has its own queue.
    if [ "$has_surfaces" = 1 ] && [ "$base" = ExactWorldPostQueue.kt ]; then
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
        "$has_symbols:ExactSymbolStub.kt" \
        "$has_images:ImageStoreStub.kt" \
        "$has_image_events:ImageEventsStub.kt" \
        "$has_image_sizes:ImageSizesStub.kt" \
        "$has_wall_clock:ExactWallClockStub.kt" \
        "$has_vectors:ExactVectorRendererStub.kt" \
        "$has_colour_roles:ExactDynamicPaletteStub.kt" \
        "$has_clipboard:ExactClipboardWriterStub.kt" \
        "$has_hit_slop:geometry/HitSlop.kt" \
        "$has_keyframes:keyframes/Keyframes.kt" \
        "$has_list_transitions:transforms/ListTransitions.kt" \
        "$has_box_lists:transforms/BoxLists.kt" \
        "$has_transforms:transforms/ExactTransforms.kt" \
        "$has_gradients:gradients/ExactGradients.kt" \
        "$has_atoms:atoms/Atoms.kt" \
        "$has_backdrop_blur:backdrop/ExactBackdropBlur.kt" \
        "$field_scheme:fields/FieldScheme.kt" \
        "$field_length:fields/FieldLength.kt" \
        "$has_field_decorations:fields/FieldDecorations.kt" \
        "$has_markdown_field:fields/MarkdownField.kt" \
        "$has_vertical_input:fields/VerticalInput.kt" \
        "$has_set_scheme:scheme/AppScheme.kt" \
        "$has_hrefs:ExactExternalLinkStub.kt" \
        "$rust_queries:sources/RustSources.kt" \
        "$has_ibc:ExactIbexBootStub.kt" \
        "$has_ibex_http:ibex/AppHttp.kt" \
        "$has_event_streams:streams/EventStreams.kt" \
        "$has_collection:collection/Collection.kt" \
        "$has_frames:ExactFrameHostStub.kt" \
        "$has_video:ExactVideoHostStub.kt" \
        "$has_audio:ExactAudioHostStub.kt" \
        "$has_player_events:media/PlayerReports.kt" \
        "$has_frame_counts:timing/FrameCounts.kt" \
        "$has_media_seek:media/MediaSeek.kt" \
        "$has_motion_transaction:motion/MotionTransaction.kt" \
        "$has_audio_level:audio/PlaybackLevel.kt" \
        "$has_video_alpha:video/VideoAlpha.kt" \
        "$has_video_part:video/VideoPart.kt" \
        "$has_video_picture:video/VideoPicture.kt" \
        "$has_video_poster:video/VideoPoster.kt" \
        "$has_video_start:video/VideoStart.kt" \
        "$has_dialogs:ExactDialogHostStub.kt" \
        "$has_routes:ExactPredictiveBackStub.kt" \
        "$has_local_calls:ExactLocalCallsStub.kt" \
        "$has_launch:launch/LaunchingApplication.kt" \
        "$has_native_views:ExactNativeViewHostStub.kt" \
        "$has_delivery:DeliveryStub.kt"
    do
        case $option in
            "1:$base") continue 2 ;;
            1:*/"${base%Stub.kt}.kt") f="$host_dir/${option#1:}" ;;
        esac
    done
    set -- "$@" "$f"
done
if [ "$has_motion_results" = 1 ]; then
    tracks=MotionTracks
    [ "$gestures" = 1 ] || tracks=MotionTracksStub
    set -- "$@" "$host_dir/motion/$tracks.kt"
fi
