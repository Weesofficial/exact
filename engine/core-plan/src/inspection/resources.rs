use super::*;

pub(super) fn inspect<const SELECT: u32>(
    p: &Plan,
    links: &Links,
    host: AdmissionHost,
    site: &mut impl FnMut(AdmissionSite, &str),
    record: &mut impl FnMut(&str, usize),
) {
    if links.fetches.is_none() && !p.fetches.is_empty() {
        record("fetches.unlinked", 1);
    }
    for fetch in &p.fetches {
        if !exact_core_data::REQUEST_BODIES && !p.str(fetch.body).is_empty() {
            record("fetches.body-unlinked", 1);
        }
        let source = p.sources.get(fetch.source.0 as usize);
        if source.map(|s| s.params.len) != Some(fetch.params.len) {
            record("fetches.signature", 1);
        }
    }
    let mut oversized = 0;
    let viewport = links.data.and_then(|data| data.viewport);
    let terminal_surface = links.data.and_then(|data| data.terminal_surface);
    let projector = links.data.and_then(|data| data.host_facts);
    // A reply must fit the declared resource type. Until it arrives, the
    // engine must be able to construct a stand-in of that type.
    for (index, r) in p.resources.iter().enumerate() {
        let res_id = exact_plan::ResourcesId(index as u32);
        let mut missing_resource = |key: &str| {
            site(AdmissionSite::Resource(res_id), key);
            record(key, 1);
        };
        let signature = p.sources.iter().find(|s| s.name == r.source);
        if r.each.len != 0
            && !links.data.is_some_and(|link| match link.members {
                exact_core_data::Members::None => false,
                exact_core_data::Members::Http => p.fetch_named(p.str(r.source)).is_some(),
                exact_core_data::Members::Calls => true,
            })
        {
            missing_resource("resources.members-unlinked");
        }
        if !links.data.is_some_and(|link| link.visit_inputs.is_some())
            && p.visit_inputs
                .binary_search_by_key(&res_id.0, |v| v.resource.0)
                .is_ok()
        {
            missing_resource("resources.visit-inputs-unlinked");
        }
        let src = p.str(r.source);
        let page = SELECT & PAGINATED != 0 && p.pagination(res_id).is_some();
        // The data unit holds one sample of a stream or a polled source, not one for each member.
        // A product opens the plan that its build has checked.
        #[cfg(not(exact_core_product))]
        if (r.each.len != 0 || page)
            && p.modules.iter().any(|m| {
                m.live
                    && !m.send
                    && p.sources[m.source.0 as usize].name == r.source
                    && (p.str(m.package).starts_with("local/")
                        || p.str(m.substitute).contains("\"poll\""))
            })
        {
            missing_resource("resources.repeated-stream");
        }
        if page && p.fetch_named(src).is_some() && links.fetches.is_some_and(|f| f.page.is_none()) {
            missing_resource("fetches.page-unlinked");
        }
        // A page or a family member settles one element of the aggregate.
        let answer = (r.each.len == 0 && !page)
            .then_some(r.ty)
            .or(p.type_(r.ty).elem);
        let viewport = viewport.filter(|_| src == "exactViewport");
        let sampled_surface = terminal_surface.is_some() && src == "exactSurface";
        let project =
            projector.filter(|&project| !sampled_surface && host_facts::samples(p, r, project));
        #[cfg(not(any(exact_core_no_std, exact_core_product)))]
        if project.is_none()
            && links.silent_sequence()
            && matches!(src, "exactTransport" | "exactMIDI")
        {
            missing_resource("resources.host-fact-fields");
        }
        let geometry = matches!(src, "exactGeometry" | "exactNativeChain");
        if geometry && state::geometry::checked(p, r, links.data.and_then(|d| d.geometry)).is_none()
        {
            missing_resource("resources.geometry-fields");
        }
        let sampled = geometry || viewport.is_some() || sampled_surface || project.is_some();
        if let Some(read) = viewport {
            if r.args.len != 0 || r.each.len != 0 || read(p, r.ty, &Default::default()).is_none() {
                missing_resource("resources.viewport-fields");
            }
            #[cfg(not(exact_core_product))]
            {
                use AdmissionHost::UIKit;
                // A test turns its own device. A preview's device reports nothing.
                let preview = links.preview(host) && links.native.is_some_and(|t| !t.unpainted);
                if (preview
                    || terminal_surface.is_some()
                    || !matches!(host, UIKit | AdmissionHost::Portable))
                    && p.field_index(r.ty, "prefersReducedResourceUsage").is_some()
                {
                    missing_resource("resources.viewport-resource-usage");
                }
                if (preview || terminal_surface.is_some()) && crate::reads_orientation(p, &r) {
                    missing_resource("resources.viewport-orientation");
                }
            }
        }
        if sampled_surface && !terminal::surface_fields_ok(p, r, terminal_surface) {
            missing_resource("resources.terminal-surface-fields");
        }
        if let Some(project) = project {
            let mut facts = host_facts::HostFacts::default();
            facts.delivery.production = (host == AdmissionHost::UIKit).then_some(true);
            if project(p, r, &facts).is_none() {
                missing_resource("resources.host-fact-fields");
            }
        }
        if signature.is_some_and(|s| {
            (!sampled && !answer.is_some_and(|a| exact_core_data::answers(p, s.ty, a)))
                // A host reader takes the arguments that its own check above admits.
                || !geometry && s.params.len != r.args.len
        }) {
            missing_resource("resources.signature");
        }
        oversized += usize::from(!exact_core_data::stand_in_fits(p, r.ty));
    }
    for m in &p.mutations {
        if p.slot(m.slot).owner.is_some()
            && (SELECT & MUTATION_OWNERS == 0 || !links.data.is_some_and(|d| d.mutation_owners))
        {
            record("mutations.owner-unlinked", 1);
        }
        oversized += usize::from(!exact_core_data::stand_in_fits(p, m.ty));
    }
    record("resources.stand-in", oversized);
}

/// What one `Send` instruction asks of the linked data unit.
pub(super) fn send<const DATA: bool, const SELECT: u32>(
    p: &Plan,
    links: Links,
    sources: Option<&Sources>,
    i: &exact_plan::bytecode::Instruction,
    count: usize,
    site: &mut impl FnMut(AdmissionSite, &str),
    record: &mut impl FnMut(&str, usize),
) {
    use exact_plan::StrId;
    let (true, Some(sources)) = (DATA, sources.as_ref()) else {
        record("resources.unlinked", count);
        return;
    };
    let name = StrId(i.args[1] as u32);
    if i.args[0] >= 1 << 24 || name.0 >= 1 << 24 {
        record("send.operand-range", count);
    }
    let kind = sources.kind(p.str(name));
    let mutation = p.mutations.get(i.args[0] as usize);
    if matches!(kind, "sources" | "fetches") {
        let signature = p.sources.iter().find(|s| s.name == name);
        if signature.is_none_or(|s| {
            u64::from(s.params.len) != i.args[2] || mutation.is_none_or(|m| m.ty != s.ty)
        }) {
            record("send.signature", count);
        }
    }
    let scheduled = p.failure_action(i.args[0] as usize).is_some()
        || mutation.is_some_and(|m| m.then.is_some() || m.mode == exact_plan::MutationMode::Queue);
    record("send.scheduled", if scheduled { count } else { 0 });
    if links.data.is_none_or(|d| !d.sends) {
        record("send.unlinked", count);
    } else if kind == "sources" && links.data.is_some_and(|d| !d.calls) {
        record("send.call-unlinked", count);
    } else if scheduled && (SELECT & SCHEDULED == 0 || links.data.is_some_and(|d| !d.schedule)) {
        record("send.schedule-unlinked", count);
    }
    for prefix in ["send", "completion"] {
        let key = format!("{prefix}.{kind}");
        if matches!(kind, "modules" | "modules.live") {
            for _ in 0..count {
                site(AdmissionSite::Send(name), &key);
            }
        }
        record(&key, count);
    }
}

/// The resources and completions of each kind of source.
pub(super) fn completions(
    p: &Plan,
    sources: &Sources,
    controls: bool,
    site: &mut impl FnMut(AdmissionSite, &str),
    record: &mut impl FnMut(&str, usize),
) {
    for (index, r) in p.resources.iter().enumerate() {
        let res_id = exact_plan::ResourcesId(index as u32);
        let kind = sources.kind(p.str(r.source));
        for prefix in ["resource", "completion"] {
            let key = format!("{prefix}.{kind}");
            if matches!(kind, "modules" | "modules.live") {
                site(AdmissionSite::Resource(res_id), &key);
            }
            record(&key, 1);
        }
        if state::geometry::wants(p, r, "scroll", "phase") {
            site(AdmissionSite::Resource(res_id), support::SCROLL_PHASE);
            record(support::SCROLL_PHASE, 1);
        }
        if state::geometry::geometry_tab_presentation(p, r) {
            site(AdmissionSite::Resource(res_id), support::TAB_PRESENTATION);
            record(support::TAB_PRESENTATION, 1);
        }
        if state::geometry::geometry_tab_accessory(p, r) {
            site(AdmissionSite::Resource(res_id), support::TAB_ACCESSORY);
            record(support::TAB_ACCESSORY, 1);
        }
        if state::geometry::geometry_size_classes(p, r) {
            site(AdmissionSite::Resource(res_id), support::SIZE_CLASSES);
            record(support::SIZE_CLASSES, 1);
        }
        if state::geometry::reads_visible_keys(p, r) {
            site(AdmissionSite::Resource(res_id), support::VISIBLE_KEYS);
            record(support::VISIBLE_KEYS, 1);
        }
        if p.str(p.type_(r.ty).name) == "Entry" && !controls {
            record("resources.entry", 1);
        }
    }
}
