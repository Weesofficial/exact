//! Localized texts on the web (LLP 1060). The locale slot changes only once
//! the selected table is available, and the document's language follows it.
use crate::control_emission::{choose, pick};
use crate::resource::{comma, quote};
use crate::{census::Census, events::Template, plan::Plan};
use exact_plan::LocalesRow;
use std::collections::BTreeMap;

const DIR: &str = "exact-texts";

// The compiler bakes only keys used by runtime calls. A clock alone can
// select locale names without contributing any messages.
pub(crate) fn enabled(plan: &Plan) -> bool {
    !plan.texts.is_empty()
}

pub(crate) fn document<'a>(plan: &'a Plan, declared: Option<&'a str>) -> (&'a str, bool) {
    let base = plan.locales.first();
    let tag = declared.unwrap_or_else(|| base.map_or("en", |row| plan.str(row.name)));
    (tag, base.is_some_and(|row| row.rtl))
}

/// Whether the page can need the table of a language other than its base.
pub(crate) fn loads(plan: &Plan) -> bool {
    plan.locales.len() > 1 && slot(plan).is_some()
}

fn slot(plan: &Plan) -> Option<usize> {
    let locale = plan.locale.filter(|_| enabled(plan))?;
    crate::resource::slots(plan)
        .iter()
        .position(|&id| id == locale.0)
}

fn reads_locale(plan: &Plan) -> bool {
    crate::wall_time::reads(plan).contains("resolvedLocale")
}

pub(crate) fn clock_slot(plan: &Plan) -> Option<usize> {
    slot(plan).filter(|_| reads_locale(plan))
}

/// The enclosing history write can still refuse a departing field's turn.
pub(crate) fn commit(plan: &Plan, runtime: &mut String) -> Result<(), String> {
    if plan.locales.len() < 2 {
        return Ok(());
    }
    let (previous, current) = if let Some(i) = slot(plan) {
        let slots = pick(plan.facts.cold_region.is_none(), ".slots");
        (format!("saved{slots}[{i}]"), format!("s{i}"))
    } else if reads_locale(plan) {
        (
            "$textsLocale(saved.resources)".into(),
            "$textsLocale(resources)".into(),
        )
    } else {
        return Ok(());
    };
    let outer = pick(plan.facts.route_blur.get(), "!routeBlur.field&&");
    runtime.before(
        "/*events.commit*/",
        &format!("if(saved&&{outer}{previous}!=={current})$textsShown({current});"),
    )
}

/// Try the longest catalog names first. A trailing hyphen on both tags
/// lets one prefix check cover exact matches and whole subtags.
pub(crate) fn lookup(plan: &Plan) -> String {
    let choice = choose(
        crate::commands::selected(plan).locale,
        "$textsChoice?[$textsChoice]:",
        "",
    );
    let mut tags: Vec<_> = plan.locales.iter().map(|row| plan.str(row.name)).collect();
    let base = quote(tags[0]);
    tags.sort_by_key(|tag| std::cmp::Reverse(tag.len()));
    format!(
        concat!(
            "const p=navigator.languages;let resolved={base};",
            "for(let t of {choice}p?.length?p:[navigator.language])",
            "if(typeof t=='string'&&t.length<=64&&/^[a-z0-9]+(-[a-z0-9]+)*$/i.test(t)){{",
            "t=t.toLowerCase()+'-';",
            "const k=[{tags}].find(k=>t.startsWith(k.toLowerCase()+'-'));",
            "if(k){{resolved=k;break}}}}"
        ),
        choice = choice,
        base = base,
        tags = comma(tags.into_iter().map(quote)),
    )
}

fn shown(plan: &Plan, census: &Census, picker: bool) -> String {
    let base = plan.str(plan.locales[0].name);
    let (lang, _) = document(plan, census.lang.as_deref().filter(|_| !picker));
    let tag = if lang == base {
        "l".into()
    } else {
        format!("l==={}?{}:l", quote(base), quote(lang))
    };
    let inside = census.fragment.is_some() || census.embed.is_some();
    let mount = "r instanceof ShadowRoot?r.host:r";
    let node = choose(inside, mount, "document.documentElement");
    let mut js = format!("function $textsShown(l){{const n={node};n.lang={tag};");
    let rtl = plan.locales.iter().filter(|row| row.rtl);
    let tags = comma(rtl.map(|row| quote(plan.str(row.name))));
    if !tags.is_empty() {
        js.push_str(&format!("n.dir=[{tags}].includes(l)?'rtl':'ltr';"));
    } else if inside {
        js.push_str("n.dir='ltr';");
    }
    js.push('}');
    if inside {
        js.push_str(&format!("$textsShown({});", quote(base)));
    }
    js
}

fn table(plan: &Plan, row: &LocalesRow) -> String {
    let texts = &plan.texts[row.texts.start as usize..][..row.texts.len as usize];
    let table: BTreeMap<_, _> = texts
        .iter()
        .map(|t| (plan.str(t.key), plan.str(t.text)))
        .collect();
    serde_json::to_string(&table).unwrap()
}

pub(crate) fn assets(plan: &Plan, assets: &mut BTreeMap<String, Vec<u8>>) {
    if !enabled(plan) {
        return;
    }
    for row in plan.locales.iter().skip(1) {
        let name = format!("{DIR}/{}.json", plan.str(row.name));
        assets.insert(name, table(plan, row).into_bytes());
    }
}

fn messages(plan: &Plan, js: &mut String) {
    let base = &plan.locales[0];
    let escapes = plan
        .texts
        .iter()
        .any(|row| plan.str(row.text).contains('\\'));
    // JSON.parse preserves every catalog key, including "__proto__".
    js.push_str(&format!(
        "const $baseTexts=JSON.parse({}),$texts={{[{}]:$baseTexts}};",
        quote(&table(plan, base)),
        quote(plan.str(base.name)),
    ));
    js.push_str("function $t(l,k,a){const t=$texts[l],s=Object.hasOwn(t,k)?t[k]:$baseTexts[k];");
    if plan.texts.iter().any(|row| {
        exact_plan::strings::placeholders(plan.str(row.text))
            .next()
            .is_some()
    }) {
        crate::expr::Helper::CheckedJoin.require(plan);
        // Validation leaves only escaped literals and named variables. Bound
        // repeated substitutions before allocating the expanded message.
        js.push_str("if(a.length){const parts=s.split(/(");
        js.push_if(escapes, r"\\.|");
        js.push_str(concat!(
            "{[^}]+})/g),args=Object.create(null);",
            "for(let i=0;i<a.length;i+=2)args[a[i]]=a[i+1];",
            "for(let i=1;i<parts.length;i+=2){const p=parts[i];parts[i]=",
        ));
        js.push_if(escapes, r"p[0]==='\\'?p[1]:");
        js.push_str(r"args[p.match(/[\w-]+/)[0]]??p;}");
        js.push_str(&format!(
            "return $checkedJoin(parts,'',{});}}",
            exact_plan::strings::MAX_STRING
        ));
    }
    js.push_str(choose(
        escapes,
        r"return s.replace(/\\(.)/g,'$1');}",
        "return s;}",
    ));
}

// A clock behind a closed gate keeps its previous answer. Wait until at
// least one clock can publish the selected language.
fn clock_gate(plan: &Plan) -> String {
    let mut enabled = Vec::new();
    for (i, row) in plan.resources.iter().enumerate() {
        if plan.str(row.source) != crate::wall_time::SOURCE {
            continue;
        }
        if row.gate.is_empty() {
            return String::new();
        }
        enabled.push(format!("resources[{i}].enabled"));
    }
    format!("if({})", enabled.join("||"))
}

pub(crate) fn prepare(plan: &Plan, runtime: &mut String) -> Result<(), String> {
    let Some(i) = clock_slot(plan) else {
        return Ok(());
    };
    // Route guards can read t(). Only a gated clock needs to wait for
    // the resource sweep to know whether it has opened in this turn.
    let gate = clock_gate(plan);
    let at = if gate.is_empty() {
        "/*guard.enforce*/"
    } else {
        "/*clock.prepare*/"
    };
    runtime.before(at, &format!("{gate}s{i}=$textsReady;"))
}

// A routed turn can wait for a view module and run again. Publish the
// document language only on the turn that accepts the corresponding view.
pub(crate) fn publish(plan: &Plan, turn: &mut String) -> Result<(), String> {
    let clock = reads_locale(plan);
    if !clock && !loads(plan) {
        return Ok(());
    }
    let mut accept = if clock && slot(plan).is_none() {
        clock_gate(plan)
    } else {
        String::new()
    };
    let shown = slot(plan).map_or_else(|| "$textsReady".into(), |i| format!("s{i}"));
    let outer = pick(plan.facts.route_blur.get(), "!routeBlur.field&&");
    accept.push_str(&format!(
        "if({outer}document.documentElement.lang!=={shown})$textsShown({shown});"
    ));
    if !clock {
        // Retry a refused table after the next successful action. Keep that
        // action independent so a bad translation cannot block other input.
        accept.push_str(&format!("if({shown}!==$wanted&&$texts[$wanted]&&!commands.some(([f])=>f===$textsKeep))$textsSelect();"));
    }
    turn.after("if(result==='Accepted'){", &accept)
}

pub(crate) fn runtime(plan: &Plan, census: &Census) -> Result<String, String> {
    let slot = slot(plan);
    let picker = crate::commands::selected(plan).locale;
    if slot.is_none() && !picker {
        if plan.locales.len() < 2 || !reads_locale(plan) {
            return Ok(String::new());
        }
        // All enabled clocks share a sample. With none, keep the base language.
        let mut js = shown(plan, census, picker);
        js.push_str("const $textsLocale=rows=>");
        for (i, row) in plan.resources.iter().enumerate() {
            if plan.str(row.source) == crate::wall_time::SOURCE {
                if let Some(field) = plan.field_index(row.ty, "resolvedLocale") {
                    js.push_str(&format!("rows[{i}].enabled&&rows[{i}].value[{field}]||"));
                }
            }
        }
        js.push_str(&quote(plan.str(plan.locales[0].name)));
        js.push(';');
        return Ok(js);
    }
    let mut js = String::new();
    if picker {
        let id = census
            .app_id
            .as_deref()
            .filter(|s| !s.is_empty())
            .ok_or("setLocale needs app.id in app.json")?;
        let key = quote(&format!("exact:locale:{id}"));
        js.push_str(&format!("const $textsKey={key};"));
        js.push_str(include_str!("locale.js"));
    }
    if slot.is_some() {
        messages(plan, &mut js);
    }
    let clock = reads_locale(plan);
    if clock {
        let base = quote(plan.str(plan.locales[0].name));
        js.push_str(&format!("let $textsReady={base};"));
    }
    if plan.locales.len() == 1 && !picker {
        return Ok(js);
    }
    js.push_str(&shown(plan, census, picker));
    let lookup = lookup(plan);
    if let Some(slot) = slot.filter(|_| plan.locales.len() > 1) {
        let (current, apply) = if clock {
            (
                "$textsReady".to_owned(),
                "$textsReady=l;platformSample(true);".to_owned(),
            )
        } else if picker {
            (
                format!("s{slot}"),
                format!("turn(()=>{{if($wanted===l)write({slot},l);}});"),
            )
        } else {
            (format!("s{slot}"), format!("turn(()=>write({slot},l));"))
        };
        // A catalog is always an object. A null entry marks its pending
        // fetch until it completes or a failure makes the tag retryable.
        js.push_str(&format!(
            concat!(
                "let $wanted;",
                "async function $textsSelect(){{if(hidden||!r.isConnected)return;",
                "{lookup}const l=$wanted=resolved;",
                "if($texts[l]===null)return;if(!$texts[l]){{$texts[l]=null;",
                "try{{const res=await fetch('/{dir}/'+l+'.json');",
                "if(!res.ok)throw Error(res.status);$texts[l]=await res.json();}}",
                "catch(error){{delete $texts[l];console.error('Exact texts did not load',l,error);return;}}}}",
                "if($wanted===l&&!hidden&&r.isConnected&&{current}!==l){{{apply}}}"
            ),
            lookup = lookup,
            dir = DIR,
            current = current,
            apply = apply
        ));
    } else {
        js.push_str(&format!(
            "function $textsSelect(){{if(hidden||!r.isConnected)return;{lookup}const l=resolved;"
        ));
        if clock {
            js.push_str("if($textsReady!==l){$textsReady=l;platformSample(true);}");
        } else {
            js.push_str("if(document.documentElement.lang!==l)$textsShown(l);");
        }
    }
    js.push('}');
    js.push_if(plan.facts.development, "if(!globalThis.exactSessionCold){");
    js.push_str(concat!(
        "queueMicrotask($textsSelect);addEventListener('languagechange',$textsSelect);",
        "r.addEventListener('exact-retire',()=>removeEventListener('languagechange',$textsSelect),{once:true});"
    ));
    js.push_if(plan.facts.development, "}");
    Ok(js)
}

#[cfg(test)]
#[path = "texts_tests.rs"]
mod tests;
