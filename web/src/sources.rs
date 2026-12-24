//! Source row kinds and their wire forms. Expressions already lower lists and
//! records; decoding adds JSON shape validation and declared-field projection.
use super::{quote, transactional, Checked};
use crate::active::events::replace_once;
use crate::control_emission::{choose, pick};
use crate::diagnostic::reject_if;
use crate::events::Template;
use crate::expr::request_expr;
use crate::plan::Plan;
use exact_plan::{Code, TypeKind, TypesId};

#[path = "sources_pages.rs"]
mod pages;
#[path = "sources_platform.rs"]
mod platform_sources;
#[path = "viewport_topology.rs"]
mod topology;
#[cfg(test)]
pub(crate) use pages::page_helpers;
pub(crate) use pages::row as paginated_row;
pub(crate) use platform_sources::{
    omit_unread_viewport, platform, platforms, subscription_only, viewport_placeholder,
};
use platform_sources::{viewport_size, VIEWPORT_PLACEHOLDER_REFUSAL};
pub(crate) use topology::paint_guard;
#[path = "viewport_rows.rs"]
mod viewport_rows;
use viewport_rows::platform_wire;
pub(crate) use viewport_rows::{
    platform_row, preserve_viewport_rows, viewport_admit, viewport_field,
};

/// A fixed view with no handlers or gates asks once and only renders on reply.
pub(crate) fn can_reask(plan: &Plan) -> bool {
    !plan.handlers.is_empty()
        || !plan.regions.is_empty()
        || plan.resources.iter().any(|row| !row.gate.is_empty())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Form {
    Scalar(&'static str),
    Option,
    List,
    Record,
    Refused(&'static str),
}
pub(crate) const fn form(kind: TypeKind) -> Form {
    match kind {
        TypeKind::Number => Form::Scalar("number"),
        TypeKind::Bool => Form::Scalar("boolean"),
        TypeKind::String => Form::Scalar("string"),
        TypeKind::Option => Form::Option,
        TypeKind::List => Form::List,
        TypeKind::Record => Form::Record,
        TypeKind::Unit => {
            Form::Refused("resource unit needs an authored field and expression representation")
        }
    }
}
/// The richer source family links its validator only where reached. Scalar
/// list pages retain their established wire path and delivered closure.
pub(crate) fn extended(plan: &Plan) -> bool {
    fn rich(plan: &Plan, ty: TypesId) -> bool {
        let t = plan.type_(ty);
        match form(t.kind) {
            Form::Option | Form::Scalar("boolean") => true,
            Form::List => t.elem.is_some_and(|e| rich(plan, e)),
            Form::Record => t
                .fields
                .iter()
                .any(|f| rich(plan, plan.fields[f.0 as usize].ty)),
            _ => false,
        }
    }
    !plan.resource_pages.is_empty()
        || request_helpers(plan)
        || plan.resources.iter().any(|r| {
            rich(plan, r.ty)
                || (transactional(plan)
                    && !crate::routes::enabled(plan)
                    && plan.type_(r.ty).kind == TypeKind::Record)
        })
        || plan.mutations.iter().any(|m| rich(plan, m.ty))
        || has_pointers(plan)
}
pub(crate) fn has_record(plan: &Plan) -> bool {
    let record = |mut ty| {
        for _ in 0..=64 {
            let row = plan.type_(ty);
            match (form(row.kind), row.elem) {
                (Form::Record, _) => return true,
                (Form::Option | Form::List, Some(elem)) => ty = elem,
                _ => break,
            }
        }
        false
    };
    plan.resources
        .iter()
        .any(|r| !platform(plan, r) && record(r.ty))
        || plan.mutations.iter().any(|m| record(m.ty))
}
pub(crate) fn decode(plan: &Plan, ty: TypesId, value: &str, path: Option<&str>) -> Checked<String> {
    // The compiler's private unit receiver commits an effect without a result slot.
    if path == Some("@local/effects") && plan.type_(ty).kind == TypeKind::Unit {
        return Ok("null".into());
    }
    decode_reply(plan, ty, value, path, false)
}
fn decode_reply(
    plan: &Plan,
    ty: TypesId,
    value: &str,
    path: Option<&str>,
    page: bool,
) -> Checked<String> {
    fn at(
        plan: &Plan,
        ty: TypesId,
        value: &str,
        path: Option<&str>,
        depth: usize,
        strict: bool,
        page: bool,
    ) -> Checked<String> {
        reject_if(depth > 64, "a shape nests deeper than 64")?;
        let row = plan.type_(ty);
        let child =
            |ty, v: &str, path: Option<&str>| at(plan, ty, v, path, depth + 1, strict, page);
        let decoded = match form(row.kind) {
            Form::Scalar("string") if !row.fields.is_empty() => {
                let words = crate::resource::comma(
                    row.fields
                        .iter()
                        .map(|id| quote(plan.str(plan.field(id).name))),
                );
                format!("(v=>{{if(![{words}].includes(v))throw Error('expected an enum member');return v}})({value})")
            }
            Form::Scalar(t) => {
                let scalar = if strict {
                    "$scalar"
                } else {
                    plan.facts.scalar_decoder.set(true);
                    "scalar"
                };
                format!("{scalar}({value},'{t}')")
            }
            Form::Option => {
                let elem = row.elem.ok_or("option element")?;
                if plan.type_(elem).kind == TypeKind::Option {
                    return Err("resource nested option needs a tagged representation".into());
                }
                format!("({value}==null?null:{})", child(elem, value, path)?)
            }
            Form::List => {
                let items = path.map(|path| format!("{path}[]"));
                let item = child(row.elem.ok_or("list element")?, "v", items.as_deref())?;
                if page {
                    let bound = plan
                        .list_maximum(ty)
                        .map(|max| format!(",{max},{}", quote(path.unwrap_or("reply"))))
                        .unwrap_or_default();
                    format!("pageList($array({value}),v=>{item},charge{bound})")
                } else {
                    let array = if strict {
                        "$array"
                    } else {
                        plan.facts.array_decoder.set(true);
                        "array"
                    };
                    let list =
                        crate::list_maximum::limit(plan, ty, &format!("{array}({value})"), path);
                    format!("{list}.map(v=>{item})")
                }
            }
            Form::Record => {
                let structured =
                    transactional(plan) || plan.facts.development || crate::routes::enabled(plan);
                if !strict && row.fields.is_empty() {
                    return Ok(if structured {
                        format!("(v=>{{if(!v||typeof v!=='object'||Array.isArray(v))throw Error('expected an object, got '+(Array.isArray(v)?'an array':v===null?'null':typeof v));return []}})({value})")
                    } else {
                        format!("record({value},[])")
                    });
                }
                let input = value;
                let has_defaults = row.fields.iter().any(|id| plan.default_for(id).is_some());
                let value = if has_defaults { "v" } else { input };
                let mut defaults = String::new();
                let fields = row
                    .fields
                    .iter()
                    .map(|id| {
                        let f = &plan.fields[id.0 as usize];
                        let field = path.map(|path| format!("{path}.{}", plan.str(f.name)));
                        let name = quote(plan.str(f.name));
                        let decode = child(f.ty, "v", field.as_deref())?;
                        let param = if let Some(row) = plan.default_for(id) {
                            let literal = plan.default_value(row).ok_or("invalid field default")?;
                            defaults.push_str(&format!("[{name}]:undefined,"));
                            format!("(v={})", self::value(&literal)?)
                        } else {
                            "v".into()
                        };
                        Ok(if strict {
                            let optional = plan.type_(f.ty).kind == TypeKind::Option;
                            format!("[{name},{param}=>{decode},{optional}]")
                        } else if structured {
                            format!("field({value},{name},{param}=>{decode})")
                        } else {
                            format!("[{name},{param}=>{decode}]")
                        })
                    })
                    .collect::<Checked<Vec<_>>>()?
                    .join(",");
                let record = if page {
                    format!("(charge({}),$record({value},[{fields}]))", row.fields.len)
                } else if strict {
                    format!("$record({value},[{fields}])")
                } else if structured {
                    format!("[{fields}]")
                } else {
                    format!("record({value},[{fields}])")
                };
                if !has_defaults {
                    record
                } else {
                    // Forward reads to the reply as each field is decoded. An omitted
                    // field passes undefined to the default parameter above.
                    let names = crate::resource::comma(
                        row.fields
                            .iter()
                            .map(|id| quote(plan.str(plan.field(id).name))),
                    );
                    format!("((o,v)=>{{if(o&&typeof o==='object'&&!Array.isArray(o)){{for(const n of [{names}])if(Object.hasOwn(o,n))Object.defineProperty(v,n,{{get:()=>o[n]}})}}else v=o;return {record}}})({input},{{{defaults}}})")
                }
            }
            Form::Refused(why) => return Err(why.into()),
        };
        Ok(if page && row.kind == TypeKind::String {
            format!("text({decoded})")
        } else {
            decoded
        })
    }
    at(
        plan,
        ty,
        value,
        (!plan.list_maxima.is_empty()).then_some(path).flatten(),
        0,
        extended(plan),
        page,
    )
}
pub(crate) fn selected(plan: &Plan, pointer: exact_plan::StrId, value: &str) -> String {
    let pointer = plan.str(pointer);
    if pointer.is_empty() {
        value.into()
    } else {
        format!("$pointer({value},{})", quote(pointer))
    }
}
const HELPERS: &str = "function $kind(v){return v===null?'null':Array.isArray(v)?'an array':({boolean:'a bool',number:'a number',string:'a string',object:'an object'})[typeof v]}function $scalar(v,t){if(typeof v!==t)throw Error('expected '+({boolean:'a bool',number:'a number',string:'a string'})[t]+', got '+$kind(v));if(t==='number'&&!Number.isFinite(v))throw Error('a number out of range');return v}function $array(v){if(!Array.isArray(v))throw Error('expected an array, got '+$kind(v));return v}function $record(v,fields){if(!v||typeof v!=='object'||Array.isArray(v))throw Error('expected an object, got '+$kind(v));return fields.map(([n,f,o])=>{if(!Object.hasOwn(v,n)){if(o)return null;throw Error('field `'+n+'` is missing')}try{return f(v[n])}catch(e){throw Error('field `'+n+'`: '+e.message)}})}function $pointer(v,p){for(const t of p.slice(1).split('/')){const k=t.replaceAll('~1','/').replaceAll('~0','~');if(v===null||typeof v!=='object'||!Object.hasOwn(v,k)||(Array.isArray(v)&&! /^(0|[1-9][0-9]*)$/.test(k)))throw Error('the reply has nothing at `'+p+'`');v=v[k]}return v}";

pub(crate) fn helpers(plan: &Plan) -> String {
    let decode = if has_pointers(plan) {
        HELPERS
    } else {
        HELPERS.split_once("function $pointer").unwrap().0
    };
    if request_helpers(plan) {
        format!("{decode}{REQUEST_HELPERS}")
    } else {
        decode.into()
    }
}

const APPLY_FAILURE: &str = "apply({failure:['error',turn.error.message,'']})();";
const MARK_FAILURE: &str = "function failedTurn(entry,error){const row=entry.mutation===undefined?resources[entry.resource]:mutations[entry.mutation];if(entry.mutation===undefined){row.active=null;row.failed=true}else row.active=row.active.filter(e=>e!==entry);row.pending=!!row.active?.length;row.failure=['error',error.message,''];";

/// Hooks must still name the runtime they extend; a missing hook refuses the build.
fn spent(
    plan: &Plan,
    mut runtime: String,
    reuse: bool,
    instances: &crate::routes::InstanceSlots<'_>,
    late: bool,
) -> Checked<String> {
    let recovery = retry_turn(plan);
    let clock = pick(
        crate::admission::clock::enabled(plan) && reuse,
        "/*clock.release*/",
    );
    let scan = choose(read_only(plan), "", "scan(true);schedule();");
    // Only the turn restores the enclosing turn's jobs. The account fence
    // calls release() without a snapshot.
    let jobs = pick(
        crate::app_data::esm::enabled(plan),
        "$appPending=saved?.jobs??[];",
    );
    // Replaying the failure through the ordinary turn also releases the
    // queued writes and timers it makes ready. A read never needs a scan.
    let retry = recovery && !reuse;
    let (begin, end) = pick(retry, ("if(!retry){", "}"));
    let release = format!("{begin}{scan}{clock}release();{jobs}{end}verdict='Accepted';");
    let clears_refresh = reuse && plan.mutations.iter().any(|m| !m.refreshes.is_empty());
    if retry {
        runtime.patch("function turn(body){", "function turn(body,retry){")?;
    }
    // A spent mutation can owe a refresh across several refused views.
    let restore = if recovery && clears_refresh {
        runtime.patch(
            "forced=new Set();",
            "const owed=forced;forced=new Set(owed);",
        )?;
        "forced=owed;"
    } else {
        "forced.clear();"
    };
    let queued = plan.mutations.iter().any(|m| {
        m.mode == exact_plan::MutationMode::Queue && (m.then.is_some() || recovery && reuse)
    });
    let reschedule = pick(queued, "scan(false);schedule();");
    let on_refusal = format!("{restore}{reschedule}verdict=");
    let lists = crate::viewport_list::enabled(plan);
    // A drawing turn closes the journal in its finally block.
    let end = choose(
        lists && !plan.facts.drawings.enabled(),
        "}viewportEnd();return verdict;",
        "}return verdict;",
    );
    let normal_release = format!("{clock}release();scan(true);verdict='Accepted';");
    let family = keyed(plan);
    let (call, mark) = if family {
        (
            "failedTurn(apply,resources[entry.resource])",
            "function failedTurn(apply,row){",
        )
    } else if reuse {
        ("failedTurn(apply)", "function failedTurn(apply){")
    } else {
        ("failedTurn(entry,turn.error)", MARK_FAILURE)
    };
    runtime.patch_all(&[
        (normal_release.as_str(), release.as_str()),
        ("forced.clear();scan(false);verdict=", on_refusal.as_str()),
        ("}schedule();return verdict;", end),
        (
            "turn(apply({failure:['error',turn.error.message,'']}))",
            call,
        ),
    ])?;
    // The failed mark is the starting state for the recovery turn.
    runtime.push_str(mark);
    runtime.push_if(reuse || family, APPLY_FAILURE);
    runtime.push_if(family, "familyRows(resources[row?.family]);");
    let viewport = lists && !recovery && !plan.fetches.is_empty();
    runtime.push_if(viewport, "viewportBegin();try{");
    let sync = pick(reuse && !plan.mutations.is_empty(), "sync();");
    if recovery {
        runtime.push_str(if reuse {
            "return turn(()=>{})"
        } else {
            "turn(()=>{},true);return verdict='CommitRefused'"
        });
    } else if plan.fetches.is_empty() {
        runtime.push_str(sync);
        runtime.push_str(if reuse {
            "try{gates();prepared=view();commitView();release()}catch(cause){console.error(cause)}return verdict='Accepted'"
        } else {
            "try{prepared=view();commitView()}catch(cause){console.error(cause)}return verdict='CommitRefused'"
        });
    } else if reuse || instances.ordinary || instances.keeps() || late {
        // Keyed gates speculatively gather refreshed families after the spent
        // mutation has settled.
        let (before, after) = if family { (sync, "") } else { ("", sync) };
        let (gates, release, verdict) = if reuse {
            ("gates();", ";release()", "saved?'CommitRefused':'Accepted'")
        } else {
            ("", "", "'CommitRefused'")
        };
        let (frame, finish) = pick(
            instances.keeps(),
            (
                ",frame=keptTurn",
                "else if(keptTurn===frame)keptFinish(frame)",
            ),
        );
        let restore = match clears_refresh {
            true => "{putBack(saved);forced.clear()}",
            false if instances.keeps() => "{putBack(saved)}",
            false => "putBack(saved)",
        };
        runtime.push_str(&format!(
            "{before}let saved=snapshot(){frame};{after}try{{{gates}prepared=view();saved=0;commitView(){release}}}catch(e){{console.error(e);if(saved){restore}{finish}}}return verdict={verdict}"
        ));
    } else {
        // This path prepares only the view. Its speculative writes are to the view caches.
        let (before, accepted, refused) = pick(
            plan.facts.binding_graph.get(),
            ("let p=1;", "p=0;", ";if(p)cacheRefuse()"),
        );
        runtime.push_str(&format!(
            "{before}try{{prepared=view();{accepted}commitView()}}catch(e){{console.error(e){refused}}}return verdict='CommitRefused'"
        ));
    }
    runtime.push_if(viewport, "}finally{viewportEnd()}");
    runtime.push('}');
    Ok(runtime)
}

pub(crate) const GATES_END: &str = "/*resource.gates.end*/";

pub(crate) fn bypasses_request(plan: &Plan, row: &exact_plan::ResourcesRow) -> bool {
    platform(plan, row)
        || crate::world::resource(plan, row)
        || crate::app_data::esm::resource(plan, row)
}

pub(crate) fn request_mount(template: &str, plan: &Plan) -> Checked<String> {
    let requests = !plan.mutations.is_empty()
        || plan
            .resources
            .iter()
            .any(|row| !bypasses_request(plan, row));
    let admission = pick(requests, "if(!r.isConnected)return 'OwnerGone';");
    let mut runtime = replace_once(template, "/*resource.mount*/", admission)?;
    if plan.fetches.is_empty() || !failures(plan).payload {
        return Ok(runtime);
    }

    let fallback = !plan.refusals.is_empty();
    if template.contains("/*request.decode*/") {
        let arg = if fallback { ",source" } else { "" };
        let message = "source+': HTTP '+reply.status+' from '+origin";
        runtime.patch(
            &format!("['error',{message},'']"),
            &format!("httpFailure(reply.body,{message}{arg})"),
        )?;
    } else {
        let arg = if fallback { ",resource.source" } else { "" };
        runtime.patch(
            "resource.failure=kind?",
            &format!("resource.failure=kind==='Status'&&!reply.kind?httpFailure(reply.body,''{arg}):kind?"),
        )?;
    }
    if fallback {
        use std::fmt::Write;
        runtime.push_str("const refusalFields={__proto__:null");
        for row in &plan.refusals {
            let name = quote(plan.str(plan.sources[row.source.0 as usize].name));
            write!(runtime, ",[{name}]:\"").unwrap();
            // Keep field names distinct from the hooks in the request templates.
            for unit in plan.str(row.field).encode_utf16() {
                write!(runtime, "\\u{unit:04x}").unwrap();
            }
            runtime.push('"');
        }
        runtime.push_str("};\n");
    }
    let failure = include_str!("http-failure.js");
    runtime.push_str(&crate::routes::select_template(
        failure, "refusal", fallback,
    ));
    Ok(runtime)
}

#[derive(Default)]
pub(crate) struct Failures {
    payload: bool,
    head: std::collections::BTreeSet<usize>,
    tail: std::collections::BTreeSet<usize>,
}

// A status check observes a failure without requesting its payload.
// Initial requests and later pages have independent observers.
fn failures<'a>(plan: &'a Plan) -> &'a Failures {
    use exact_plan::Opcode::*;
    plan.facts.failures.get_or_init(|| {
        let mut readers = Failures {
            payload: !plan.mutation_failures.is_empty(),
            ..Default::default()
        };
        plan.each_code(&mut |body| {
            for op in exact_plan::bytecode::instructions(&plan.code_at(body)).flatten() {
                readers.payload |= matches!(
                    op.op,
                    FailureResource | FailureMoreResource | FailureMutation
                );
                let set = match op.op {
                    FailedResource | FailureResource => &mut readers.head,
                    FailedMoreResource | FailureMoreResource => &mut readers.tail,
                    _ => continue,
                };
                set.insert(op.args[0] as usize);
            }
        });
        readers
    })
}

fn replace_section(runtime: &mut String, from: &str, to: &str, body: &str) -> Checked<()> {
    let once = |hook: &str| {
        crate::events::unique_hook(runtime, hook)
            .map(|range| range.start)
            .map_err(|_| format!("source hook must match exactly once: {hook}"))
    };
    let (start, end) = (once(from)?, once(to)?);
    if start >= end {
        return Err(format!("expected {from} before {to}"));
    }
    runtime.replace_range(start..end, body);
    Ok(())
}

fn scalar_gate_rows(plan: &Plan, runtime: impl Into<String>) -> Checked<String> {
    let mut transition = String::new();
    let mut request = String::new();
    if platforms(plan) {
        transition.push_str("if(r.platform){platformGate(r,false);changed=true;continue;}");
        request.push_str("if(r.platform){platformGate(r,forced.has(index));return;}");
    }
    if plan.facts.worlds.enabled() {
        transition.push_str("if(r.world)continue;");
        request.push_str("if(r.world)return;");
    }
    if crate::app_data::esm::enabled(plan) {
        transition.push_if(
            !crate::mutation::repeat_page_gates(plan),
            "if(r.appEsm)continue;",
        );
        request.push_str("if(r.appEsm)return;");
    }
    let mut runtime = runtime.into();
    runtime.patch("/*gates.transition*/", &transition)?;
    runtime.patch("/*gates.request*/", &request)?;
    Ok(runtime)
}

pub(crate) fn read_only(plan: &Plan) -> bool {
    plan.mutations.is_empty() && (!plan.resources.is_empty() || !plan.fetches.is_empty())
}

fn retry_turn(plan: &Plan) -> bool {
    !plan.mutation_failures.is_empty()
        || !plan.resource_pages.is_empty()
        || (plan.facts.covered_regions.get() && !plan.fetches.is_empty())
}

pub(crate) fn wire(
    plan: &Plan,
    mut runtime: String,
    instances: &crate::routes::InstanceSlots<'_>,
    late: bool,
    development: bool,
) -> Checked<String> {
    if read_only(plan) {
        // A resource owns at most one pending request. Check its slot directly.
        runtime.patch(
            "const wanted=[...resources.map(r=>r.active).filter(Boolean),...mutations.flatMap(m=>m.active).sort((a,b)=>a.number-b.number)];",
            "const wanted=[...resources.map(r=>r.active).filter(Boolean)];",
        )?;
        // A live read's own ask is wanted without being the slot's active request.
        if !crate::live_reads::enabled(plan) {
            runtime.patch(
                "const wanted=[...resources.map(r=>r.active).filter(Boolean)];",
                "const wanted=resources.map(r=>r.active).filter(Boolean);",
            )?;
            runtime.patch(
                "!wanted.includes(entry)",
                "resources[entry.resource]?.active!==entry",
            )?;
        }
    }
    // Both the normal and recovery turns use routeGates on a scalar routed read.
    let routed_reads = crate::routes::activated(plan, development)
        && plan.resource_pages.is_empty()
        && retry_turn(plan)
        && !keyed(plan)
        && !crate::app_data::esm::enabled(plan)
        && !plan.facts.worlds.enabled();
    if keyed(plan) {
        let head = "function gates(){";
        let mut gates = include_str!("sources-keyed.js").to_owned();
        let app_families = plan
            .resources
            .iter()
            .any(|r| !r.each.is_empty() && crate::app_data::esm::resource(plan, &r));
        if app_families {
            let request =
                "row.active=enabled?{resource:index,request:f.request(args),forced:force}:null;";
            let id = crate::app_data::esm::request_id(plan);
            let launch = format!(
                "row.seq={id};if(enabled)$appPending.push([index,row.seq,f.source,args,null]);"
            );
            let dispatch = if plan.resource_pages.is_empty() {
                format!("if(f.appMember){{{launch}}}else{{{request}}}")
            } else {
                launch
            };
            gates.patch(request, &dispatch)?;
        }
        if !plan.resource_pages.is_empty() {
            pages::members(&mut gates, app_families)?;
        } else if plan.resources.iter().any(|row| {
            row.each.is_empty()
                && !crate::app_data::esm::resource(plan, row)
                && row
                    .args
                    .iter()
                    .any(|arg| crate::active::depends(plan, plan.arg(arg).expr))
        }) {
            // A changed prop can resolve to the same request. Keep its ticket
            // until delivery unless the owner requested a fresh read.
            let update = "row.enabled=enabled;row.signature=signature;";
            let reuse = concat!(
                "if(enabled&&!force&&!f.each&&row.active&&",
                "JSON.stringify(row.active.request)===JSON.stringify(f.request(args)))",
                "{row.signature=signature;return index;}"
            );
            gates.before(update, reuse)?;
        }
        replace_section(&mut runtime, head, GATES_END, &gates)?;
    } else {
        runtime = scalar_gate_rows(plan, runtime)?;
    }
    runtime = platform_wire(plan, runtime)?;
    if routed_reads {
        replace_section(&mut runtime, "function gates(){", GATES_END, "")?;
    } else {
        runtime = crate::mutation::guard_gates(plan, runtime, keyed(plan))?;
    }
    runtime.patch(GATES_END, "")?;
    if !plan.resource_pages.is_empty() {
        let app = crate::app_data::esm::page_calls(plan);
        crate::expr::Helper::Equal.require(plan);
        runtime = pages::wire(
            runtime,
            keyed(plan),
            app,
            crate::admission::auth::declared(plan),
        )?;
    }
    let operations = graphql(plan).map(quote).collect::<Vec<_>>();
    if !operations.is_empty() {
        // GraphQL can report errors with status 200. The runner uses the first one.
        let decode = "try{return {value:";
        let codes = exact_data_seam::fetch_template::GRAPHQL_REASON_KEYS
            .map(|key| format!("own(ext,{})", quote(key)))
            .join(",");
        let envelope = format!(
            "if([{}].includes(source)&&Array.isArray(parsed?.errors)&&parsed.errors.length){{\
             const own=(o,k)=>o&&typeof o==='object'&&!Array.isArray(o)&&Object.hasOwn(o,k)?o[k]:null;\
             const first=parsed.errors[0],ext=own(first,'extensions'),message=own(first,'message'),\
             reason=[{codes}].find(c=>typeof c==='string'&&c)||'';\
             return {{failure:[reason||'error',source+': '+(typeof message==='string'?message:'the GraphQL operation failed'),reason]}};}}",
            operations.join(",")
        );
        runtime.before(decode, &envelope)?;
    }
    if development {
        runtime = wire_unhandled_failure_log(plan, runtime)?;
    }
    let extended = extended(plan);
    // A recovery turn can close a dependent read. Reconcile its request
    // even when the decoder needs the extended type checks.
    let reuse = !plan.mutation_failures.is_empty()
        || !extended
        || request_helpers(plan)
        || keyed(plan)
        || !plan.resource_pages.is_empty()
        || read_only(plan) && retry_turn(plan);
    runtime = spent(plan, runtime, reuse, instances, late)?;
    // Replaying a failed read through apply also runs the development log.
    let handled = if development && reuse && crate::expr::Helper::InvalidLength.needed(plan) {
        "if(entry.mutation===undefined)turn.error?.handleLength?.();".into()
    } else {
        handle_length(
            plan,
            "resources[entry.resource]?.family??entry.resource",
            true,
        )
    };
    if !handled.is_empty() {
        if !plan.fetches.is_empty() {
            runtime.before(
                "return result==='CommitRefused'?",
                &format!("if(result==='CommitRefused'){handled}"),
            )?;
        }
        if crate::app_data::esm::page_calls(plan) {
            runtime.before(
                "pageAnswer(resources[entry.resource],entry,{failure:",
                &handled,
            )?;
        }
    }
    if routed_reads && !crate::routes::requests::refreshable(plan) {
        runtime = crate::routes::requests::omit_refresh(runtime)?;
    }
    if !extended {
        if !has_record(plan) {
            replace_section(&mut runtime, "function field(", "function snapshot(", "")?;
        }
        return Ok(runtime);
    }
    replace_section(&mut runtime, "function scalar(", "function snapshot(", "")?;
    if has_pointers(plan) {
        runtime.patch(
            "row.decode(parsed)",
            "row.decode(entry.mutation===undefined||!sourcePointers[entry.source]?parsed:$pointer(parsed,sourcePointers[entry.source]))",
        )?;
    }
    Ok(runtime)
}

fn has_pointers(plan: &Plan) -> bool {
    plan.fetches.iter().any(|f| !plan.str(f.pointer).is_empty())
}

pub(crate) fn attach_pointers(plan: &Plan, runtime: &mut String) {
    if has_pointers(plan) {
        let pointers =
            crate::resource::comma(plan.fetches.iter().map(|f| quote(plan.str(f.pointer))));
        runtime.insert_str(0, &format!("const sourcePointers=[{pointers}];"));
    }
}

// A routed reply keeps its refusal verdict even when a failure arm recovers.
// Acknowledge the error itself before the guard's microtask runs.
pub(crate) fn handle_length(plan: &Plan, index: &str, paged: bool) -> String {
    if !crate::expr::Helper::InvalidLength.needed(plan) {
        return String::new();
    }
    let head = crate::resource::comma(&failures(plan).head);
    let readers = if paged && !plan.resource_pages.is_empty() {
        let tail = crate::resource::comma(&failures(plan).tail);
        format!("(entry.page?[{tail}]:[{head}])")
    } else if head.is_empty() {
        return String::new();
    } else {
        format!("[{head}]")
    };
    format!("if({readers}.includes({index}))turn.error?.handleLength?.();")
}

/// In development builds, log unhandled resource failures (decode/shape/HTTP/network) to
/// `console.error` so `else empty()` never hides schema mismatches silently (`P9`: 0 B in release).
fn wire_unhandled_failure_log(plan: &Plan, mut runtime: String) -> Checked<String> {
    let observed = failures(plan);
    let mut silent = Vec::new();
    let mut heads = Vec::new();
    let mut tails = Vec::new();
    for (i, row) in plan.resources.iter().enumerate() {
        if platform(plan, row) || crate::world::resource(plan, row) {
            continue;
        }
        if plan.pagination(exact_plan::ResourcesId(i as u32)).is_some() {
            if !observed.head.contains(&i) {
                heads.push(i);
            }
            if !observed.tail.contains(&i) {
                tails.push(i);
            }
        } else if !observed.head.contains(&i) && !crate::app_data::esm::resource(plan, row) {
            silent.push(i);
        }
    }
    if !heads.is_empty() || !tails.is_empty() {
        let anchor = "if(tail){\n    row.failedMore=true;";
        let logging = format!(
                "if((tail?{tails:?}:{heads:?}).includes(entry.resource))console.error('exact: unhandled resource failure ['+failure[0]+'] '+failure[1]);{anchor}"
            );
        runtime.patch(anchor, &logging)?;
    }
    if silent.is_empty() {
        return Ok(runtime);
    }
    let anchor = "row.failed=!success;row.failure=answer.failure||null;";
    if runtime.matches(anchor).count() != 1 {
        return Ok(runtime);
    }
    let indices = crate::resource::comma(silent.iter());
    let id_expr = choose(keyed(plan), "row.family??entry.resource", "entry.resource");
    let log = format!(
        "{anchor}if(!success&&[{indices}].includes({id_expr}))console.error('exact: unhandled resource failure ['+answer.failure[0]+'] '+answer.failure[1]);"
    );
    Ok(runtime.replacen(anchor, &log, 1))
}

#[cfg(test)]
#[path = "sources_tests.rs"]
mod tests;

/// Every request carrier has one admission row. The web session backend holds secrets.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Carrier {
    Method,
    ConstantHeader,
    ArgumentHeader,
    SecretHeader,
    EmptyBody,
    JsonBody,
    GraphqlBody,
    Pointer,
}
pub(crate) fn carrier(row: Carrier) -> Result<(), &'static str> {
    match row {
        Carrier::Method
        | Carrier::ConstantHeader
        | Carrier::ArgumentHeader
        | Carrier::EmptyBody
        | Carrier::JsonBody
        | Carrier::GraphqlBody
        | Carrier::Pointer => Ok(()),
        Carrier::SecretHeader => Err(
            "web refuses a source secret header. Configure auth.web as a cookie-session and send the request to a same-origin backend that adds the header",
        ),
    }
}
/// Sources that post a GraphQL operation, by name.
pub(crate) fn graphql<'a>(plan: &'a Plan<'_>) -> impl Iterator<Item = &'a str> + 'a {
    plan.fetches
        .iter()
        .filter(|f| plan.str(f.body) == "graphql")
        .map(|f| plan.str(plan.sources[f.source.0 as usize].name))
}
/// Established scalar string/bool requests keep their delivered closure.
pub(crate) fn carried(plan: &Plan, f: &exact_plan::FetchesRow) -> bool {
    plan.str(f.origin) == exact_plan::Plan::SERVING_ORIGIN
        || !f.headers.is_empty()
        || !plan.str(f.pointer).is_empty()
        || !matches!(plan.str(f.body), "" | "json")
        || (!plan.str(f.body).is_empty()
            && (!plan.fetch_parts(f.params).map(|(name, _)| name).is_sorted()
                || plan.sources[f.source.0 as usize].params.iter().any(|p| {
                    !matches!(
                        plan.type_(plan.source_params[p.0 as usize].ty).kind,
                        TypeKind::String | TypeKind::Bool
                    )
                })))
}
fn request_helpers(plan: &Plan) -> bool {
    plan.fetches
        .iter()
        .any(|f| carried(plan, f) || (!transactional(plan) && !plan.str(f.body).is_empty()))
}
fn template(text: &str, names: &[&str], url: bool) -> Checked<String> {
    let mut rest = text;
    let mut parts = vec![];
    while let Some(at) = rest.find('{') {
        parts.push(quote(&rest[..at]));
        let end = rest[at..]
            .find('}')
            .ok_or("source template closing brace")?
            + at;
        let name = &rest[at + 1..end];
        if name.starts_with("secret:") {
            carrier(Carrier::SecretHeader)?;
        }
        let i = names
            .iter()
            .position(|n| *n == name)
            .ok_or("source template parameter")?;
        parts.push(format!(
            "{}(args[{i}])",
            if url { "$encode" } else { "String" }
        ));
        rest = &rest[end + 1..];
    }
    parts.push(quote(rest));
    Ok(parts.join("+"))
}

/// Sort names for the wire and keep each value's declared index.
/// Writing JSON text keeps integer-like keys in that order in JavaScript.
/// `fields` pair each name with its position in `value`.
fn encode_object<'a>(
    plan: &Plan,
    fields: impl Iterator<Item = (usize, (&'a str, TypesId))>,
    value: &str,
    depth: usize,
) -> Checked<String> {
    let mut fields: Vec<_> = fields.collect();
    fields.sort_by_key(|(_, (name, _))| *name);
    let mut members = Vec::with_capacity(fields.len());
    for (index, (name, ty)) in fields {
        let key = quote(&(serde_json::to_string(name).unwrap() + ":"));
        let item = encode(plan, ty, &format!("{value}[{index}]"), depth)?;
        members.push(format!("{key}+{item}"));
    }
    if members.is_empty() {
        return Ok("'{}'".into());
    }
    Ok(format!("'{{'+{}+'}}'", members.join("+','+")))
}

/// Numbers use the runner's JavaScript spelling.
fn encode(plan: &Plan, ty: TypesId, v: &str, depth: usize) -> Checked<String> {
    reject_if(depth > 64, "source argument shape nests deeper than 64")?;
    let row = plan.type_(ty);
    Ok(match form(row.kind) {
        Form::Scalar("number") => format!("$jsonNumber({v})"),
        Form::Scalar("string") => format!("JSON.stringify({v})"),
        Form::Scalar(_) => format!("String({v})"),
        Form::Option => {
            let elem = row.elem.ok_or("option element")?;
            if plan.type_(elem).kind == TypeKind::Option {
                return Err("source nested option needs a tagged representation".into());
            }
            format!("({v}==null?'null':{})", encode(plan, elem, v, depth + 1)?)
        }
        Form::List => format!(
            "'['+{v}.map(v=>{}).join(',')+']'",
            encode(plan, row.elem.ok_or("list element")?, "v", depth + 1)?
        ),
        Form::Record => {
            let fields = row.fields.iter().map(|id| {
                let field = plan.field(id);
                (plan.str(field.name), field.ty)
            });
            encode_object(plan, fields.enumerate(), v, depth + 1)?
        }
        Form::Refused(why) => return Err(why.into()),
    })
}
pub(crate) const REQUEST_HELPERS: &str = "const $encode=v=>encodeURIComponent(String(v)).replace(/[!'()*]/g,c=>'%'+c.charCodeAt(0).toString(16).toUpperCase());function $jsonNumber(n){if(!Number.isFinite(n))throw Error('source argument is not finite');return String(n)}function $headers(h){for(const [n,v]of h)if(/[\\r\\n\\0]/.test(v))throw Error('the header `'+n+'` would have a line break');return h}";

pub(crate) fn request(plan: &Plan, f: &exact_plan::FetchesRow) -> Checked<String> {
    carrier(Carrier::Method)?;
    carrier(Carrier::Pointer)?;
    let names: Vec<_> = plan.fetch_parts(f.params).map(|(n, _)| n).collect();
    let body_kind = match plan.str(f.body) {
        "" => Carrier::EmptyBody,
        "json" => Carrier::JsonBody,
        "graphql" => Carrier::GraphqlBody,
        _ => return Err("source body kind is unknown; use json".into()),
    };
    carrier(body_kind)?;
    let mut hs = vec![];
    for (n, v) in plan.fetch_parts(f.headers) {
        carrier(if v.contains("{secret:") {
            Carrier::SecretHeader
        } else if v.contains('{') {
            Carrier::ArgumentHeader
        } else {
            Carrier::ConstantHeader
        })?;
        hs.push((n, template(v, &names, false)?));
    }
    let has_body = !plan.str(f.body).is_empty();
    for header in ["Accept", "Content-Type"] {
        if header == "Content-Type" && !has_body {
            continue;
        }
        if !hs.iter().any(|(name, _)| name.eq_ignore_ascii_case(header)) {
            hs.push((header, quote("application/json")));
        }
    }
    let headers =
        crate::resource::comma(hs.into_iter().map(|(n, v)| format!("[{},{}]", quote(n), v)));
    let body = if !has_body {
        "''".into()
    } else {
        let start = plan.sources[f.source.0 as usize].params.start as usize;
        let fields = names
            .iter()
            .enumerate()
            .filter(|(_, name)| plan.fetch_body_carries(f, name))
            .map(|(i, &name)| (i, (name, plan.source_params[start + i].ty)));
        encode_object(plan, fields, "args", 0)?
    };
    let body = if matches!(body_kind, Carrier::GraphqlBody) {
        let document = serde_json::to_string(plan.str(f.document)).unwrap();
        let head = quote(&format!(r#"{{"query":{document},"variables":"#));
        format!("{head}+{body}+'}}'")
    } else {
        body
    };
    let mut url = template(plan.str(f.url), &names, true)?;
    if plan.str(f.origin) == exact_plan::Plan::SERVING_ORIGIN {
        // Resolve against the document origin even when markup supplies a different base URL.
        let message = quote(exact_plan::Plan::MISSING_SERVING_ORIGIN);
        // A routed send can share the formatter defined in the early request script.
        let cause = pick(!plan.mutation_failures.is_empty(), ",{cause:'refused'}");
        url = format!("((path)=>{{const origin=globalThis.origin;if(!origin?.startsWith('https://')&&!origin?.startsWith('http://'))throw Error({message}{cause});return new URL(origin+path).href}})({url})");
    }
    Ok(format!(
        "args=>({{method:{},url:{url},body:{body},headers:$headers([{headers}])}})",
        quote(plan.str(f.method)),
    ))
}

pub(crate) fn constant(plan: &Plan, slot: &exact_plan::SlotsRow) -> bool {
    use exact_plan::Opcode::*;
    exact_plan::bytecode::instructions(plan.code(slot.init)).all(|i| {
        i.is_ok_and(|i| {
            matches!(
                i.op,
                Bool | Number
                    | Str
                    | None
                    | Some
                    | List
                    | Record
                    | Unit
                    | Return
                    | BindLocal
                    | LoadLocal
                    | DropLocal
                    | Field
            )
        })
    })
}
pub(crate) fn delayed(plan: &Plan, slot: &exact_plan::SlotsRow) -> bool {
    (slot.owner.is_some() || slot.late) && !constant(plan, slot)
}
fn state<'a>(plan: &'a Plan, index: u32) -> Checked<&'a exact_plan::SlotsRow> {
    use exact_plan::Opcode::*;
    #[cfg(test)]
    crate::census::record_visit(&plan.facts.publication_work.initializer_visits);
    let slot = plan
        .slots
        .get(index as usize)
        .ok_or("initializer slot is absent")?;
    if slot.persist && slot.owner.is_some() {
        return Err(crate::list_maximum::without_carrier(
            plan,
            slot.ty,
            plan.str(slot.name),
            "source persisted state needs a session persistence carrier; remove persist",
        ));
    }
    for instruction in exact_plan::bytecode::instructions(plan.code(slot.init)) {
        let i = instruction.map_err(|e| format!("source state initializer instruction: {e:?}"))?;
        let allowed = match i.op {
            LoadSlot => {
                ((slot.late || slot.owner.is_some())
                    && plan.slots[i.args[0] as usize].owner.is_none()
                    && !plan.slots[i.args[0] as usize].late)
                    || i.args[0] < index as u64
                    || plan.router.is_some_and(|r| r.0 as u64 == i.args[0])
            }
            LoadResource => slot.owner.is_some() || slot.late,
            LoadItem | LoadBound | LoadIndex => slot.owner.is_some(),
            // A validated arithmetic body can read only the arguments checked here.
            CallFn => true,
            Call => exact_plan::Stdlib::from_wire(i.args[0] as u8).is_some_and(|f| {
                matches!(
                    crate::expr::function(f),
                    crate::expr::Disposition::Lowered(_) | crate::expr::Disposition::Elsewhere(_)
                )
            }),
            op => matches!(
                crate::expr::opcode(op),
                crate::expr::Disposition::Lowered(_)
            ),
        };
        if !allowed {
            let read = match i.op {
                LoadSlot => format!(
                    "reads state `{}`",
                    plan.str(plan.slots[i.args[0] as usize].name)
                ),
                LoadResource => format!(
                    "reads source `{}`",
                    plan.str(plan.resources[i.args[0] as usize].source)
                ),
                op => format!("uses {op:?}"),
            };
            return Err(format!("source state initializer `{}` {read} before its input is available; read earlier state, route inputs, or a resource in an activated component", plan.str(slot.name)));
        }
    }
    Ok(slot)
}
pub(crate) fn initial(plan: &Plan, id: u32, census: &mut crate::census::Census) -> String {
    let site = format!("slot:{id}");
    match state(plan, id) {
        Err(why) => {
            census.refuse(site, why);
            "null".into()
        }
        Ok(slot) if delayed(plan, slot) => "null".into(),
        Ok(slot) => crate::list_maximum::admit(
            plan,
            slot.ty,
            census.expression(plan, slot.init, &crate::expr::Scope::default(), &site),
            plan.str(slot.name),
        ),
    }
}
pub(crate) fn root_initializers(plan: &Plan, census: &mut crate::census::Census) -> Option<String> {
    let body = crate::resource::slots(plan)
        .iter()
        .enumerate()
        .filter_map(|(i, id)| {
            let slot = &plan.slots[*id as usize];
            (slot.owner.is_none() && delayed(plan, slot)).then(|| {
                let value = census.expression(
                    plan,
                    slot.init,
                    &crate::expr::Scope::default(),
                    &format!("slot:{id}"),
                );
                let value = crate::list_maximum::admit(plan, slot.ty, value, plan.str(slot.name));
                format!("s{i}={value};")
            })
        })
        .collect::<String>();
    (!body.is_empty()).then(|| {
        format!("let initialized=false;function initialize(){{if(!initialized){{{body}initialized=true;}}}}")
    })
}

#[cfg(test)]
mod request_tests {
    include!("../tests/sources-carriers/mod.rs");
}

pub(crate) fn gates(plan: &Plan, row: &exact_plan::ResourcesRow) -> Checked<Vec<String>> {
    row.gate
        .iter()
        .map(|a| request_expr(plan, plan.arg(a).expr))
        .collect()
}

/// Outside a route's existing input mechanism, changing request arguments
/// still needs an input identity; immutable state is a constant argument here.
pub(crate) fn arguments(plan: &Plan, row: &exact_plan::ResourcesRow) -> Checked<String> {
    if plan.resource_pages.is_empty() && !crate::routes::enabled(plan) && !keyed(plan) {
        let written = crate::active::writable(plan);
        for arg in row.args.iter() {
            if crate::active::access(plan, plan.arg(arg).expr, exact_plan::Opcode::LoadSlot)
                .iter()
                .any(|s| written.contains(s))
            {
                return Err("resource changing arguments need request input identity; use a constant argument or a routed resource".into());
            }
        }
    }
    row.args
        .iter()
        .map(|a| request_expr(plan, plan.arg(a).expr))
        .collect::<Checked<Vec<_>>>()
        .map(|v| v.join(","))
}

/// Admission is independent for each resource feature; the row type and a
/// constant placeholder already have the source table's representation.
pub(crate) fn resource(plan: &Plan, row: &exact_plan::ResourcesRow) -> Checked<String> {
    for (unsupported, why) in [
        (
            row.placeholder.is_some(),
            "resource placeholder source needs synchronous placeholder delivery; use a constant else empty value",
        ),
        (
            row.reader,
            "resource reader needs streaming delivery; use a one-shot source",
        ),
        // A declared source's `keep` is a native host's kept image (LLP 1162.000 D2): a
        // page's boot neither seeds nor forgets it, so the web lowers it as nothing.
        (
            row.keep && plan.fetch_named(plan.str(row.source)).is_none(),
            "resource keep needs a session kept-answer store; remove keep",
        ),
        (
            row.initial.len != 0,
            "resource initial needs baked-answer argument identity; use a constant else empty value",
        ),
    ] {
        if unsupported {
            return Err(crate::list_maximum::without_carrier(
                plan, row.ty, plan.str(row.name), why,
            ));
        }
    }
    value(
        &exact_plan_analysis::resource_placeholder(plan, row, &[], false)
            .ok_or("resource placeholder has no source value representation")?,
    )
}
pub(crate) fn value(v: &exact_plan::Value) -> Checked<String> {
    super::js_value::script_value::<true>(v)
}

/// A standalone read with a state-dependent argument has one stable member.
/// Its argument signature retires an outstanding reply when the input changes.
pub(crate) fn keyed(plan: &Plan) -> bool {
    *plan.facts.keyed_resources.get_or_init(|| {
        plan.resources.iter().any(|row| {
            if !row.each.is_empty() {
                return true;
            }
            if plan.router.is_some() || !plan.resource_pages.is_empty() || row.args.is_empty() {
                return false;
            }
            let Some(fetch) = plan.fetch_named(plan.str(row.source)) else {
                return false;
            };
            // The compact URL emitter substitutes literals at publication. Carried
            // requests already format immutable arguments at the time of the request.
            let literal_url = !carried(plan, fetch) && plan.str(fetch.body).is_empty();
            row.args.iter().any(|arg| {
                let code = plan.arg(arg).expr;
                crate::active::depends(plan, code)
                    || literal_url && crate::active::reads_state(plan, code)
            })
        })
    })
}

pub(crate) fn family_member(
    plan: &Plan,
    row: &exact_plan::ResourcesRow,
) -> Checked<exact_plan::ResourcesRow> {
    let mut member = row.clone();
    if !row.each.is_empty() {
        member.ty = plan
            .type_(row.ty)
            .elem
            .ok_or("resource each needs a list type")?;
        member.each = Default::default();
    }
    Ok(member)
}

pub(crate) fn fetch_index(plan: &Plan, name: &str) -> Option<usize> {
    plan.fetches
        .iter()
        .position(|f| plan.str(plan.sources[f.source.0 as usize].name) == name)
}

pub(crate) fn scalar_row(
    plan: &Plan,
    row: &exact_plan::ResourcesRow,
    direct: bool,
) -> Checked<String> {
    let initial = resource(plan, row)?;
    let source =
        fetch_index(plan, plan.str(row.source)).ok_or("resource needs a declared source")?;
    let args = arguments(plan, row)?;
    let request = if !plan.resource_pages.is_empty() {
        format!("inputs:()=>[{args}],request:args=>pageRequest({source},args)")
    } else if direct {
        format!("request:()=>sources[{source}]([{args}])")
    } else {
        format!("request:()=>requestFor({source},[{args}])")
    };
    let gates = gates(plan, row)?;
    Ok(format!(
        "{{value:{},pending:false,failed:false,failure:null,active:null,gate:{},{request},decode:v=>{},source:{},origin:{}}}",
        initial,
        crate::mutation::resource_gate(&gates, &initial),
        decode(
            plan,
            row.ty,
            &selected(plan, plan.fetches[source].pointer, "v"),
            Some(plan.str(row.name)),
        )?,
        quote(plan.str(row.source)),
        quote(plan.str(plan.fetches[source].origin))
    ))
}

pub(crate) fn keyed_row(plan: &Plan, row: &exact_plan::ResourcesRow) -> Checked<String> {
    let member = family_member(plan, row)?;
    let entries = if let Some((list, key)) = plan.resource_each(row) {
        format!(
            "{}.map(p0=>[{},p0])",
            request_expr(plan, list)?,
            request_expr(plan, key)?
        )
    } else {
        "[[\"\",undefined]]".into()
    };
    let initial = resource(plan, &member)?;
    let (args, carrier, input, origin) = if crate::app_data::esm::resource(plan, row) {
        (
            crate::app_data::esm::arguments(plan, row)?,
            "appMember:true".to_owned(),
            "v".to_owned(),
            String::new(),
        )
    } else {
        let source =
            fetch_index(plan, plan.str(row.source)).ok_or("resource needs a declared source")?;
        if plan.fetches[source].params.len != row.args.len {
            return Err("resource source argument count".into());
        }
        let args = arguments(plan, row)?;
        let request = choose(plan.resource_pages.is_empty(), "requestFor", "pageRequest");
        (
            args,
            format!("request:args=>{request}({source},args)"),
            selected(plan, plan.fetches[source].pointer, "v"),
            format!(",origin:{}", quote(plan.str(plan.fetches[source].origin))),
        )
    };
    let gate = crate::mutation::keyed_gate(&gates(plan, row)?);
    Ok(format!(
        "{{each:{},entries:()=>{entries},members:[],initial:()=>{initial},value:{},pending:false,failed:false,failure:null,gate:{gate},args:p0=>[{args}],{carrier},decode:v=>{},source:{}{origin}}}",
        !row.each.is_empty(),
        choose(row.each.is_empty(), initial.as_str(), "[]"),
        decode(
            plan,
            member.ty,
            &input,
            Some(plan.str(row.name))
        )?,
        quote(plan.str(row.source))
    ))
}

#[cfg(test)]
#[path = "sources_viewport_tests.rs"]
mod viewport_tests;

#[cfg(test)]
#[test]
fn page_source_decoder_refuses_unknown_checked_enum_members() {
    let source = r#"type Reply = {
  status: enum<"open", "closed">,
  verified: bool,
}

source getReply() -> Reply:
  url "https://sources.example/reply"

component App:
  resource reply = getReply() as shape Reply
  view:
    text reply.status
"#;
    let compiled = contract::compile(source).unwrap();
    let plan = Plan::new(&compiled);
    assert!(extended(&plan));
    let ty = plan.resources[0].ty;
    let status = plan.fields[plan.type_(ty).fields.iter().next().unwrap().0 as usize].ty;
    assert!(exact_plan::Value::str("open").conforms(&compiled, status));
    assert!(!exact_plan::Value::str("outside").conforms(&compiled, status));
    for status in ["\"outside\"", "42"] {
        let answer = exact_data_seam::Outcome::Response(exact_data_seam::Response {
            status: 200,
            headers: vec![],
            body: format!("{{\"status\":{status},\"verified\":true}}").into_bytes(),
        });
        let error =
            exact_data_seam::fetches::decode_source_reply(&compiled, ty, "getReply", answer)
                .unwrap_err();
        assert!(
            matches!(error, exact_data_seam::DataError::Failed(code, _, _) if code.name() == "shape"),
            "{error:?}"
        );
    }
    let decoder = decode(&plan, ty, "answer", Some("reply")).unwrap();
    let script = format!(
        "{}\nconst decode = answer => {decoder};
        const good = decode({{status:'open',verified:true}});
        if(good[0]!=='open' || good[1]!==true) throw Error('control did not decode');
        for(const status of ['outside',42]) {{
            let refused=false;
            try {{
                decode({{status,verified:true}});
            }} catch(error) {{
                if(!error.message.includes('status')) throw error;
                refused=true;
            }}
            if(!refused)throw Error('accepted an invalid enum member: '+status);
        }}
        ",
        helpers(&plan)
    );
    let output = std::process::Command::new("bun")
        .args(["-e", &script])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
