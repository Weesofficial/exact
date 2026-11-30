//! A new host under the same presenter (a development reload, an activated
//! update): what belongs to the old tree goes, and what belongs to the
//! window or the session stays.
//!
//! A replacement can keep a view id. Kernel node keys, collection revisions
//! and pending feedback still belong to the tree that produced them.
//! [`Presenter::replaced`] accounts for each field when the host changes.
use super::*;

impl<D: DataSource> Presenter<D> {
    /// The host was replaced; the caller then restores the focus by its
    /// place ([`Presenter::restore_focus`]), which reads the old one.
    pub(crate) fn replaced(&mut self) {
        let Presenter {
            // The tree's, made anew here.
            deferred_collections,
            media,
            last_wheel,
            idle_timer_retry,
            ahead,
            scroll,
            scroll_end,
            wheel_snap,
            snap_layout,
            glides,
            zooms,
            page,
            focus_reveal,
            focus_out,
            type_ahead,
            autofocus_from,
            disabled_blur,
            edited,
            filtering_field,
            fields,
            field_history,
            field_drag,
            drag_in,
            mouse_selection,
            #[cfg(any(target_os = "android", test))]
            reader_selection,
            range_drag,
            ime,
            window_focus,
            controls,
            chosen,
            hovered,
            pointer_held,
            pointer_path,
            pads,
            control_bindings,
            control_contact,
            parked,
            collection,
            contact,
            retained_motion,
            arrange,
            group,
            transform_geometry,
            commands,
            fragment_armed,
            fragment_seen,
            fragment_anchor,
            focus_start,
            field_select_tasks,
            field_change_tasks,
            bars,
            stage,
            // The tree's, made anew by the calls below.
            surfaces: _,
            brush: _,
            ranges: _,
            menu: _,
            menu_row: _,
            menu_scroll: _,
            requests: _,
            top: _,
            alerts: _,
            hatches: _,
            frame_partitions: _,
            hosted: _,
            // The tree's, set by `restore_focus` from the place of the old
            // focus.
            focus: _,
            autofocus_processed: _,
            route_focus: _,
            // Set by the caller: the new host, and what came with it.
            host: _,
            executor: _,
            module: _,
            text: _,
            images: _,
            assets: _,
            painted: _,
            unshown: _,
            launch_share: _,
            activation_failed: _,
            display: _,
            // Counts and the ids they give: never given again.
            hosts: _,
            clock_generation: _,
            ime_epoch: _,
            person_scrolls: _,
            // Replaced by the next frame's paint.
            boxes: _,
            boxes_page: _,
            boxes_serial: _,
            dirty: _,
            picture_dirty: _,
            image_paint_pending: _,
            field_reveal: _,
            last_frame_succeeded: _,
            last_region_frame: _,
            last_region_scale: _,
            // What the shell was told, which the next statement corrects
            // where the new tree differs.
            reader: _,
            colors: _,
            access: _,
            // The window's, the device's and the session's.
            make_text: _,
            start_executor: _,
            live_clock: _,
            presents: _,
            native_timers: _,
            timers_hidden: _,
            timer_observations: _,
            dev: _,
            waiting: _,
            pressed: _,
            touching: _,
            surface_press: _,
            update_checks: _,
            reader_blesses: _,
            blessed: _,
            viewport: _,
            compat: _,
            window_active: _,
            clipboard: _,
            url_opener: _,
            file_viewer: _,
            window_focuser: _,
            window_hider: _,
            window_closer: _,
            portal: _,
            held: _,
            shortcut_keys: _,
            key_text: _,
            pointer: _,
            hover_point: _,
            press_point: _,
            pointer_walking: _,
            pointer_buttons: _,
            scheme: _,
            device: _,
            text_scale: _,
            pointer_kind: _,
            slop: _,
            window: _,
            choice: _,
            #[cfg(any(windows, test))]
                deferred_painter: _,
            fonts_ms: _,
            painter: _,
            refusal_turn: _,
            updates: _,
            agent: _,
            booting: _,
            content_registration: _,
            lifter: _,
            shown,
            plan_drags,
        } = self;
        // Turns still wait for the frame; none of the old tree's do.
        if let Some(waiting) = deferred_collections {
            waiting.clear();
        }
        *last_wheel = None;
        *idle_timer_retry = false;
        *ahead = None;
        scroll.clear();
        *scroll_end = Default::default();
        *media = Default::default();
        // Kept by view id, as unsettled fine wheel gestures and the area a
        // scroller last rested on.
        wheel_snap.clear();
        *snap_layout = Default::default();
        *glides = Default::default();
        *zooms = zoom::Zooms::kept(zooms);
        *page = (0.0, 0.0);
        *focus_reveal = None;
        focus_out.clear();
        *type_ahead = Default::default();
        *autofocus_from = None;
        disabled_blur.clear();
        // An unbound control's own state, a choice or typed text (LLP
        // 1069.001 D4), an edit to commit, a caret: as Apple's reset and
        // the web's rebuilt page have it.
        *edited = None;
        *filtering_field = None;
        fields.clear();
        *field_history = Default::default();
        *field_drag = None;
        drag_in.reset();
        // A new plan's frames are the ones a lift cuts its picture from
        *shown = None;
        *plan_drags = None;
        *mouse_selection = Default::default();
        #[cfg(any(target_os = "android", test))]
        {
            *reader_selection = None;
        }
        *range_drag = None;
        *ime = None;
        *window_focus = None;
        controls.clear();
        chosen.clear();
        hovered.clear();
        *pointer_held = None;
        pointer_path.clear();
        pads.replaced();
        control_bindings.clear();
        *control_contact = None;
        parked.clear();
        *collection = Default::default();
        *contact = None;
        *retained_motion = None;
        *arrange = None;
        *group = None;
        *transform_geometry = Default::default();
        commands.clear();
        // The new runner counts its router's activations from the start.
        *fragment_armed = None;
        *fragment_seen = 0;
        *fragment_anchor = None;
        *focus_start = None;
        field_select_tasks.clear();
        field_change_tasks.clear();
        bars.replaced();
        // Sheets, a crossing and a preview are the old tree's routes.
        *stage = Default::default();
        self.read_ranges();
        self.give_clock();
        self.modules_replaced();
        self.auth_replaced();
        self.opens_replaced();
        self.frame_partitions_asked();
        self.brush.replaced();
        self.brush.canvases.drawings = self.host.canvas_snapshots().clone();
        self.brush.lift = Default::default();
        // A picker's answer or a GPU surface is not the new tree's.
        self.hosted_replaced();
        self.picks_replaced();
        self.close_menu();
        self.surfaces.replaced(&mut self.host);
        self.hatch_reset();
        self.top_replaced();
        self.holds_changed();
        self.back_changed();
        self.hosts += 1;
        self.host.runner_mut().set_console(console_line);
        self.measure();
    }
}
