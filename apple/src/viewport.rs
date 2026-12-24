use super::*;

/// C-ABI mirror of settled outlet-local split column geometry (`LLP 1212.003` D1, `LLP 1245.000` S1).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ColumnRectC {
    pub column: u32,
    pub x_px: u32,
    pub width_px: u32,
    pub visible: bool,
}

#[doc(hidden)]
pub fn host_viewport(width: f32, height: f32, font: f32) -> Viewport {
    Viewport {
        width,
        height,
        font,
    }
}

impl<E: Engine> SessionState<E> {
    /// An idle measurement can still drain a queued input before its callback.
    #[doc(hidden)]
    pub fn report_layout(
        &mut self,
        _: Option<ContentOwnerId>,
        report: impl FnOnce(&mut E) -> Verdict,
    ) -> i32 {
        let error = match self.run_recorded(|loaded| report(&mut loaded.engine)) {
            Ok((Verdict::Idle, false)) => return 0,
            Ok((Verdict::Accepted | Verdict::Idle, _)) => {
                self.record(Ok(()));
                return 1;
            }
            Ok((verdict, _)) => format!(
                "viewport update {verdict:?}; supply finite dimensions and insets and check viewport resources"
            ),
            Err(error) => error,
        };
        self.record(Err(error));
        -1
    }
}

/// The scroll queries borrow the same current publication. Leave the caller's
/// output untouched when the node or the revision has expired.
#[macro_export]
#[doc(hidden)]
macro_rules! apple_scroll_query {
    (@queries $prefix:literal, $session:ty, $export:meta;
        $($name:ident => $query:ident: $output:ty;)+
    ) => {$(
        $crate::apple_scroll_query!(
            cfg_attr($export, export_name = concat!($prefix, stringify!($query))),
            $name, $session, $query, $output
        );
    )+};
    ($attr:meta, $name:ident, $session:ty, $query:ident, $output:ty) => {
        /// # Safety
        /// The session is live and exclusive. A non-null output is writable.
        #[$attr]
        pub unsafe extern "C" fn $name(
            raw: *mut c_void,
            revision: u64,
            node: u32,
            out: *mut $output,
        ) -> bool {
            if raw.is_null() || out.is_null() {
                return false;
            }
            #[cfg(not(exact_apple_canvas))]
            {
                let session = &mut *raw.cast::<$session>();
                let Ok(loaded) = session.engine() else {
                    return false;
                };
                let Some(value) = loaded.engine.$query(revision, node) else {
                    return false;
                };
                out.write(value);
                true
            }
            #[cfg(exact_apple_canvas)]
            {
                let _ = (revision, node);
                false
            }
        }
    };
}

/// # Safety
/// The session is live and exclusive.
#[cfg(exact_native)]
#[cfg_attr(any(not(feature = "captured-archive"), exact_apple_canvas), no_mangle)]
pub unsafe extern "C" fn exact_session_viewport_cover(raw: *mut c_void) -> bool {
    (*raw.cast::<Session>())
        .engine
        .as_ref()
        .is_some_and(|e| e.engine.viewport_cover())
}

#[doc(hidden)]
#[macro_export]
macro_rules! appkit_inset_entry {
    (@reports $prefix:literal, $session:ty;
        $($name:ident => $method:ident($($arg:ident: $ty:ty),+);)+
    ) => {$(
        /// # Safety
        /// The session is live and exclusive. All reports are readable for this call.
        #[cfg(not(exact_apple_canvas))]
        #[export_name = concat!($prefix, stringify!($method))]
        pub unsafe extern "C" fn $name(
            raw: *mut c_void,
            owner: $crate::ContentOwnerId,
            $($arg: *const $ty),+
        ) -> i32 {
            let ($(Some(&$arg)),+) = ($($arg.as_ref()),+) else {
                return -1;
            };
            let s = &mut *raw.cast::<$session>();
            s.report_layout(None, |engine| engine.$method(owner, $($arg),+))
        }
    )+};
    ($prefix:literal, $session:ty) => {
        /// # Safety
        /// The caller owns the live session.
        #[cfg(not(exact_apple_canvas))]
        #[export_name = concat!($prefix, "inspector_column")]
        pub unsafe extern "C" fn exact_session_inspector_column(
            raw: *mut c_void,
        ) -> $crate::ColumnRectC {
            let s = &mut *raw.cast::<$session>();
            let Some(r) = s.engine().ok().and_then(|e| e.engine.inspector_column()) else {
                return Default::default();
            };
            $crate::ColumnRectC {
                column: u32::from(r.column),
                x_px: r.x_px,
                width_px: r.width_px,
                visible: r.visible,
            }
        }

        $crate::appkit_inset_entry!(@reports $prefix, $session;
            exact_session_update_sheet => update_sheet(
                report: $crate::OwnerSample, geometry: exact_engine_api::SheetGeometry
            );
            exact_session_update_column => update_column(
                report: $crate::OwnerSample, geometry: exact_engine_api::SheetGeometry,
                frames: exact_engine_api::WindowFrames
            );
        );

        $crate::appkit_window_entries!(
            $prefix,
            exact_session_resize_with_window_insets,
            exact_session_resize_with_window_insets_and_scheme,
            resize_appkit_window
        );

        unsafe fn resize_appkit_window(
            raw: *mut c_void,
            viewport: Viewport,
            insets: SafeAreaInsets,
            window: exact_engine_api::WindowInsets,
        ) -> i32 {
            let s = &mut *raw.cast::<$session>();
            s.report_layout(None, |engine| engine.resize_with_window_insets(viewport, insets, window))
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! appkit_window_entries {
    ($prefix:literal, $insets:ident, $sample:ident, $submit:ident) => {
        $crate::appkit_window_entries!(
            $prefix, "resize_with_window_insets", $insets, $submit,
            () => None
        );
        $crate::appkit_window_entries!(
            $prefix, "resize_with_window_insets_and_scheme", $sample, $submit,
            (has_scheme, dark) => has_scheme.then_some(dark)
        );
    };
    ($prefix:literal, $suffix:literal, $entry:ident, $submit:ident,
        ($($flag:ident),*) => $scheme:expr) => {
        /// # Safety
        /// The session is live and exclusive. Non-null frames are readable.
        #[export_name = concat!($prefix, $suffix)]
        pub unsafe extern "C" fn $entry(
            raw: *mut c_void,
            width: f32,
            height: f32,
            font: f32,
            insets: SafeAreaInsets,
            has_content: bool,
            content: SafeAreaInsets,
            has_screen: bool,
            screen: SafeAreaInsets,
            frames: *const exact_engine_api::WindowFrames,
            $($flag: bool,)*
        ) -> i32 {
            let window = exact_engine_api::WindowInsets {
                content: has_content.then_some(content),
                screen: has_screen.then_some(screen),
                frames: frames.as_ref().copied(),
                system_dark: $scheme,
            };
            let viewport = $crate::host_viewport(width, height, font);
            $submit(raw, viewport, insets, window)
        }
    };
}

#[cfg(all(exact_host_appkit, not(feature = "captured-archive")))]
appkit_inset_entry!("exact_session_", Session);

#[doc(hidden)]
#[macro_export]
macro_rules! view_geometry_entries {
    ($session:ty, $next:meta, $update:meta) => {
        /// # Safety
        /// The session is exclusive, the cursor initialized and both outputs writable.
        #[$next]
        pub unsafe extern "C" fn exact_session_next_view_geometry(
            raw: *mut c_void,
            cursor: *mut usize,
            out: *mut $crate::ContentOwnerId,
        ) -> u8 {
            let s = &mut *raw.cast::<$session>();
            let Ok(loaded) = s.engine() else {
                return 0;
            };
            let Some((id, fields)) = loaded.engine.next_view_geometry(&mut *cursor) else {
                return 0;
            };
            out.write(id);
            fields
        }

        $crate::viewport_entries!(@update $session, $update,
            exact_session_update_view_geometry(
                revision: u64, id: $crate::ContentOwnerId,
                regions: *const $crate::LayoutRegions, guide: *const SafeAreaInsets
            ) => update_view_geometry(
                revision, id, regions.as_ref().copied().unwrap_or_default(), guide.as_ref().copied()
            )
        );
    };
}

#[cfg(not(exact_apple_canvas))]
view_geometry_entries!(
    Session,
    cfg_attr(not(feature = "captured-archive"), no_mangle),
    cfg_attr(not(feature = "captured-archive"), no_mangle)
);

/// # Safety
/// The caller supplies three writable outputs for one mounted scroll target.
#[doc(hidden)]
pub unsafe fn write_scroll_target(
    (id, mask, sample): (ContentOwnerId, u8, Option<ScrollMeasurement>),
    out: *mut ContentOwnerId,
    fields: *mut u8,
    prior: *mut ScrollMeasurement,
) -> i32 {
    out.write(id);
    fields.write(mask);
    if let Some(value) = sample {
        prior.write(value);
        2
    } else {
        1
    }
}

#[doc(hidden)]
#[macro_export]
macro_rules! scroll_geometry_entries {
    ($session:ty, $next:meta, $update:meta) => {
        /// # Safety
        /// The session is exclusive, cursor is initialized and all outputs are writable.
        #[$next]
        pub unsafe extern "C" fn exact_session_next_scroll_sample(
            raw: *mut c_void,
            cursor: *mut usize,
            out: *mut $crate::ContentOwnerId,
            fields: *mut u8,
            prior: *mut $crate::ScrollMeasurement,
        ) -> i32 {
            let s = &mut *raw.cast::<$session>();
            let Ok(loaded) = s.engine() else {
                return 0;
            };
            let Some(target) = loaded
                .engine
                .next_acknowledged_scroll_geometry(&mut *cursor)
            else {
                return 0;
            };
            $crate::write_scroll_target(target, out, fields, prior)
        }

        $crate::viewport_entries!(@update $session, $update,
            exact_session_update_scroll_geometry(
                revision: u64, id: $crate::ContentOwnerId, sample: *const $crate::ScrollMeasurement
            ) => update_scroll_geometry(revision, id, sample.as_ref().copied())
        );
    };
}

#[cfg(not(exact_apple_canvas))]
scroll_geometry_entries!(
    Session,
    cfg_attr(not(feature = "captured-archive"), no_mangle),
    cfg_attr(not(feature = "captured-archive"), no_mangle)
);

#[repr(C)]
pub struct ReservedRegions {
    rows: *const exact_core_plan::ReservedRegion,
    count: usize,
}

/// # Safety
/// Non-null inputs are readable for the duration of the returned report.
pub unsafe fn native_report<'a>(
    chain: *const crate::NativeBand,
    count: usize,
    regions: *const ReservedRegions,
) -> Option<exact_core_plan::NativeReport<'a>> {
    unsafe fn rows<'a, T>(ptr: *const T, count: usize) -> Option<&'a [T]> {
        if count == 0 {
            Some(&[])
        } else if ptr.is_null() || count > isize::MAX as usize / size_of::<T>() {
            None
        } else {
            Some(core::slice::from_raw_parts(ptr, count))
        }
    }
    Some(exact_core_plan::NativeReport {
        reserved: match regions.as_ref() {
            Some(list) => Some(rows(list.rows, list.count)?),
            None => None,
        },
        ..exact_core_plan::NativeReport::chain(rows(chain, count)?)
    })
}

#[doc(hidden)]
#[macro_export]
macro_rules! document_chain_entry {
    ($session:ty, $export:meta, $native:meta) => {
        /// # Safety
        /// The session is exclusive. The sample and all count entries are readable during the call.
        #[$export]
        pub unsafe extern "C" fn exact_session_resize_placed_chain(
            raw: *mut c_void,
            sample: *const $crate::ViewportSample,
            gap: f32,
            chain: *const $crate::NativeBand,
            count: usize,
        ) -> i32 {
            exact_session_resize_native(raw, sample, gap, chain, count, ::core::ptr::null())
        }

        /// # Safety
        /// The session is exclusive. The sample and all count entries are readable during the call.
        #[$native]
        pub unsafe extern "C" fn exact_session_resize_native(
            raw: *mut c_void,
            sample: *const $crate::ViewportSample,
            gap: f32,
            chain: *const $crate::NativeBand,
            count: usize,
            reserved: *const $crate::ReservedRegions,
        ) -> i32 {
            let s = &mut *raw.cast::<$session>();
            let Some((sample, bands)) = sample.as_ref().and_then(|sample| {
                $crate::native_report(chain, count, reserved).map(|bands| (sample, bands))
            }) else {
                s.record(Err(
                    "supply a viewport sample and its document hierarchy".into()
                ));
                return -1;
            };
            s.report_layout(None, |engine| engine.resize_native(*sample, gap, bands))
        }
    };
}

#[cfg(not(exact_core_no_std))]
#[doc(hidden)]
pub type RouteStop = extern "C" fn(*mut c_void, u32, usize, *const core::ffi::c_char, f64);

/// A reusable host receives the same ordering as a fixed build, once per loaded plan.
#[cfg(not(exact_core_no_std))]
#[doc(hidden)]
pub fn route_stops(plan: &exact_plan::Plan, context: *mut c_void, emit: RouteStop) {
    use exact_schema::detents::{route_order, Detent};
    for (route, row) in plan.routes.iter().enumerate() {
        let words: Vec<_> = plan.sheet_stops(row).map(str::to_owned).collect();
        for (index, stop) in route_order(&words) {
            let (unit, value) = match stop {
                Detent::Medium => (c"medium", 0.),
                Detent::Large => (c"large", 0.),
                Detent::Fit => (c"fit", 0.),
                Detent::Points(v) => (c"pt", v),
                Detent::Percent(v) => (c"pct", v / 100.),
            };
            emit(context, route as u32 + 1, index, unit.as_ptr(), value);
        }
    }
}

#[cfg(not(exact_core_no_std))]
#[doc(hidden)]
pub type SheetSize = extern "C" fn(*mut c_void, u32, bool, f64);

#[cfg(not(exact_core_no_std))]
#[doc(hidden)]
pub type SheetOptions = extern "C" fn(*mut c_void, u32, bool, *const bool, *const bool, usize);

/// The sparse tables preserve absent preferences, including an omitted size.
/// The undimmed limit uses a one-based declaration index, as in selected_detent.
#[cfg(not(exact_core_no_std))]
#[doc(hidden)]
pub fn sheet_preferences(
    plan: &exact_plan::Plan,
    context: *mut c_void,
    size: SheetSize,
    options: SheetOptions,
) {
    for (route, form, width) in plan.sheet_sizes() {
        size(context, route.0 + 1, form, width.unwrap_or_default());
    }
    for row in &plan.route_sheet_options {
        let limit = plan.sheet_stop(&plan.routes[row.route.0 as usize], plan.str(row.undimmed));
        let expands = row.scroll_expands();
        let follows = row.width_follows();
        options(
            context,
            row.route.0 + 1,
            row.edge_attached,
            expands
                .as_ref()
                .map_or(core::ptr::null(), core::ptr::from_ref),
            follows
                .as_ref()
                .map_or(core::ptr::null(), core::ptr::from_ref),
            limit.map_or(0, |index| index + 1),
        );
    }
}

#[doc(hidden)]
#[macro_export]
macro_rules! viewport_entries {
    (@update $session:ty, $export:meta, $name:ident($($arg:ident: $ty:ty),+)
        => $method:ident($($value:expr),+)) => {
        /// # Safety
        /// The session is live and exclusive. Non-null inputs are readable for this call.
        #[$export]
        pub unsafe extern "C" fn $name(raw: *mut c_void, $($arg: $ty),+) -> i32 {
            let s = &mut *raw.cast::<$session>();
            s.report_layout(None, |engine| engine.$method($($value),+))
        }
    };
    ($prefix:literal, $engine:ty) => {
        $crate::view_geometry_entries!(
            $crate::captured_session::Session<$engine>,
            export_name = concat!($prefix, "next_view_geometry"),
            export_name = concat!($prefix, "update_view_geometry")
        );
        $crate::scroll_geometry_entries!(
            $crate::captured_session::Session<$engine>,
            export_name = concat!($prefix, "next_scroll_sample"),
            export_name = concat!($prefix, "update_scroll_geometry")
        );
        #[cfg(exact_host_appkit)]
        $crate::appkit_inset_entry!($prefix, $crate::captured_session::Session<$engine>);

        $crate::viewport_entries!(@shared $prefix, $crate::captured_session::Session<$engine>, all());

        /// # Safety
        /// The session is live and exclusive.
        #[export_name = concat!($prefix, "viewport_cover")]
        pub unsafe extern "C" fn exact_session_viewport_cover(raw: *mut c_void) -> bool {
            (*raw.cast::<$crate::captured_session::Session<$engine>>())
                .engine()
                .is_ok_and(|e| e.engine.viewport_cover())
        }
    };
    (@samples $prefix:literal, $session:ty, $export:meta) => {
        $crate::document_chain_entry!(
            $session,
            cfg_attr($export, export_name = concat!($prefix, "resize_placed_chain")),
            cfg_attr($export, export_name = concat!($prefix, "resize_native"))
        );

        $crate::viewport_entries!(@update $session,
            cfg_attr($export, export_name = concat!($prefix, "resize_with_insets")),
            exact_session_resize_with_insets(width: f32, height: f32, font: f32, insets: SafeAreaInsets)
                => resize_with_insets($crate::host_viewport(width, height, font), insets)
        );

        /// # Safety
        /// The session is live and exclusive. A non-null sample is readable.
        #[cfg_attr($export, export_name = concat!($prefix, "resize_with_sample"))]
        pub unsafe extern "C" fn exact_session_resize_with_sample(
            raw: *mut c_void,
            sample: *const $crate::ViewportSample,
        ) -> i32 {
            exact_session_resize_placed(raw, sample, 0.)
        }

        /// # Safety
        /// The session is live and exclusive. The sample is readable for this call.
        #[cfg_attr($export, export_name = concat!($prefix, "resize_placed"))]
        pub unsafe extern "C" fn exact_session_resize_placed(
            raw: *mut c_void,
            sample: *const $crate::ViewportSample,
            gap: f32,
        ) -> i32 {
            let s = &mut *raw.cast::<$session>();
            let Some(sample) = sample.as_ref() else {
                s.record(Err(
                    "viewport sample pointer must be non-null; pass a valid ExactViewportSample"
                        .into(),
                ));
                return -1;
            };
            s.report_layout(None, |engine| engine.resize_placed(*sample, gap))
        }

        $crate::viewport_entries!(@update $session,
            cfg_attr($export, export_name = concat!($prefix, "keyboard_settled")),
            exact_session_keyboard_settled(height: f32) => keyboard_settled(height)
        );
    };
    (@shared $prefix:literal, $session:ty, $export:meta) => {
        /// # Safety
        /// The caller owns the live session.
        #[cfg(not(exact_apple_canvas))]
        #[cfg_attr($export, export_name = concat!($prefix, "reads_native_hierarchy"))]
        pub unsafe extern "C" fn exact_session_reads_native_hierarchy(raw: *mut c_void, routed: bool) -> bool {
            (*raw.cast::<$session>()).engine().is_ok_and(|e| e.engine.reads_native_hierarchy(routed))
        }

        /// # Safety
        /// The caller owns the live session. Read once while loading its routes.
        #[cfg(all(any(not(exact_core_product), exact_core_dynamic), not(any(exact_core_no_std, exact_apple_canvas))))]
        #[cfg_attr($export, export_name = concat!($prefix, "inset_readers"))]
        pub unsafe extern "C" fn exact_session_inset_readers(raw: *mut c_void) -> $crate::inset_readers::InsetReaders {
            (*raw.cast::<$session>()).engine().map(|e| $crate::inset_readers::inset_readers(e.engine.plan())).unwrap_or_default()
        }

        /// # Safety
        /// The session is exclusive. The callback accepts its context synchronously
        /// and does not call back into the session.
        #[cfg(not(any(exact_core_no_std, exact_apple_canvas)))]
        #[cfg_attr($export, export_name = concat!($prefix, "route_stops"))]
        pub unsafe extern "C" fn exact_session_route_stops(
            raw: *mut c_void,
            context: *mut c_void,
            emit: $crate::RouteStop,
        ) {
            if let Ok(e) = (*raw.cast::<$session>()).engine() {
                $crate::route_stops(e.engine.plan(), context, emit);
            }
        }

        /// # Safety
        /// The session is exclusive. The callbacks borrow the context and preferences
        /// for the duration of each call and cannot reenter the session.
        #[cfg(not(any(exact_core_no_std, exact_apple_canvas)))]
        #[cfg_attr($export, export_name = concat!($prefix, "sheet_preferences"))]
        pub unsafe extern "C" fn exact_session_sheet_preferences(
            raw: *mut c_void,
            context: *mut c_void,
            size: $crate::SheetSize,
            options: $crate::SheetOptions,
        ) {
            if let Ok(e) = (*raw.cast::<$session>()).engine() {
                $crate::sheet_preferences(e.engine.plan(), context, size, options);
            }
        }

        $crate::viewport_entries!(@samples $prefix, $session, $export);

        $crate::apple_scroll_query!(@queries $prefix, $session, $export;
            exact_session_scroll_terms => scroll_terms: $crate::ScrollTerms;
            exact_session_scroll_padding => scroll_padding: SafeAreaInsets;
            exact_session_scroll_clearance => scroll_clearance: $crate::ScrollClearance;
            exact_session_navigation_clearance => navigation_clearance: $crate::NavigationClearance;
        );

        /// # Safety
        /// Copies up to `cap` settled split columns. Returns zero for null pointers.
        /// A non-null session is live and exclusive. A non-null `out` is
        /// writable for `cap` elements (LLP 1245.000 S1).
        #[cfg_attr($export, export_name = concat!($prefix, "column_rects"))]
        pub unsafe extern "C" fn exact_session_column_rects(
            raw: *mut c_void,
            out: *mut $crate::ColumnRectC,
            cap: usize,
        ) -> usize {
            if raw.is_null() || out.is_null() || cap == 0 {
                return 0;
            }
            let s = &mut *raw.cast::<$session>();
            #[cfg(exact_core_no_std)]
            {
                let _ = s;
                0
            }
            #[cfg(not(exact_core_no_std))]
            {
                let Ok(loaded) = s.engine() else {
                    return 0;
                };
                let rects = loaded.engine.column_rects();
                let n = rects.len().min(cap);
                for (i, rect) in rects.into_iter().take(n).enumerate() {
                    *out.add(i) = $crate::ColumnRectC {
                        column: u32::from(rect.column),
                        x_px: rect.x_px,
                        width_px: rect.width_px,
                        visible: rect.visible,
                    };
                }
                n
            }
        }

        /// # Safety
        /// The session is live and exclusive.
        #[cfg_attr($export, export_name = concat!($prefix, "viewport_layout_pass"))]
        pub unsafe extern "C" fn exact_session_viewport_layout_pass(raw: *mut c_void) -> u64 {
            (*raw.cast::<$session>())
                .engine()
                .map_or(0, |e| e.engine.viewport_layout_pass())
        }
    };
}

viewport_entries!(
    @shared "exact_session_", Session,
    any(not(feature = "captured-archive"), exact_apple_canvas)
);
