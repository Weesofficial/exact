//! Pure wire-format helpers for Linux desktop integration (LLP 1133.025,
//! 2026-12-02): StatusNotifierItem ARGB32 icons, `com.canonical.dbusmenu`
//! snapshot/ID diffing, and `org.freedesktop.Application` D-Bus naming.
//! Compiled on Linux and in macOS unit tests without a D-Bus daemon.

use exact_painted::presenter::top::{StatusMenuAction, StatusMenuEntry};
use std::collections::HashMap;

/// Disabled icon opacity matching `host/windows/src/tray.rs` (`0x5C` / 255).
const DIMMED_ALPHA: u32 = 0x5C;

/// Convert `tiny-skia` premultiplied RGBA pixels into straight-alpha,
/// big-endian (network byte order) ARGB32 bytes for `StatusNotifierItem.IconPixmap`.
pub(crate) fn rgba_to_argb32_be(rgba: &[u8], disabled: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgba.len());
    for px in rgba.as_chunks::<4>().0 {
        let a = u32::from(px[3]);
        if a == 0 {
            out.extend_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        let straight = |c: u8| ((u32::from(c) * 255 + a / 2) / a).min(255) as u8;
        let alpha = if disabled {
            (a * DIMMED_ALPHA + 127) / 255
        } else {
            a
        };
        out.extend_from_slice(&[
            alpha as u8,
            straight(px[0]),
            straight(px[1]),
            straight(px[2]),
        ]);
    }
    out
}

/// Fallback square ARGB32 icon when a status button has no image or its image
/// has not finished decoding yet, so the tray slot is visible on every panel.
pub(crate) fn fallback_icon_argb32(side: u32, dark_panel: bool, disabled: bool) -> Vec<u8> {
    let mut out = vec![0u8; (side * side * 4) as usize];
    let margin = (side / 6).max(2);
    let radius = (side / 5).max(2) as i32;
    let rgb = if dark_panel {
        [242u8, 242, 242]
    } else {
        [36u8, 36, 36]
    };
    let alpha = if disabled { DIMMED_ALPHA as u8 } else { 235 };
    let lo = margin as i32;
    let hi = (side - margin) as i32 - 1;
    let inner_lo = lo + radius;
    let inner_hi = hi - radius;
    for y in 0..side as i32 {
        for x in 0..side as i32 {
            if x < lo || x > hi || y < lo || y > hi {
                continue;
            }
            let cx = x.clamp(inner_lo, inner_hi);
            let cy = y.clamp(inner_lo, inner_hi);
            let dx = x - cx;
            let dy = y - cy;
            if dx * dx + dy * dy <= radius * radius {
                let idx = ((y as u32 * side + x as u32) * 4) as usize;
                out[idx] = alpha;
                out[idx + 1] = rgb[0];
                out[idx + 2] = rgb[1];
                out[idx + 3] = rgb[2];
            }
        }
    }
    out
}

/// Escape literal underscores for `com.canonical.dbusmenu` labels, where `_`
/// marks a mnemonic accelerator in GTK/Qt shells.
pub(crate) fn escape_dbusmenu_label(label: &str) -> String {
    if label.contains('_') {
        label.replace('_', "__")
    } else {
        label.to_owned()
    }
}

/// Derive a valid D-Bus well-known name for `org.freedesktop.Application` from
/// `app.id` (e.g. `dev.exact.regina`).
pub(crate) fn dbus_app_id(app_id: &str) -> String {
    let parts: Vec<&str> = app_id.split('.').filter(|s| !s.is_empty()).collect();
    if parts.len() >= 2 && parts.iter().all(|p| is_valid_bus_element(p)) {
        return parts.join(".");
    }
    let mut sanitized: Vec<String> = parts
        .into_iter()
        .map(sanitize_bus_element)
        .filter(|s| !s.is_empty())
        .collect();
    if sanitized.is_empty() {
        return "dev.exact.app".to_owned();
    }
    if sanitized.len() == 1 {
        let leaf = sanitized.pop().unwrap();
        return format!("dev.exact.{leaf}");
    }
    sanitized.join(".")
}

fn is_valid_bus_element(segment: &str) -> bool {
    let mut chars = segment.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn sanitize_bus_element(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len() + 1);
    for ch in segment.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_digit() || c == '-')
    {
        out.insert(0, '_');
    }
    out
}

/// Convert a D-Bus well-known name into its `org.freedesktop.Application`
/// object path (Desktop Entry Specification: `.` -> `/`, `-` -> `_`).
pub(crate) fn dbus_app_object_path(bus_name: &str) -> String {
    let mut path = String::with_capacity(bus_name.len() + 1);
    path.push('/');
    for ch in bus_name.chars() {
        match ch {
            '.' => path.push('/'),
            '-' => path.push('_'),
            c => path.push(c),
        }
    }
    path
}

/// Stable `org.kde.StatusNotifierItem.Id` for a status button.
pub(crate) fn sni_item_id(app_id: &str, name: Option<&str>, index: usize, total: usize) -> String {
    if total <= 1 {
        return app_id.to_owned();
    }
    match name.filter(|s| !s.is_empty()) {
        Some(name) => format!("{app_id}.{name}"),
        None => format!("{app_id}.status-{index}"),
    }
}

/// Standard SNI service name (`org.kde.StatusNotifierItem-<pid>-<serial>`).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn sni_bus_name(pid: u32, serial: u32) -> String {
    format!("org.kde.StatusNotifierItem-{pid}-{serial}")
}

/// Value of one `com.canonical.dbusmenu` item property.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MenuPropValue {
    Str(String),
    Bool(bool),
    Int(i32),
}

/// One node in the serialized `com.canonical.dbusmenu` layout tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MenuLayoutItem {
    pub(crate) id: i32,
    pub(crate) props: Vec<(&'static str, MenuPropValue)>,
    pub(crate) children: Vec<MenuLayoutItem>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum StableKey {
    Action(StatusMenuAction),
    Separator(i32, usize),
    Header(i32, String, usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NodeKind {
    Root,
    Standard,
    Separator,
    Header,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct MenuNode {
    id: i32,
    kind: NodeKind,
    action: Option<StatusMenuAction>,
    label: String,
    enabled: bool,
    checkable: bool,
    checked: bool,
    children: Vec<MenuNode>,
}

/// Pure `com.canonical.dbusmenu` tree snapshot with stable positive `i32` IDs
/// and monotonic layout revision tracking.
#[derive(Clone, Debug)]
pub(crate) struct DbusMenuSnapshot {
    revision: u32,
    next_id: i32,
    ids: HashMap<StableKey, i32>,
    root: MenuNode,
}

impl Default for DbusMenuSnapshot {
    fn default() -> Self {
        Self {
            revision: 1,
            next_id: 1,
            ids: HashMap::new(),
            root: MenuNode {
                id: 0,
                kind: NodeKind::Root,
                action: None,
                label: String::new(),
                enabled: true,
                checkable: false,
                checked: false,
                children: Vec::new(),
            },
        }
    }
}

impl DbusMenuSnapshot {
    /// Current `com.canonical.dbusmenu` layout revision.
    pub(crate) fn revision(&self) -> u32 {
        self.revision
    }

    /// Replace the snapshot from a fresh `Presenter::status_menu_tree`.
    /// Returns `true` when the layout or any item property changed.
    pub(crate) fn update(&mut self, entries: &[StatusMenuEntry]) -> bool {
        let mut next_ids = HashMap::new();
        let children = self.build_children(0, entries, &mut next_ids);
        let changed = self.root.children != children;
        self.ids = next_ids;
        if changed {
            self.root.children = children;
            self.revision = self.revision.wrapping_add(1).max(1);
        }
        changed
    }

    fn alloc_id(&mut self, key: StableKey, next_ids: &mut HashMap<StableKey, i32>) -> i32 {
        if let Some(&id) = self.ids.get(&key) {
            next_ids.insert(key, id);
            return id;
        }
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1).unwrap_or(1);
        next_ids.insert(key, id);
        id
    }

    fn build_children(
        &mut self,
        parent_id: i32,
        entries: &[StatusMenuEntry],
        next_ids: &mut HashMap<StableKey, i32>,
    ) -> Vec<MenuNode> {
        let mut out = Vec::with_capacity(entries.len());
        let mut sep_ord = 0usize;
        let mut header_ord = 0usize;
        for entry in entries {
            match entry {
                StatusMenuEntry::Separator => {
                    let id = self.alloc_id(StableKey::Separator(parent_id, sep_ord), next_ids);
                    sep_ord += 1;
                    out.push(MenuNode {
                        id,
                        kind: NodeKind::Separator,
                        action: None,
                        label: String::new(),
                        enabled: true,
                        checkable: false,
                        checked: false,
                        children: Vec::new(),
                    });
                }
                StatusMenuEntry::Header(title) => {
                    let id = self.alloc_id(
                        StableKey::Header(parent_id, title.clone(), header_ord),
                        next_ids,
                    );
                    header_ord += 1;
                    out.push(MenuNode {
                        id,
                        kind: NodeKind::Header,
                        action: None,
                        label: escape_dbusmenu_label(title),
                        enabled: false,
                        checkable: false,
                        checked: false,
                        children: Vec::new(),
                    });
                }
                StatusMenuEntry::Item {
                    action,
                    label,
                    enabled,
                    checkable,
                    checked,
                    children,
                } => {
                    let id = self.alloc_id(StableKey::Action(*action), next_ids);
                    let sub = self.build_children(id, children, next_ids);
                    out.push(MenuNode {
                        id,
                        kind: NodeKind::Standard,
                        action: Some(*action),
                        label: escape_dbusmenu_label(label),
                        enabled: *enabled,
                        checkable: *checkable,
                        checked: *checked,
                        children: sub,
                    });
                }
            }
        }
        out
    }

    fn find_in(node: &MenuNode, id: i32) -> Option<&MenuNode> {
        if node.id == id {
            return Some(node);
        }
        for child in &node.children {
            if let Some(found) = Self::find_in(child, id) {
                return Some(found);
            }
        }
        None
    }

    /// Look up the clickable leaf action for a dbusmenu `Event("clicked")` id.
    pub(crate) fn action_for(&self, id: i32) -> Option<StatusMenuAction> {
        let node = Self::find_in(&self.root, id)?;
        (node.kind == NodeKind::Standard && node.enabled && node.children.is_empty())
            .then_some(node.action)
            .flatten()
    }

    /// Return the properties of `id`, filtered by `property_names` (empty means all).
    pub(crate) fn properties_of(
        &self,
        id: i32,
        property_names: &[&str],
    ) -> Option<Vec<(&'static str, MenuPropValue)>> {
        let node = Self::find_in(&self.root, id)?;
        Some(node_properties(node, property_names))
    }

    /// Return a `GetLayout` subtree rooted at `parent_id` respecting `recursion_depth`
    /// (`-1` = unlimited, `0` = node only, `N > 0` = `N` levels of children).
    pub(crate) fn layout(
        &self,
        parent_id: i32,
        recursion_depth: i32,
        property_names: &[&str],
    ) -> Option<(u32, MenuLayoutItem)> {
        let node = Self::find_in(&self.root, parent_id)?;
        Some((
            self.revision,
            build_layout(node, recursion_depth, property_names),
        ))
    }
}

fn build_layout(node: &MenuNode, depth: i32, property_names: &[&str]) -> MenuLayoutItem {
    let children = if depth == 0 {
        Vec::new()
    } else {
        let next_depth = if depth < 0 { -1 } else { depth - 1 };
        node.children
            .iter()
            .map(|c| build_layout(c, next_depth, property_names))
            .collect()
    };
    MenuLayoutItem {
        id: node.id,
        props: node_properties(node, property_names),
        children,
    }
}

fn node_properties(node: &MenuNode, filter: &[&str]) -> Vec<(&'static str, MenuPropValue)> {
    let mut all: Vec<(&'static str, MenuPropValue)> = Vec::new();
    match node.kind {
        NodeKind::Root => {
            if !node.children.is_empty() {
                all.push(("children-display", MenuPropValue::Str("submenu".to_owned())));
            }
        }
        NodeKind::Separator => {
            all.push(("type", MenuPropValue::Str("separator".to_owned())));
            all.push(("visible", MenuPropValue::Bool(true)));
        }
        NodeKind::Header => {
            all.push(("label", MenuPropValue::Str(node.label.clone())));
            all.push(("enabled", MenuPropValue::Bool(false)));
            all.push(("visible", MenuPropValue::Bool(true)));
        }
        NodeKind::Standard => {
            all.push(("label", MenuPropValue::Str(node.label.clone())));
            all.push(("enabled", MenuPropValue::Bool(node.enabled)));
            all.push(("visible", MenuPropValue::Bool(true)));
            if node.checkable {
                all.push(("toggle-type", MenuPropValue::Str("checkmark".to_owned())));
                all.push(("toggle-state", MenuPropValue::Int(i32::from(node.checked))));
            }
            if !node.children.is_empty() {
                all.push(("children-display", MenuPropValue::Str("submenu".to_owned())));
            }
        }
    }
    if filter.is_empty() {
        all
    } else {
        all.into_iter()
            .filter(|(k, _)| filter.contains(k))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgba_to_argb32_be_unpremultiplies_and_orders_network_argb() {
        // Premultiplied 50% alpha pure red: r_pm = 128, g_pm = 0, b_pm = 0, a = 128
        // Transparent pixel: [0, 0, 0, 0]
        // Opaque blue: [0, 64, 255, 255]
        let rgba = [128, 0, 0, 128, 0, 0, 0, 0, 0, 64, 255, 255];
        let argb = rgba_to_argb32_be(&rgba, false);
        assert_eq!(argb, vec![128, 255, 0, 0, 0, 0, 0, 0, 255, 0, 64, 255]);

        let dimmed = rgba_to_argb32_be(&rgba, true);
        assert_eq!(dimmed[0], 46); // (128 * 92 + 127) / 255
        assert_eq!(dimmed[1..4], [255, 0, 0]);
        assert_eq!(dimmed[4..8], [0, 0, 0, 0]);
        assert_eq!(dimmed[8], 92); // (255 * 92 + 127) / 255
        assert_eq!(dimmed[9..12], [0, 64, 255]);
    }

    #[test]
    fn fallback_icon_has_expected_size_and_non_empty_pixels() {
        let bytes = fallback_icon_argb32(22, true, false);
        assert_eq!(bytes.len(), 22 * 22 * 4);
        assert!(bytes
            .as_chunks::<4>()
            .0
            .iter()
            .any(|px| px[0] > 0 && px[1] > 200));
    }

    #[test]
    fn dbus_naming_and_object_paths_follow_freedesktop_spec() {
        assert_eq!(dbus_app_id("dev.exact.regina"), "dev.exact.regina");
        assert_eq!(dbus_app_id("com.example.my-app"), "com.example.my-app");
        assert_eq!(dbus_app_id("caltrain"), "dev.exact.caltrain");
        assert_eq!(dbus_app_id("123app"), "dev.exact._123app");
        // D-Bus bus names have no empty element: no `..`, no leading or trailing `.`.
        for id in ["dev..exact", ".dev.exact", "dev.exact."] {
            assert_eq!(dbus_app_id(id), "dev.exact", "{id}");
        }
        assert_eq!(
            dbus_app_object_path("com.example.my-app"),
            "/com/example/my_app"
        );
        assert_eq!(
            sni_item_id("dev.exact.regina", Some("tray"), 0, 1),
            "dev.exact.regina"
        );
        assert_eq!(
            sni_item_id("dev.exact.regina", Some("tray"), 0, 2),
            "dev.exact.regina.tray"
        );
    }

    #[test]
    fn dbusmenu_snapshot_keeps_stable_ids_escapes_underscores_and_respects_depth() {
        let mut snap = DbusMenuSnapshot::default();
        assert_eq!(snap.revision(), 1);

        let entries = vec![
            StatusMenuEntry::Header("work_sessions".into()),
            StatusMenuEntry::Item {
                action: StatusMenuAction::Node(10, 1),
                label: "open_main".into(),
                enabled: true,
                checkable: true,
                checked: true,
                children: Vec::new(),
            },
            StatusMenuEntry::Item {
                action: StatusMenuAction::Node(20, 1),
                label: "Sessions".into(),
                enabled: true,
                checkable: false,
                checked: false,
                children: vec![StatusMenuEntry::Item {
                    action: StatusMenuAction::Node(21, 1),
                    label: "dev_box".into(),
                    enabled: true,
                    checkable: false,
                    checked: false,
                    children: Vec::new(),
                }],
            },
            StatusMenuEntry::Separator,
            StatusMenuEntry::Item {
                action: StatusMenuAction::Quit,
                label: "Quit".into(),
                enabled: true,
                checkable: false,
                checked: false,
                children: Vec::new(),
            },
        ];

        assert!(snap.update(&entries));
        assert_eq!(snap.revision(), 2);
        // Updating with identical entries does not bump revision.
        assert!(!snap.update(&entries));
        assert_eq!(snap.revision(), 2);

        let (rev, root) = snap.layout(0, -1, &[]).expect("root layout");
        assert_eq!(rev, 2);
        assert_eq!(root.id, 0);
        assert_eq!(root.children.len(), 5);

        // Header is disabled and underscores are doubled.
        assert!(root.children[0]
            .props
            .contains(&("label", MenuPropValue::Str("work__sessions".into()))));
        assert!(root.children[0]
            .props
            .contains(&("enabled", MenuPropValue::Bool(false))));

        // Checkable item has toggle-type + toggle-state.
        let open_id = root.children[1].id;
        assert!(root.children[1]
            .props
            .contains(&("label", MenuPropValue::Str("open__main".into()))));
        assert!(root.children[1]
            .props
            .contains(&("toggle-type", MenuPropValue::Str("checkmark".into()))));
        assert!(root.children[1]
            .props
            .contains(&("toggle-state", MenuPropValue::Int(1))));
        assert_eq!(
            snap.action_for(open_id),
            Some(StatusMenuAction::Node(10, 1))
        );

        // Submenu parent is not directly invokable; its child leaf is.
        let sub_id = root.children[2].id;
        let leaf_id = root.children[2].children[0].id;
        assert!(root.children[2]
            .props
            .contains(&("children-display", MenuPropValue::Str("submenu".into()))));
        assert_eq!(snap.action_for(sub_id), None);
        assert_eq!(
            snap.action_for(leaf_id),
            Some(StatusMenuAction::Node(21, 1))
        );

        // Separator and Quit.
        assert!(root.children[3]
            .props
            .contains(&("type", MenuPropValue::Str("separator".into()))));
        let quit_id = root.children[4].id;
        assert_eq!(snap.action_for(quit_id), Some(StatusMenuAction::Quit));

        // Depth 1 omits grandchildren.
        let (_, shallow) = snap.layout(0, 1, &["label"]).expect("shallow layout");
        assert!(shallow.children[2].children.is_empty());
        assert_eq!(shallow.children[1].props.len(), 1);

        // Single-node property filtering for GetProperty / GetGroupProperties.
        let open_props = snap
            .properties_of(open_id, &["label", "toggle-state"])
            .unwrap();
        assert_eq!(
            open_props,
            vec![
                ("label", MenuPropValue::Str("open__main".into())),
                ("toggle-state", MenuPropValue::Int(1)),
            ]
        );
        assert_eq!(snap.properties_of(9999, &[]), None);

        // Toggle checked state: IDs stay stable, revision bumps.
        let mut updated = entries.clone();
        if let StatusMenuEntry::Item { checked, .. } = &mut updated[1] {
            *checked = false;
        }
        assert!(snap.update(&updated));
        assert_eq!(snap.revision(), 3);
        let (_, after) = snap.layout(0, -1, &[]).unwrap();
        assert_eq!(after.children[1].id, open_id);
        assert_eq!(after.children[4].id, quit_id);
        assert!(after.children[1]
            .props
            .contains(&("toggle-state", MenuPropValue::Int(0))));
    }
}
