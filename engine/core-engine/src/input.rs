use super::*;
use exact_core_plan::WINDOWS;
use exact_scene::Snapshot;
#[cfg(exact_native)]
use exact_scene::{NativeDecision, Observed};
pub(crate) mod fields;
mod host_commands;
#[cfg(exact_native)]
mod kinds;
#[cfg(exact_geometry_observers)]
pub(crate) mod observations;
#[cfg(exact_native)]
pub(crate) use kinds::native_kind;

/// Clock batches project each turn immediately but issue window intents together.
#[derive(Default)]
pub(super) struct WindowCommit {
    routed: bool,
    reset: bool,
    opened: Vec<(String, Option<String>, bool)>,
}

impl WindowCommit {
    pub(super) fn append(&mut self, next: Self) {
        self.routed |= next.routed;
        self.reset |= next.reset;
        self.opened.extend(next.opened);
    }
}

#[cfg(not(exact_core_no_std))]
pub(super) fn field_kind(action: &FieldAction) -> EventKind {
    use exact_engine_api::FieldAction::*;
    match action {
        Focus => EventKind::Focus,
        Hover(_) => EventKind::Hover,
        Dialog(input) if input.command.is_none() => EventKind::Cancel,
        Dialog(_) => EventKind::Press,
        Control(ControlEdit::Adjust { commit: false, .. }) => EventKind::Input,
        Change(_) | Control(_) | Choose(_) | Files(_) => EventKind::Change,
        Blur => EventKind::Blur,
        Submit => EventKind::Submit,
    }
}

/// What a secure field's typed value is recorded as.
const MASKED: &str = "•••";

/// Bound the key before decoding it, even in a session without a key receiver.
#[cfg(exact_native)]
fn check_key_bytes(kind: exact_scene::NativeEvent, len: usize) -> Result<(), &'static str> {
    if kind == exact_scene::NativeEvent::Key && len > MAX_NATIVE_KEY_BYTES {
        return Err("key input exceeds 256 UTF-8 bytes; send one keyboard record");
    }
    Ok(())
}

/// Clear a secure field's captured value from the recorded cause and its turn's writes.
#[cfg(exact_native)]
pub(super) fn mask(event: &mut Event, writes: &mut [Write]) {
    match event {
        Event::Text { text, .. } | Event::Paste { text, .. } => text.clear(),
        #[cfg(not(any(exact_core_no_std, exact_core_product)))]
        Event::Key { key, .. } => key.clear(),
        Event::Shown { input, .. } => mask(input, &mut []),
        Event::Observed { record, value } => {
            record.value_offset = 0;
            record.value_count = 0;
            value.clear();
        }
        Event::Native { value, .. } => value.clear(),
        _ => {}
    }
    for write in writes {
        write.value = format!("\"{MASKED}\"");
    }
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
where
    Self: DataPath,
{
    /// The canvas must project even changes that may leave the revision unchanged.
    #[cfg(exact_android_image_events)]
    pub fn image_scene_pending(&self) -> bool {
        #[cfg(exact_dialogs)]
        if self.has_pending_dialog_commands() {
            return true;
        }
        self.session
            .as_ref()
            .is_some_and(|session| self.view.status.has_scene(session.core()))
    }

    pub(super) fn refused_at_posting(&self, event: &Event) -> Option<Verdict> {
        match event {
            Event::MousePress {
                x, y, modifiers, ..
            } if !x.is_finite() || !y.is_finite() || *modifiers > 15 => Some(Verdict::AppRefused),
            Event::Field { .. } => Some(Verdict::AppRefused),
            Event::Shown { input, .. } => self.refused_at_posting(input),
            #[cfg(exact_native)]
            Event::Native {
                kind,
                request,
                value,
                ..
            } => {
                if let Some(v) = self.native_payload(*kind, *request, value, None) {
                    return Some(v);
                }
                if !self.native_receiver(*kind) {
                    return Some(Verdict::WrongSession);
                }
                if *kind == exact_scene::NativeEvent::ReorderDrop
                    && exact_scene::parse_reorder_drop_payload(value).is_none()
                {
                    return Some(Verdict::AppRefused);
                }
                None
            }
            #[cfg(exact_native)]
            Event::Submit { .. } => Some(Verdict::AppRefused),
            _ => None,
        }
    }

    pub(super) fn mounted_node(&self, node: u32) -> Option<(&Session<DATA, SELECT>, SlotId)> {
        let session = self.session.as_ref()?;
        let id = self.view.numbers.resolve(&session.reader(), node)?;
        Some((session, id))
    }

    pub(super) fn shown_node(
        &self,
        node: u32,
        generation: u32,
    ) -> Option<(&Session<DATA, SELECT>, SlotId)> {
        let session = self.session.as_ref()?;
        let id = session.shown_target(&self.view.numbers, node, generation)?;
        Some((session, id))
    }

    pub(super) fn is_secure_slot(
        &self,
        session: &Session<DATA, SELECT>,
        id: SlotId,
        site: exact_core_plan::Site,
    ) -> bool {
        let row = session.reader().get(id);
        let textarea = row.as_ref().is_some_and(|row| {
            row.properties
                .string(StringProperty::SemanticTag)
                .is_some_and(|tag| tag == "textarea")
        }) || (site.declaration != exact_core_plan::lists::VIEW
            && self
                .plan
                .node(exact_plan::NodesId(site.declaration))
                .bindings
                .iter()
                .any(|b_id| {
                    let b = self.plan.binding(b_id);
                    b.kind == exact_plan::BindingKind::Prop
                        && b.id == exact_core_plan::vocab::PropId::SemanticTag as u16
                        && exact_core_plan::literal_value(&self.plan, &b)
                            .is_some_and(|v| v.as_str() == Some("textarea"))
                }));
        if textarea {
            return false;
        }
        let properties = row.as_ref().map(|row| &row.properties);
        carried::control_is(properties, self.view.sites.control(site), "password")
    }

    /// The event types into a password field.
    #[cfg(exact_native)]
    pub(super) fn secure(&self, event: &Event) -> bool {
        use exact_scene::NativeEvent as E;
        let node = match event {
            Event::Text { node, .. } | Event::Paste { node, .. } => *node,
            #[cfg(not(any(exact_core_no_std, exact_core_product)))]
            Event::Key { node, .. } => *node,
            Event::Shown { input, .. } => return self.secure(input),
            Event::Native {
                kind: E::MarkedInput | E::CompositionEnd,
                request,
                ..
            } if *request & 1 != 0 => return true,
            Event::Native {
                target,
                kind:
                    E::Key
                    | E::SelectionChange
                    | E::RangeReplacement
                    | E::Paste
                    | E::MarkedInput
                    | E::CompositionEnd,
                ..
            } => target.node,
            Event::Observed { record, .. }
                if matches!(
                    Observed::of(record.kind),
                    Some(Observed::Value | Observed::Composition)
                ) =>
            {
                if self
                    .shown_node(record.node, record.node_generation)
                    .is_none()
                {
                    return true;
                }
                record.node
            }
            _ => return false,
        };
        self.secure_node(node)
    }

    #[cfg(any(exact_native, exact_engine_development))]
    pub(super) fn secure_node(&self, node: u32) -> bool {
        let Some((session, id)) = self.mounted_node(node) else {
            return false;
        };
        self.view
            .sites
            .site(session.core(), id)
            .is_some_and(|(_, site)| self.is_secure_slot(session, id, site))
    }

    pub(super) fn test_target(&self, name: &str) -> Option<SlotId> {
        let session = self.session.as_ref()?;
        let first = session.target(name)?;
        #[cfg(exact_engine_development)]
        if self.authored_test() && self.visible_mount(first).is_none() {
            // Visits can repeat an ID. Keep a covered match for inspection and
            // explicit refusal when the active surface has no copy.
            let mut active = None;
            session.for_each_test_identifier(|id, key| {
                if active.is_none()
                    && key == name
                    && id != first
                    && self.visible_mount(id).is_some()
                {
                    active = Some(id);
                }
            });
            return active.or(Some(first));
        }
        Some(first)
    }

    /// Each text and input value in the node's subtree, in displayed order. A text node
    /// without a text binding contributes nothing; a password field's value is masked.
    pub(super) fn texts(&self, node: u32) -> Result<Vec<String>, Verdict> {
        let session = self.session.as_ref().ok_or(Verdict::Ended)?;
        let reader = session.reader();
        let root = self.view.numbers.resolve(&reader, node);
        use exact_core::scene_delta::TextQuery;
        reader
            .shown_texts(root, |id| match self.view.sites.site(session.core(), id) {
                Some((Kind::Text, _)) => session.role(id)?.0.then_some(TextQuery::Text),
                Some((Kind::Field, site)) => Some(TextQuery::Field {
                    mask: self.is_secure_slot(session, id, site).then_some(MASKED),
                }),
                Some((Kind::Progress | Kind::Select, _)) => Some(TextQuery::Field { mask: None }),
                #[cfg(any(not(exact_core_product), exact_date_input))]
                Some((Kind::Date | Kind::Time, _)) => Some(TextQuery::Field { mask: None }),
                _ => None,
            })
            .map_err(|_| Verdict::AppRefused)
    }

    pub(super) fn drain(&mut self) {
        while self.run() != Verdict::Idle {}
    }

    #[cfg(exact_native)]
    fn mounted_item<'a>(
        scene: &'a exact_scene::Snapshot,
        t: &Target,
    ) -> Option<&'a exact_scene::Item> {
        let item = scene.item(t.node)?;
        let current = (1..=scene.header.revision).contains(&t.revision);
        (current && item.node.generation == t.generation).then_some(item)
    }

    /// A navigation's target: as a shown input's, but a link need not take input.
    #[cfg(exact_native)]
    pub(super) fn navigable(
        &self,
        target: Target,
        kind: exact_scene::NativeEvent,
    ) -> Option<SlotId> {
        use exact_scene::NativeEvent as E;
        // Finishing an existing drag needs the original mount, even under a modal.
        let finish = match kind {
            E::DragEnd => Some(EventKind::Dragend),
            E::LocalLeave => Some(EventKind::Dragleave),
            _ => None,
        };
        let id = self.displayed(target, |scene, t| {
            let Some(item) = Self::mounted_item(scene, t) else {
                return false;
            };
            let node = &item.node;
            if finish.is_some() {
                return true;
            }
            #[cfg(exact_mac_focus)]
            if self.recorded_blur(target, kind).is_some() {
                return true;
            }
            let field_event = matches!(
                kind,
                E::Focus | E::Blur | E::Key | E::RequestClose | E::MarkedInput | E::CompositionEnd
            ) || cfg!(exact_selection_events)
                && matches!(kind, E::SelectionChange | E::RangeReplacement);
            let chrome = kind == E::Activate
                || kind == E::Navigate && scene.row::<exact_scene::Href>(t.node).is_some()
                || field_event && node.kind == Kind::Field as u32;
            let refused = &self.receiver.refused;
            node.flags & exact_scene::flag::DISABLED == 0
                && (node.kind != Kind::NativeView as u32
                    || refused.binary_search(&target.revision).is_err())
                && (!scene.inert(t.node) || chrome && scene.accepts_target(t))
        })?;
        if let Some(handler) = finish {
            self.session.as_ref()?.handler(id, handler)?;
        }
        Some(id)
    }

    pub(super) fn accepts_shown(&self, target: Target, input: &Event) -> bool {
        #[cfg(all(feature = "form-controls", exact_dynamic_host, not(exact_native)))]
        if let Event::Field { action, .. } = input {
            // Receiving a crossing or a control action need not grant a press.
            use exact_engine_api::{ControlEdit, FieldAction};
            let kind = match action {
                FieldAction::Hover(_) => None,
                FieldAction::Control(ControlEdit::Adjust { .. }) => Some(Kind::Range),
                FieldAction::Dialog(d) if d.command.is_none() => Some(Kind::Box),
                _ => return self.displayed(target, Snapshot::accepts_target).is_some(),
            };
            return self
                .displayed(target, |scene, t| {
                    t.revision <= scene.header.revision
                        && scene.item(t.node).is_some_and(|item| {
                            let node = &item.node;
                            node.generation == t.generation
                                && (kind.is_none() || Kind::of(node.kind) == kind)
                                && node.flags & exact_scene::flag::DISABLED == 0
                                && !scene.inert(t.node)
                        })
                })
                .is_some();
        }
        let _ = input;
        self.displayed(target, Snapshot::accepts_target).is_some()
    }

    pub(super) fn displayed(
        &self,
        target: Target,
        accepts: impl Fn(&Snapshot, &Target) -> bool,
    ) -> Option<SlotId> {
        self.displayed_by(
            target,
            |engine, t| accepts(&engine.view.scene.snapshot(), &t),
            &accepts,
        )
    }

    // Each publisher checks its own revision. The mount and any unpublished
    // route changes belong to the engine.
    pub(super) fn displayed_by(
        &self,
        mut target: Target,
        published: impl FnOnce(&Self, Target) -> bool,
        accepts: impl Fn(&Snapshot, &Target) -> bool,
    ) -> Option<SlotId> {
        let (s, id) = self.shown_node(target.node, target.generation)?;
        if self.view.status.recovering() || !published(self, target) {
            return None;
        }
        if self.view.last.is_some() && self.view.status.offset_only(s.core()) {
            return Some(id);
        }
        if self.view.status.dirty() && self.plan.router.is_some() {
            // A design replacement discards the base and requires a fresh walk.
            if self.view.last.is_some() {
                let base = s.core().scene_base();
                if !self.view.status.routed()
                    && (base.head == base.frozen.unwrap_or(base.acknowledged)
                        || self.pending_preserves_published_input(s, base.head))
                {
                    return Some(id);
                }
                #[cfg(exact_native)]
                return self.with_input_scene(|scene| {
                    target.revision = scene.header.revision;
                    accepts(scene, &target).then_some(id)
                })?;
            }
            let (projection, _) = self.view.project::<EDITS>(&s.style_reader()).ok()?;
            #[cfg(exact_native)]
            {
                let mut producer =
                    Producer::new(self.view.scene.session(), self.view.generation).ok()?;
                producer.walked(projection.tables).ok()?;
                target.revision = producer.snapshot().header.revision;
                return accepts(producer.snapshot(), &target).then_some(id);
            }
            #[cfg(not(exact_native))]
            {
                let mut fresh = Scene::new(self.view.scene.session(), self.view.generation).ok()?;
                fresh.make(None, &projection.tables).ok()?;
                let shown = fresh.snapshot();
                target.revision = shown.header.revision;
                return accepts(&shown, &target).then_some(id);
            }
        }
        Some(id)
    }

    pub(super) fn slot_generation(&self, id: SlotId) -> Option<u32> {
        let reader = self.session.as_ref()?.style_reader();
        let mount = reader.reader().get(id)?.mount_generation;
        Some(if const { SELECT & WINDOWS != 0 } {
            reader.list_generation(id).unwrap_or(mount)
        } else {
            mount
        })
    }

    pub(super) fn edit_kind(&self, id: SlotId) -> Option<EventKind> {
        let session = self.session.as_ref()?;
        [EventKind::Input, EventKind::Change]
            .into_iter()
            .find(|&kind| session.handler(id, kind).is_some())
    }

    #[cfg(any(not(exact_native), not(exact_core_product)))]
    pub(super) fn hostless_input(&self) -> bool {
        !cfg!(exact_native) || self.authored_test()
    }

    pub(super) fn authored_test(&self) -> bool {
        #[cfg(exact_engine_development)]
        if let Some(dev) = &self.inspect.dev {
            return dev.authored;
        }
        false
    }

    pub(super) fn dispatch(&mut self, event: &mut Event, writes: &mut Vec<Write>) -> Verdict {
        let Some(session) = &mut self.session else {
            return if matches!(event, Event::Observed { .. }) {
                Verdict::Dropped
            } else {
                Verdict::Ended
            };
        };
        match event {
            #[cfg(any(not(exact_dynamic_host), exact_native))]
            Event::Field { .. } => Verdict::AppRefused,
            #[cfg(all(exact_dynamic_host, not(exact_native)))]
            Event::Field { node, action } => self.dispatch_field(*node, action, writes),
            Event::KeyboardHeight { points } => self.posted_keyboard(*points, writes),
            #[cfg(exact_engine_development)]
            Event::Pick { node, wire } => self.authored_pick(*node, wire.as_deref(), writes),
            #[cfg(exact_engine_development)]
            Event::Key { node, key } => self.authored_key(*node, key, writes),
            #[cfg(exact_engine_development)]
            Event::Reveal { node } => self.authored_reveal(*node, writes),
            #[cfg(exact_engine_development)]
            Event::Touch(touch) => self.authored_touch(*touch, writes),
            #[cfg(all(not(exact_core_no_std), not(exact_engine_development)))]
            Event::Pick { .. } => Verdict::AppRefused,
            #[cfg(not(any(exact_core_product, exact_core_no_std, exact_engine_development)))]
            Event::Key { .. } | Event::Reveal { .. } | Event::Touch(_) => Verdict::AppRefused,
            Event::Clock { by_ms } => {
                if by_ms.is_none() && self.timing.clock.is_some() {
                    return Verdict::AppRefused;
                }
                let delta = by_ms.unwrap_or(0.);
                let before = session.now();
                if !delta.is_finite() || delta < 0. || session.advance(delta).is_err() {
                    return Verdict::AppRefused;
                }
                // The record names the advance the clock settled, after rounding.
                *by_ms = Some(session.now() - before);
                Verdict::Accepted
            }
            Event::Press { node }
            | Event::MousePress { node, .. }
            | Event::Text { node, .. }
            | Event::Enter { node }
            | Event::Paste { node, .. }
            | Event::ContextMenu { node } => {
                let session = self.session.as_ref().expect("mounted target");
                let reader = session.reader();
                let Some(id) = self.view.numbers.resolve(&reader, *node) else {
                    return Verdict::CommitRefused;
                };
                if self.view.slot_inert(&reader, id) || self.view.slot_disabled(&reader, id) {
                    return Verdict::Dropped;
                }
                let paste = matches!(event, Event::Paste { .. });
                let (kind, payload) = if let Event::Text { text, .. } | Event::Paste { text, .. } =
                    event
                {
                    let Some(row) = reader.get(id) else {
                        return Verdict::Dropped;
                    };
                    let props = &row.properties;
                    let site = self.view.sites.site(session.core(), id);
                    let kind = self.edit_kind(id).unwrap_or(EventKind::Input);
                    #[cfg(exact_engine_development)]
                    let kind = {
                        if matches!(site, Some((Kind::Field, _))) && self.authored_test() {
                            return self.authored_text(id, kind, props, text, paste, writes);
                        }
                        self.authored_kind(id, kind)
                    };
                    if self.locked_field(id) {
                        return Verdict::Dropped;
                    }
                    if paste {
                        return Verdict::AppRefused;
                    }
                    #[cfg(any(not(exact_core_product), exact_date_input))]
                    if let Some((k @ (Kind::Date | Kind::Time), _)) = site {
                        return self.dispatch_date_or_time_text(id, k, text, writes);
                    }
                    let control = site.and_then(|(_, site)| self.view.sites.control(site));
                    let value = if carried::control_is(Some(props), control, "range") {
                        match text.trim().parse::<f64>() {
                            Ok(n) if n.is_finite() => Value::Number(n),
                            _ => return Verdict::CommitRefused,
                        }
                    } else {
                        Value::str(text)
                    };
                    (kind, Some(value))
                } else {
                    #[cfg(exact_engine_development)]
                    let session = match self.authored_activation(id, event, writes) {
                        Some(verdict) => return verdict,
                        None => self.session.as_ref().expect("mounted target"),
                    };
                    if !matches!(event, Event::Press { .. } | Event::MousePress { .. }) {
                        return Verdict::AppRefused;
                    }
                    if session.handler(id, EventKind::Press).is_none() {
                        let href_and_target = session.reader().get(id).and_then(|row| {
                            let target = carried::target_prop(&row.properties).unwrap_or_default();
                            let href = row.properties.owned(StringProperty::Href).ok().flatten()?;
                            Some((href, target))
                        });
                        let empty_link =
                            matches!(&href_and_target, Some((href, _)) if href.is_empty());
                        if let Some((href, link_target)) = href_and_target.filter(|_| !empty_link) {
                            if let Some(verdict) = self.open_link_target(&href, &link_target) {
                                return verdict;
                            }
                            // A target that opens no window here navigates in place.
                            if href.starts_with('/') && !href.starts_with("//") {
                                return self.navigate_link(id, &href, None, writes);
                            }
                        }
                        #[cfg(all(exact_native, exact_invokers, not(exact_core_no_std)))]
                        if !self.authored_test() && self.idle_invoker(id).is_some() {
                            return Verdict::Accepted;
                        }
                        #[cfg(not(exact_core_no_std))]
                        if SELECT & exact_core_plan::CARRIED != 0 {
                            let session = self.session.as_mut().expect("mounted target");
                            if let Some((cmd, id)) = carried::dialog_command_of(session, id) {
                                return carried::run_dialog_command_button(session, &cmd, &id);
                            }
                        }
                        #[cfg(not(exact_core_product))]
                        if let Some(verdict) = self.dispatch_toggle_press(id, writes) {
                            return verdict;
                        }
                        // Hosts report a refused turn as an error and ignore a dropped press.
                        if empty_link {
                            return Verdict::Dropped;
                        }
                    }
                    if let Event::MousePress {
                        x, y, modifiers, ..
                    } = *event
                    {
                        let sample = self.prepare_input();
                        let session = self.session.as_mut().expect("mounted target");
                        let result = session.dispatch_press_at(id, sample, &|| {
                            exact_core_plan::mouse_record(modifiers, x.into(), y.into(), 1.)
                        });
                        return self.finish_input(id, EventKind::Press, result, writes);
                    }
                    (EventKind::Press, None)
                };
                #[cfg(exact_selection_events)]
                if matches!(event, Event::Text { .. }) {
                    self.session.as_mut().unwrap().forget_selection_frame();
                }
                self.deliver_action(id, kind, payload, writes)
            }
            Event::Back if self.plan.router.is_none() => Verdict::Accepted,
            #[cfg(all(exact_native, exact_host_appkit))]
            Event::Back if self.view.sites.history_policy && self.back_withheld() => {
                Verdict::Dropped
            }
            #[cfg(all(not(exact_core_no_std), any(exact_native, not(exact_core_product))))]
            Event::Back if back_guard::enabled(self.view.sites.back_guards, &self.plan) => {
                self.dispatch_back_guard(writes)
            }
            Event::Back => self.back(writes),
            Event::DismissModal { .. } if self.plan.router.is_none() => Verdict::Accepted,
            Event::DismissModal { modal_root_visit } => {
                self.dismiss_modal_writes(*modal_root_visit, writes)
            }
            Event::Scroll {
                node,
                motion,
                position,
            } => {
                let result = self.scroll_event(*node, *motion, writes);
                *position = result.ok().flatten();
                result.map_or_else(|v| v, |_| Verdict::Accepted)
            }
            Event::Shown { .. } => Verdict::Dropped,
            Event::Observed { record, .. } if record.session != self.view.scene.session() => {
                Verdict::WrongSession
            }
            Event::Observed { record, .. } if record.generation != self.view.generation => {
                Verdict::StaleGeneration
            }
            Event::Observed { record, value } => self.observed(*record, value, writes),
            #[cfg(exact_native)]
            Event::Native {
                target,
                kind,
                request,
                value,
            } => self.dispatch_native(*target, *kind, *request, value, writes),
            #[cfg(exact_native)]
            Event::Submit { target } => self.submit_field(*target, writes),
        }
    }

    #[cfg(exact_native)]
    fn dispatch_native(
        &mut self,
        target: Target,
        kind: exact_scene::NativeEvent,
        request: u64,
        value: &mut String,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        use exact_scene::NativeEvent;
        let session = self.session.as_ref().expect("mounted target");
        if !self.native_receiver(kind) {
            return Verdict::AppRefused;
        }
        let Some(event_kind) = native_kind(kind) else {
            return self.dispatch_native_size(target, request, value);
        };
        let listener = || {
            self.live_native_slot(target, true)
                .filter(|&id| session.handler(id, event_kind).is_some())
        };
        match kind {
            NativeEvent::Navigate => {
                let Some(id) = self.live_native_slot(target, true) else {
                    return Verdict::Dropped;
                };
                #[cfg(exact_reader_links)]
                if matches!(
                    self.view.sites.site(session.core(), id),
                    Some((Kind::WebView, _))
                ) {
                    let scene = self.view.scene.snapshot();
                    let Some((_, source)) = scene.row::<exact_scene::WebViewSource>(target.node)
                    else {
                        return Verdict::Dropped;
                    };
                    if session.handler(id, event_kind).is_none()
                        || !self.webview_source_matches(scene.header.session, target, source)
                    {
                        return Verdict::Dropped;
                    }
                    // The sandbox already cancelled this request. Spend only this action's veto.
                    let prior = self.session.as_mut().unwrap().drain_commands();
                    let record = kinds::reader_link(request, value);
                    let result = self.deliver_action(id, event_kind, Some(record), writes);
                    let session = self.session.as_mut().unwrap();
                    session.drain_named_commands("preventDefault");
                    session.restore_commands(prior);
                    return result;
                }
                let reader = session.reader();
                let link_target = reader
                    .get(id)
                    .and_then(|row| carried::target_prop(&row.properties));
                let verdict = self.navigate_link(id, value, link_target.as_deref(), writes);
                if verdict == Verdict::Accepted {
                    self.view.native_decision =
                        NativeDecision::new(request, target.node, target.generation, 0);
                }
                verdict
            }
            NativeEvent::Activate
            | NativeEvent::Close
            | NativeEvent::Toggle
            | NativeEvent::RequestClose => {
                self.dispatch_native_dialog(target, event_kind, request, value, writes)
            }
            NativeEvent::Focus | NativeEvent::Blur => {
                let check = kind == NativeEvent::Focus;
                let id = self.live_native_slot(target, check);
                #[cfg(exact_mac_focus)]
                let id = id.or_else(|| self.recorded_blur(target, kind));
                let Some(id) = id else {
                    return Verdict::Dropped;
                };
                #[cfg(exact_selection_events)]
                self.session.as_mut().unwrap().forget_selection_frame();
                #[cfg(exact_mac_focus)]
                if self.view.sites.focus_bubbles {
                    if let Err(verdict) = self.observe_focus(id, check) {
                        return verdict;
                    }
                }
                self.dispatch_focus(id, check, writes, Verdict::Accepted)
            }
            NativeEvent::LocalDrop
            | NativeEvent::LocalDropPreviewed
            | NativeEvent::LocalEnter
            | NativeEvent::LocalOver
            | NativeEvent::LocalLeave => {
                if request != 0 {
                    return Verdict::AppRefused;
                }
                let delivery = |event| {
                    let id = if event == EventKind::Dragleave {
                        session.shown_target(&self.view.numbers, target.node, target.generation)?
                    } else {
                        self.live_native_slot(target, true)?
                    };
                    session.handler(id, event)?;
                    let reader = session.reader();
                    let row = reader.get(id)?;
                    let payload = crate::native::local_drop(&row.properties, value, event)?;
                    Some((id, event, payload))
                };
                // A queued edit can disable the target or add the same member.
                // Only a receiver with an open preview still needs its leave.
                let Some((id, event, payload)) = delivery(event_kind).or_else(|| {
                    if kind == NativeEvent::LocalDropPreviewed {
                        delivery(EventKind::Dragleave)
                    } else {
                        None
                    }
                }) else {
                    return Verdict::Dropped;
                };
                self.deliver_action(id, event, Some(payload), writes)
            }
            NativeEvent::DragStart | NativeEvent::DragEnd => {
                if request != 0 || !value.is_empty() {
                    return Verdict::AppRefused;
                }
                let slot = if kind == NativeEvent::DragStart {
                    self.live_native_slot(target, true)
                } else {
                    session.shown_target(&self.view.numbers, target.node, target.generation)
                };
                let Some(id) = slot.filter(|&id| session.handler(id, event_kind).is_some()) else {
                    return Verdict::Dropped;
                };
                self.deliver_action(id, event_kind, None, writes)
            }
            NativeEvent::Load
            | NativeEvent::ImageError
            | NativeEvent::Message
            | NativeEvent::Submit => {
                let Some(id) = self.live_native_slot(target, true) else {
                    return Verdict::Dropped;
                };
                // Field Return goes through submit_field. A native view
                // supplies its own Submit. Only images can signal an image error.
                let (node, image) = match self.view.sites.site(session.core(), id) {
                    Some((k, n)) => (Some(k), n.node_type == NodeType::Image as u8),
                    None => (None, false),
                };
                // An earlier timer can change the source or close a dialog in this turn.
                #[cfg(exact_android_image_events)]
                if image
                    && matches!(kind, NativeEvent::Load | NativeEvent::ImageError)
                    && self.image_scene_pending()
                {
                    return Verdict::Dropped;
                }
                if (kind == NativeEvent::ImageError && !image)
                    || node == Some(Kind::Field)
                    || (kind == NativeEvent::Submit && node != Some(Kind::NativeView))
                {
                    return Verdict::Dropped;
                }
                if session.handler(id, event_kind).is_none() {
                    return Verdict::Accepted;
                }
                let payload = match event_kind {
                    EventKind::Message => Some(Value::str(value)),
                    EventKind::Error => Some(Value::str("error")),
                    _ => None,
                };
                self.deliver_action(id, event_kind, payload, writes)
            }
            #[cfg(exact_selection_events)]
            NativeEvent::SelectionChange | NativeEvent::RangeReplacement => {
                self.dispatch_selection(target, event_kind, request, value, writes)
            }
            #[cfg(exact_geometry_observers)]
            NativeEvent::Resize | NativeEvent::Intersect => {
                self.observe(target, event_kind, request, value, writes)
            }
            NativeEvent::Refresh | NativeEvent::ScrollDragStart => {
                self.dispatch_scroll_action(target, event_kind, request, value, writes)
            }
            #[cfg(any(not(exact_core_product), exact_composition))]
            NativeEvent::MarkedInput | NativeEvent::CompositionEnd => {
                let Some(id) = listener() else {
                    return Verdict::Dropped;
                };
                if !matches!(
                    self.view.sites.site(session.core(), id),
                    Some((Kind::Field, _))
                ) {
                    return Verdict::Dropped;
                }
                if event_kind == EventKind::Compositionend {
                    return self.composition_end(id, request, value, writes);
                }
                if self.locked_field(id) {
                    return Verdict::Dropped;
                }
                #[cfg(exact_selection_events)]
                self.session.as_mut().unwrap().forget_selection_frame();
                let sample = self.prepare_input();
                let result =
                    self.session
                        .as_mut()
                        .unwrap()
                        .dispatch_marked(id, Value::str(value), sample);
                self.finish_input(id, event_kind, result, writes)
            }
            #[cfg(any(not(exact_core_product), exact_file_cancel))]
            NativeEvent::FileCancel => {
                if request != 0 || !value.is_empty() {
                    return Verdict::AppRefused;
                }
                let Some(id) = self.live_native_slot(target, true) else {
                    return Verdict::Dropped;
                };
                if !matches!(
                    self.view.sites.site(session.core(), id),
                    Some((Kind::File, _))
                ) {
                    return Verdict::Dropped;
                }
                self.cancel_file_pick(id, writes)
            }
            NativeEvent::Contextmenu | NativeEvent::ControlInput | NativeEvent::ControlChange => {
                let Some(id) = self.live_native_slot(target, true) else {
                    return Verdict::Dropped;
                };
                if session.handler(id, event_kind).is_none() {
                    return Verdict::Accepted;
                }
                if kind == NativeEvent::Contextmenu {
                    return self.deliver_action(id, event_kind, None, writes);
                }
                let Some((payload, input_record)) = self.control_value(id, value) else {
                    return Verdict::CommitRefused;
                };
                self.deliver_action_args(id, event_kind, &[payload, input_record], writes)
            }
            #[cfg(exact_host_appkit)]
            NativeEvent::HistorySwipe => self.history_swipe(target, request, value, writes),
            #[cfg(exact_mac_paste)]
            NativeEvent::Paste => {
                let Some(record) = controls::clipboard_event(value).filter(|_| request == 0) else {
                    return Verdict::AppRefused;
                };
                match listener() {
                    Some(id) => self.deliver_action(id, event_kind, Some(record), writes),
                    None => Verdict::Dropped,
                }
            }
            NativeEvent::Key => {
                let Some(id) = self.live_native_slot(target, true) else {
                    return Verdict::Dropped;
                };
                let Some(event) = crate::carried::parse_keyboard_event(value) else {
                    return Verdict::AppRefused;
                };
                value.clear();
                #[cfg(any(exact_host_appkit, exact_key_routes))]
                if self.view.sites.key_capture || !self.view.sites.bubbling_keys.is_empty() {
                    return self.dispatch_routed_key(target, id, event, writes);
                }
                self.deliver_key(id, EventKind::Key, event, writes)
            }
            NativeEvent::HoverEnter | NativeEvent::HoverLeave => {
                let Some(id) = listener() else {
                    return Verdict::Dropped;
                };
                let entered = kind == NativeEvent::HoverEnter;
                self.deliver_action(id, event_kind, Some(Value::Bool(entered)), writes)
            }
            NativeEvent::ReorderDrop => self.dispatch_native_reorder_drop(target, value, writes),
            // Only the gesture parser admits the remaining native records.
            _ => self.dispatch_gesture(target, kind, event_kind, value, writes),
        }
    }

    pub(super) fn sample_turn_clock(&mut self) -> Option<f64> {
        #[cfg(not(exact_core_no_std))]
        if let Some(sample) = self.timing.arm.turn_sample {
            return Some(sample);
        }
        self.timing.clock.as_mut().map(|clock| clock())
    }

    #[cfg(any(exact_native, exact_engine_development))]
    pub(super) fn deliver_key(
        &mut self,
        id: SlotId,
        kind: EventKind,
        (key, record): (String, Value),
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let Some(handler) = self.session.as_ref().and_then(|s| s.handler_row(id, kind)) else {
            return Verdict::Dropped;
        };
        let mut params = self
            .plan
            .action(handler.action)
            .params
            .iter()
            .skip(handler.args.len as usize);
        let mut record_arg = || {
            params.next().is_some_and(|p| {
                self.plan.type_(self.plan.param(p).ty).kind == exact_plan::TypeKind::Record
            })
        };
        if record_arg() {
            self.deliver_action(id, kind, Some(record), writes)
        } else if record_arg() {
            self.deliver_action_args(id, kind, &[Value::str(&key), record], writes)
        } else {
            self.deliver_action(id, kind, Some(Value::str(&key)), writes)
        }
    }

    pub(super) fn deliver_action_args(
        &mut self,
        id: SlotId,
        kind: EventKind,
        extra_args: &[Value],
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let sample = self.prepare_input();
        let session = self.session.as_mut().expect("mounted target");
        let result = session.dispatch_at_args(id, kind, extra_args, sample);
        self.finish_input(id, kind, result, writes)
    }

    #[cfg(exact_native)]
    fn dispatch_native_dialog(
        &mut self,
        target: Target,
        event: EventKind,
        request: u64,
        value: &str,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let Some(id) = self.live_native_slot(target, event == EventKind::Press) else {
            return Verdict::Dropped;
        };
        #[cfg(all(exact_canvas_pans, exact_dialogs, not(exact_core_no_std)))]
        if event == EventKind::Cancel
            && self.view.dialogs.live_request == Some(request)
            && !self.begin_pan_request(false)
        {
            return Verdict::Dropped;
        }
        #[cfg(all(exact_canvas_pans, exact_dialogs, not(exact_core_no_std)))]
        if event == EventKind::Cancel && self.view.dialogs.live_request == Some(request) {
            self.view.dialogs.live_request = None;
            if !self
                .with_input_scene(|scene| {
                    scene
                        .row::<exact_scene::Dialog>(target.node)
                        .is_some_and(|(row, _)| row.commanded != 0 && row.closedby != 0)
                })
                .unwrap_or(false)
            {
                return Verdict::Dropped;
            }
        }
        let session = self.session.as_mut().expect("displayed document");
        let has = session.handler(id, event).is_some();
        let (payload, prior_commands, dialog_cmds_before) = match event {
            EventKind::Press
                if cfg!(any(exact_host_appkit, exact_press_detail)) && !value.is_empty() =>
            {
                let Some(record) = gesture_commit::mouse(value) else {
                    return Verdict::AppRefused;
                };
                // The host applies a published invocation. Links and other defaults still need Press.
                if cfg!(exact_press_detail) && !has {
                    let scene = self.view.scene.snapshot();
                    if scene.row::<exact_scene::Invocation>(target.node).is_none() {
                        return self.dispatch(&mut Event::Press { node: target.node }, writes);
                    }
                }
                (Some(record), None, 0)
            }
            EventKind::Press | EventKind::Close => (None, None, 0),
            EventKind::Toggle => {
                let Some((a @ ("open" | "closed"), b @ ("open" | "closed"))) =
                    value.split_once(',')
                else {
                    return Verdict::AppRefused;
                };
                let record = Value::record(vec![Value::str(a), Value::str(b)]);
                (Some(record), None, 0)
            }
            EventKind::Cancel => {
                let prior = session.drain_commands();
                #[cfg(not(exact_core_no_std))]
                let before = self.pending_dialog_command_count();
                #[cfg(exact_core_no_std)]
                let before = 0;
                (None, Some(prior), before)
            }
            _ => return Verdict::Dropped,
        };
        #[cfg(exact_mac_text_export)]
        if event == EventKind::Press && request != 0 {
            // An ordinary button without a handler may invoke a dialog or follow a link.
            if !has {
                return if payload.is_none() {
                    self.dispatch(&mut Event::Press { node: target.node }, writes)
                } else {
                    Verdict::Accepted
                };
            }
            // Only this commit can spend the foreground press. Discard older, unactivated saves.
            self.collect_host_commands(None);
            self.window.export_activation = request as u32;
            let verdict = self.deliver_action(id, event, payload, writes);
            self.window.export_activation = 0;
            return verdict;
        }
        let verdict = if has {
            self.deliver_action(id, event, payload, writes)
        } else {
            Verdict::Accepted
        };
        if event == EventKind::Toggle {
            return verdict;
        }
        let allowed = prior_commands.is_some_and(|mut prior| {
            #[cfg(not(exact_core_no_std))]
            let mut allowed = self.pending_dialog_command_count() == dialog_cmds_before;
            #[cfg(exact_core_no_std)]
            let mut allowed = true;
            let session = self.session.as_mut().expect("displayed document");
            for c in session.drain_commands() {
                match c.0.as_str() {
                    "haptic" => prior.push(c),
                    _ => allowed = false,
                }
            }
            if !prior.is_empty() {
                session.restore_commands(prior);
            }
            allowed
        });
        if verdict == Verdict::Accepted {
            let (node, generation) = (target.node, target.generation);
            self.view.native_decision =
                NativeDecision::new(request, node, generation, u32::from(allowed));
        }
        verdict
    }

    pub(super) fn deliver_action(
        &mut self,
        id: SlotId,
        kind: EventKind,
        payload: Option<Value>,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let sample = self.prepare_input();
        let session = self.session.as_mut().expect("mounted target");
        let result = session.dispatch_at(id, kind, payload, sample);
        self.finish_input(id, kind, result, writes)
    }

    pub(super) fn prepare_input(&mut self) -> Option<f64> {
        #[cfg(not(exact_core_no_std))]
        self.sync_geometry_frames();
        self.sample_turn_clock()
    }

    fn finish_input(
        &mut self,
        id: SlotId,
        kind: EventKind,
        result: Result<Vec<SlotsId>, exact_core_plan::ActionError>,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let session = self.session.as_mut().expect("mounted target");
        let changed = match result {
            Ok(changed) => changed,
            Err(error) => {
                self.log.refused.push((
                    self.log.next_index(),
                    refusal::Reason::Action(ActionRefusal::new(
                        session.handler(id, kind),
                        error,
                        false,
                    )),
                ));
                return Verdict::CommitRefused;
            }
        };
        let offset_only =
            kind == EventKind::Scroll && changed.is_empty() && session.commands().is_empty();
        self.append_writes(&changed, writes);
        let windows = self.project_changes(&changed, offset_only);
        #[cfg(not(exact_core_no_std))]
        self.collect_host_commands(Some(id));
        self.apply_changes(windows);
        #[cfg(all(exact_native, exact_invokers, not(exact_core_no_std)))]
        if kind == EventKind::Press && self.view.dialogs.selected && !changed.is_empty() {
            if let Some(button) = self.idle_invoker(id) {
                self.view.dialogs.openers.push(button);
            }
        }
        Verdict::Accepted
    }

    pub(super) fn project_changes(&mut self, slots: &[SlotsId], offset_only: bool) -> WindowCommit {
        self.project_window(self.router_changed(slots), offset_only)
    }

    pub(super) fn router_changed(&self, slots: &[SlotsId]) -> bool {
        ROUTES && self.plan.router.is_some_and(|id| slots.contains(&id))
    }

    pub(super) fn project_window(&mut self, routed: bool, offset_only: bool) -> WindowCommit {
        if routed {
            self.reproject(self.window.split_geometry());
        }
        let session = self.session.as_mut().expect("committed session");
        #[cfg(feature = "display-list-seek")]
        let display = self.window.display_list_seek;
        #[cfg(not(feature = "display-list-seek"))]
        let display = false;
        if const { SELECT & WINDOWS != 0 && !Self::HOST_REVEALS }
            && !display
            && !session.hostless_lists()
        {
            for (_, args) in
                session.drain_command_overloads(|name, n| name == "scrollIntoView" && n == 7)
            {
                if let [id, key, _, _, _, _, _] = args.as_slice() {
                    let Some(list_id) = id.as_str() else { continue };
                    self.view.forget_frames();
                    let _ = session.seek_window_by_id(list_id, key);
                }
            }
        }
        let commands = session.drain_named_commands("openWindow");
        let mut opened = Vec::new();
        for args in commands {
            if let Some(url) = args.first().and_then(Value::as_str) {
                let reuse_override = args.get(1).and_then(Value::as_bool);
                let (target_id, reuse) =
                    Self::window_target(session, &self.window, url, reuse_override)
                        .unwrap_or((None, reuse_override.unwrap_or(false)));
                opened.push((url.to_owned(), target_id, reuse));
            }
        }
        if offset_only {
            self.view.status.scrolled(session.core());
        } else {
            self.view.status.changed(routed);
        }
        WindowCommit {
            routed,
            reset: session.take_did_reset() && self.record_reset(),
            opened,
        }
    }

    fn collect_surface_messages(&mut self) {
        let Some(session) = self
            .session
            .as_mut()
            .filter(|session| !session.commands().is_empty())
        else {
            return;
        };
        for (_, args) in
            session.drain_command_overloads(|name, arity| name == "postMessage" && arity == 2)
        {
            if let (Some(text), Some(target)) = (args[0].as_str(), args[1].as_str()) {
                self.window.surface_messages.push(crate::SurfaceMessage {
                    target: target.to_owned(),
                    text: text.to_owned(),
                });
            }
        }
    }

    pub(super) fn apply_changes(&mut self, windows: WindowCommit) {
        self.collect_surface_messages();
        if windows.routed {
            self.sync_window_target();
        }
        if windows.reset {
            self.broadcast_auth_fence_if_attached();
        }
        for (url, target_id, reuse) in windows.opened {
            self.push_open_intent(url, target_id, reuse);
        }
        #[cfg(all(exact_native, not(exact_core_no_std)))]
        self.collect_dialog_commands();
    }

    /// Live views renewed in place by row rebinding since the previous read.
    /// The incremental core retires and creates row slots rather than rebinding in place.
    pub fn take_renewed_views(&mut self) -> Vec<u32> {
        Vec::new()
    }

    #[cfg(exact_native)]
    pub fn install_field_policy(&mut self) {
        self.view.sites.field_policy = true;
    }

    #[cfg(exact_native)]
    pub fn install_field_submit(&mut self) {
        self.view.sites.submit = true;
    }

    #[cfg(exact_native)]
    pub fn install_key_receiver(&mut self) {
        self.view.key_receiver_installed = true;
    }

    #[cfg(exact_native)]
    pub fn install_hover_receiver(&mut self) {
        self.view.sites.hover = true;
    }

    #[cfg(exact_native)]
    pub fn install_gesture_receiver(&mut self) {}

    #[cfg(exact_native)]
    pub fn key_payload_bound(
        &self,
    ) -> Option<fn(exact_scene::NativeEvent, usize) -> Result<(), &'static str>> {
        Some(check_key_bytes)
    }

    #[cfg(exact_native)]
    pub fn native_decision(&self) -> NativeDecision {
        self.view.native_decision
    }

    #[cfg(exact_native)]
    pub fn live_alert_target(&self, target: Target) -> bool {
        self.view
            .scene
            .snapshot()
            .item(target.node)
            .is_some_and(|item| item.node.generation == target.generation)
    }

    /// Update or clear a replaced image node's host-reported natural size in points.
    pub fn set_image_intrinsic(&mut self, node: u32, size: Option<(f32, f32)>) -> Verdict {
        let Some(session) = &mut self.session else {
            return Verdict::Ended;
        };
        let Some(id) = self.view.numbers.resolve(&session.reader(), node) else {
            return Verdict::Dropped;
        };
        let is_image = self
            .view
            .sites
            .site(session.core(), id)
            .is_some_and(|(_, site)| {
                site.node_type == exact_core_plan::vocab::NodeType::Image as u8
            });
        if !is_image {
            return Verdict::AppRefused;
        }
        if let Some((w, h)) = size {
            if !(w.is_finite() && h.is_finite() && w > 0. && h > 0.) {
                return Verdict::AppRefused;
            }
        }
        if session.set_intrinsic_size(id, size).is_err() {
            return Verdict::AppRefused;
        }
        #[cfg(not(exact_core_no_std))]
        if let Some(dim) = size {
            self.host
                .image_intrinsics
                .insert(node, (id.generation, dim));
        } else {
            self.host.image_intrinsics.remove(&node);
        }
        self.view.status.changed(false);
        Verdict::Accepted
    }
}

#[cfg(all(exact_native, exact_host_appkit))]
pub(crate) mod wheel;

#[path = "input_scroll.rs"]
pub(crate) mod input_scroll;

#[cfg(exact_native)]
#[path = "gesture_commit.rs"]
mod gesture_commit;

#[cfg(any(
    exact_native,
    not(exact_core_product),
    exact_date_input,
    all(feature = "form-controls", not(exact_core_no_std))
))]
pub(super) mod controls;

#[cfg(all(not(exact_core_no_std), any(exact_native, not(exact_core_product))))]
mod back_guard;

#[cfg(exact_selection_events)]
mod selection;

#[cfg(any(exact_engine_development, all(exact_native, exact_host_appkit)))]
pub(super) fn pointer_record(
    pointer: &str,
    [x, y]: [f64; 2],
    [client_x, client_y]: [f64; 2],
    button: f64,
    buttons: f64,
    pressure: f64,
    flags: u8,
) -> Value {
    // PointerEvent fields follow the Contract declaration order.
    let mut fields = Vec::with_capacity(13);
    fields.extend([x, y, button, buttons, pressure].map(Value::Number));
    fields.push(Value::str(pointer));
    fields.extend([1., client_x, client_y].map(Value::Number));
    fields.extend([1, 2, 4, 8].map(|mask| Value::Bool(flags & mask != 0)));
    Value::record(fields)
}
