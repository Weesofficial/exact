use crate::events::Template;
use std::borrow::Cow;

pub(crate) fn choose<'a>(enabled: bool, yes: &'a str, no: &'a str) -> &'a str {
    if enabled {
        yes
    } else {
        no
    }
}

#[path = "alternatives.rs"]
mod alternatives;
pub(crate) use alternatives::select_template;

pub(crate) fn pick<T: Default>(enabled: bool, fragment: T) -> T {
    if enabled {
        fragment
    } else {
        T::default()
    }
}

pub(crate) fn optional(enabled: bool, emit: impl FnOnce() -> String) -> String {
    enabled.then(emit).unwrap_or_default()
}

pub(crate) fn when(enabled: bool) -> impl Fn(&str) -> &str {
    move |body| pick(enabled, body)
}

const AUDIT: bool = option_env!("EXACT_CONTROL_AUDIT").is_some();
pub(crate) const ROW_PLACEMENT: &str =
    "if(node!==cursor)parent.insertBefore(node,cursor);else cursor=cursor.nextElementSibling;";
/// A browser drops focus from a node that is moved. Leave the row that holds focus in
/// place and move the others around it.
pub(crate) const FOCUSED_PLACEMENT: &str =
    "if(node===cursor||!fresh&&node.contains(focus===undefined?focus=document.activeElement:focus))cursor=node.nextElementSibling;else parent.insertBefore(node,cursor);";
pub(crate) const FOCUSED_CURSOR: &str = "let cursor=parent.firstElementChild,focus;";
pub(crate) const PAYLOAD: &str = if AUDIT {
    "e.target./*control*/value"
} else {
    "e.target.value"
};
pub(crate) const CHECKED: &str = if AUDIT {
    "e.target./*control*/checked"
} else {
    "e.target.checked"
};
pub(crate) const NUMBER: &str = if AUDIT {
    "controlNumber(e.target./*control*/value,e.target.step,e.target.min,e.target.max)"
} else {
    "controlNumber(e.target.value,e.target.step,e.target.min,e.target.max)"
};
pub(crate) const CONTROL: &str = if AUDIT {
    "e.target.type==='checkbox'?e.target./*control*/checked:e.target.type==='range'?Number(e.target./*control*/value):e.target./*control*/value"
} else {
    "e.target.type==='checkbox'?e.target.checked:e.target.type==='range'?Number(e.target.value):e.target.value"
};

pub(crate) fn owned(template: &str) -> Cow<'_, str> {
    if !AUDIT {
        return template.into();
    }
    let mut chunks = template.split('.');
    let mut out = chunks.next().unwrap_or_default().to_owned();
    for chunk in chunks {
        let property = chunk
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .next();
        out.push('.');
        out.push_if(
            matches!(property, Some("value" | "checked" | "selectedIndex")),
            "/*control*/",
        );
        out.push_str(chunk);
    }
    out.into()
}

// A plain row needs its input guard and press handler even when no control is managed.
macro_rules! row_hooks {
    ($($(#[$doc:meta])* $field:ident: $ty:ty = $plain:expr,)+) => {
        pub(crate) struct RowHooks {
            $($(#[$doc])* pub(crate) $field: $ty,)+
        }

        impl RowHooks {
            pub(crate) fn plain() -> Self {
                Self {
                    $($field: $plain,)+
                }
            }
        }
    };
}

row_hooks! {
    attrs: String = String::new(),
    artwork: &'static str = "",
    record: String = String::new(),
    binding: String = String::new(),
    rebind: Option<String> = None,
    listeners: String = String::new(),
    retire: String = String::new(),
    retired_events: bool = false,
    root_capture: bool = false,
    modal_keys: bool = false,
    focus_path: bool = false,
    client_shell: bool = false,
    menu_pointer: bool = false,
    /// Delivers the document's early media events, where no log of early presses does.
    early_media: String = String::new(),
    layout_pan: bool = false,
    source_selection: bool = false,
    retain_events: bool = false,
    control_dispatch: Option<bool> = None,
    window_rows: bool = false,
    window_items: bool = false,
    window_reach: bool = false,
    window_measured_reach: (bool, bool) = (false, false),
    window_scroll: bool = false,
    window_margin: (bool, Option<crate::events::reach::EdgeMargin>) = (false, None),
    contained_reach: bool = true,
    row_input: bool = true,
    file_input: bool = false,
    unbound_multi_input: bool = false,
    settle_cancelled_input: bool = false,
    text_input: bool = false,
    /// An admitted document's rows (LLP 1172.011.000 §9); otherwise the reference bodies.
    ordered: bool = false,
    /// A departing field delivers its native change and blur before the route paints.
    route_blur: bool = false,
    /// A removed row retires the managed controls inside it.
    control_drop: bool = false,
    /// Page contains admitted native views that forward events by name into handlers.
    native_views: bool = false,
    after_patch: &'static str = "",
    mount: &'static str = "",
    stable_focus: bool = false,
    press: &'static str = "node._press(e)",
    click: &'static str = "if(row.tag!=='input')",
}

impl RowHooks {
    pub(crate) fn placement(&self) -> &'static str {
        if self.stable_focus {
            FOCUSED_PLACEMENT
        } else {
            ROW_PLACEMENT
        }
    }

    /// What hover retirement runs on each element child it replaces with row text.
    pub(crate) fn drop_child(&self) -> &'static str {
        pick(self.control_drop, "controlDrop(child);")
    }

    pub(crate) fn remove(&self) -> String {
        if self.retire.is_empty() {
            "for(const node of old.values())node.remove();".into()
        } else {
            format!(
                "for(const node of old.values()){{{}node.remove();}}",
                self.retire
            )
        }
    }

    pub(crate) fn runtime(&self, input: &str, click: &str, inert: &str) -> Result<String, String> {
        parts(
            include_str!("../mutation-dom.js"),
            &[
                ("press", self.press),
                ("input", input),
                ("mount", self.mount),
                ("attrs", &self.attrs),
                ("artwork", self.artwork),
                ("record", &self.record),
                (
                    "native-view",
                    pick(
                        self.native_views,
                        "else if(row.nativeView)$modMountView(node,row.nativeView);",
                    ),
                ),
                (
                    "window-children",
                    if self.window_items {
                        // A band can place existing slots without replaying their accepted contents.
                        "else if(row.windowPitch!==undefined)windowRows(node,row);else if(row.windowItem)windowPatchItem(node,row.windowItem);"
                    } else {
                        pick(
                            self.window_rows,
                            "else if(row.windowPitch!==undefined)windowRows(node,row);",
                        )
                    },
                ),
                ("inert", inert),
                ("click", click),
                ("focus", if self.stable_focus { ",focus" } else { "" }),
                ("placement", self.placement()),
                (
                    "selection",
                    pick(
                        self.row_input,
                        "if(fresh&&row.tag==='input'&&node.selectionEnd)node.selectionEnd=0;",
                    ),
                ),
                ("remove", &self.remove()),
                ("after-patch", self.after_patch),
            ],
        )
    }
}

#[cfg(test)]
pub(crate) fn row_runtime() -> String {
    RowHooks::plain()
        .runtime(
            "",
            "if(row.tag!=='input')node.onclick=row.press?node._door:null;",
            "",
        )
        .unwrap()
}

pub(crate) fn parts(
    template: impl Into<String>,
    values: &[(&str, &str)],
) -> Result<String, String> {
    let mut text = template.into();
    for (name, body) in values {
        text.patch(&format!("/*control.{name}*/"), body)?;
    }
    Ok(text)
}
