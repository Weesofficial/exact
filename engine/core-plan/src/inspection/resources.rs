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
        if page && p.fetch_named(src).is_some() && links.fetches.is_some_and(|f| f.page.is_none()) {
            missing_resource("fetches.page-unlinked");
        }
        // A page or a family member settles one element of the aggregate.
        let answer = (r.each.len == 0 && !page)
            .then_some(r.ty)
            .or(p.type_(r.ty).elem);
        let viewport = viewport.filter(|_| src == "exactViewport");
        let sampled_surface = terminal_surface.is_some() && src == "exactSurface";
        let project = projector.filter(|_| !sampled_surface && host_facts::is_host_resource(src));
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
            (!sampled && !answer.is_some_and(|a| exact_core_data::same_type(p, s.ty, a)))
                || s.params.len != r.args.len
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
        if p.str(p.type_(r.ty).name) == "Entry" && !controls {
            record("resources.entry", 1);
        }
    }
}
