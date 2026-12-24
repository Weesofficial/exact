//! Reads over `live` sources ask again on their own (LLP 1016.004).
use crate::{events::Template, plan::Plan, resource::sources};

fn reads(plan: &Plan) -> Vec<usize> {
    let rows = plan.resources.iter().enumerate();
    let live = |name| (plan.fetch_named(name)).is_some_and(|fetch| plan.is_live(fetch.source));
    rows.filter(|(_, row)| live(plan.str(row.source)))
        .map(|(index, _)| index)
        .collect()
}

pub(crate) fn enabled(plan: &Plan) -> bool {
    plan.has_live_sources() && !reads(plan).is_empty()
}

pub(crate) fn wire(plan: &Plan, mut runtime: String) -> Result<String, String> {
    if !enabled(plan) {
        return Ok(runtime);
    }
    runtime.after("const wanted=[", "...feedAsks(),")?;
    const UNCHANGED: &str = "if(!answer)return verdict='Accepted';";
    const REFUSED: &str = "if(result==='CommitRefused')feedRefused(entry);";
    if crate::admission::auth::declared(plan) {
        runtime.patch(
            "const answer=decodeReply(entry,reply),request=entry.request;",
            &format!("const answer=feedAnswer(entry,reply),request=entry.request;{UNCHANGED}"),
        )?;
        runtime.patch(
            "const result=turn(apply(answer));",
            &format!("const result=turn(apply(answer));{REFUSED}"),
        )?;
    } else {
        runtime.patch(
            "const result=turn(apply(decodeReply(entry,reply)));",
            &format!(
                "const answer=feedAnswer(entry,reply);{UNCHANGED}const result=turn(apply(answer));{REFUSED}"
            ),
        )?;
    }
    let request = if !plan.resource_pages.is_empty() {
        "row.request(row.identity)"
    } else if sources::keyed(plan) {
        "row.request(JSON.parse(row.signature))"
    } else {
        "row.request()"
    };
    let writes = !plan.mutations.is_empty();
    let script = crate::routes::select_template(include_str!("live_reads.js"), "writes", writes);
    let script = script
        .replace("/*request*/", request)
        .replace("/*live*/", &crate::resource::comma(reads(plan)));
    runtime.push_str(&crate::events::compact_script(&script));
    Ok(runtime)
}
