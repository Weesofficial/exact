//! Private `RouterContext` verb dispatch, location sanitization, and shape helpers.

use super::{invalid, Reads, RouterContext};
use crate::RunnerError;
use exact_plan::{Plan, Stdlib, TypeKind, TypesId, Value};
use exact_route::{Entry, Router};

impl RouterContext {
    /// Whether a carried router's tabs are the table's: every declared tab
    /// in order, or, launched rooted, some of them in order.
    pub(super) fn carries_tabs(&self, old: &Router) -> bool {
        let declared = self.table.tab_names();
        let carried = old.tabs.iter().map(|t| t.name.as_str());
        if !self.rooted {
            return carried.eq(declared);
        }
        let mut rest = declared.into_iter();
        !old.tabs.is_empty() && carried.into_iter().all(|name| rest.any(|d| d == name))
    }

    pub(super) fn refuse_once(&self, intent: &str, message: &str) {
        // @ref LLP 1035.001 D6 / LLP 1038 D4 — settlement may retry a read;
        // each distinct refused intent is journaled once in this commit.
        let line = format!("router {intent} refused: {message}");
        let mut lines = self.refusals.borrow_mut();
        if !lines.contains(&line) {
            lines.push(line);
        }
    }

    /// Strips any `_exact_share` parameter unless it matches the single token
    /// currently admitted by a cold launch or warm inbox claim (LLP 1133.024 D3).
    pub(super) fn sanitize_location(&self, location: &str) -> String {
        let admitted = self.admitting_share_token.borrow();
        crate::share_in::sanitize_share_id_param(location, |token| {
            admitted.as_deref() == Some(token)
        })
    }

    /// Finds the visit id in `router` carrying `_exact_share == token`, preferring
    /// the selected top entry if present, otherwise the highest visit id.
    pub(super) fn find_share_visit(router: &Router, token: &str) -> Option<u64> {
        if let Some(top) = exact_route::top(router) {
            if exact_route::search_param(top, crate::share_in::SHARE_ID_PARAM) == token {
                return Some(top.id);
            }
        }
        router
            .tabs
            .iter()
            .flat_map(|t| &t.stack)
            .filter(|e| exact_route::search_param(e, crate::share_in::SHARE_ID_PARAM) == token)
            .map(|e| e.id)
            .max()
    }

    /// Removes any share visit, UUID binding, and file token whose visit is no longer
    /// reachable in `router` (e.g. after an incompatible route-table reload drops the route).
    pub(super) fn prune_unreachable_shares(&self, router: &Router) {
        let reachable = |token: &str, bound_id: u64| {
            router.tabs.iter().flat_map(|t| &t.stack).any(|e| {
                e.id == bound_id
                    && exact_route::search_param(e, crate::share_in::SHARE_ID_PARAM) == token
            })
        };
        let stale: Vec<String> = self
            .share_visits
            .borrow()
            .iter()
            .filter(|(tok, id)| !reachable(tok, **id))
            .map(|(tok, _)| tok.clone())
            .collect();
        for tok in stale {
            self.share_visits.borrow_mut().remove(&tok);
            if let Some(uuid) = self.share_ids.borrow_mut().remove(&tok) {
                if let Some(ftoks) = self.share_file_tokens.borrow_mut().remove(&uuid) {
                    let mut shared = self.shared.borrow_mut();
                    for ft in ftoks {
                        shared.remove(&ft);
                    }
                }
            }
        }
    }

    /// Whether `uuid` is still bound to a launch token whose visit exists in the committed router.
    pub(super) fn has_live_share_uuid_ctx(&self, uuid: &str) -> bool {
        let tokens: Vec<String> = self
            .share_ids
            .borrow()
            .iter()
            .filter_map(|(tok, u)| (u == uuid).then_some(tok.clone()))
            .collect();
        tokens
            .iter()
            .any(|tok| super::Routing::has_share_visit(self, tok))
    }

    /// The launch location, after the visits a reloaded web page's Back returns
    /// to, one per line, oldest first (host/web/wasm/boot.js `launchVisits`; the
    /// JS target's `launch`, host/web-js/router.js). Those that still match are
    /// beneath it, as `go` to each in turn leaves them, so the browser's Back
    /// pops to the visit beneath (#527). A rooted launch and a refused one keep
    /// the location alone.
    pub(super) fn launch(&self, launch: &str) -> Result<Router, RunnerError> {
        let mut visits: Vec<String> = launch
            .split('\n')
            .map(|v| self.sanitize_location(v))
            .collect();
        let location = visits.pop().unwrap_or_default();
        let start = if self.rooted {
            Router::launch_rooted
        } else {
            Router::launch
        };
        let (r, refusal) = start(&self.table, &location);
        if refusal.is_none() && !self.rooted {
            let mut before = visits
                .into_iter()
                .filter(|v| Router::launch(&self.table, v).1.is_none());
            if let Some(first) = before.next() {
                let r = before
                    .chain([location])
                    .fold(Router::launch(&self.table, &first).0, |r, v| {
                        exact_route::go(&self.table, r, &v).0
                    });
                return Ok(r);
            }
        }
        match refusal {
            None => Ok(r),
            Some(reason) => {
                self.refuse_once("launch", &reason.message);
                let (r, refusal) = start(&self.table, "/");
                if let Some(reason) = refusal {
                    return Err(invalid(reason.message));
                }
                Ok(r)
            }
        }
    }

    pub(super) fn call_verb(&self, plan: &Plan, f: Stdlib, args: &[Value]) -> Option<Value> {
        let first = args.first()?;
        if f == Stdlib::Fragment {
            if !first.conforms(plan, self.entry_ty) {
                return None;
            }
            return Some(Value::str(&self.entry(first)?.fragment));
        }
        if f == Stdlib::SearchParam {
            if !first.conforms(plan, self.entry_ty) {
                return None;
            }
            return Some(Value::str(&exact_route::search_param(
                &self.entry(first)?,
                args.get(1)?.as_str()?,
            )));
        }
        if f == Stdlib::SharedFiles {
            if !first.conforms(plan, self.entry_ty) {
                return None;
            }
            let name = args.get(1)?.as_str()?;
            let token = exact_route::search_param(&self.entry(first)?, name);
            return Some(match self.shared.borrow().get(&token) {
                Some(files) => files.clone(),
                None => {
                    if !token.is_empty() {
                        self.refuse_once(
                            "sharedFiles",
                            &format!("no share under `{name}` this launch"),
                        );
                    }
                    crate::share_in::SharedFiles::default().value()
                }
            });
        }
        if f == Stdlib::ShareId {
            if !first.conforms(plan, self.entry_ty) {
                return None;
            }
            let entry = self.entry(first)?;
            let token = exact_route::search_param(&entry, crate::share_in::SHARE_ID_PARAM);
            let admitted_now =
                self.admitting_share_token.borrow().as_deref() == Some(token.as_str());
            let bound = self.share_visits.borrow().get(&token).copied() == Some(entry.id);
            if !admitted_now && !bound {
                return Some(Value::str(""));
            }
            return Some(Value::str(
                self.share_ids
                    .borrow()
                    .get(&token)
                    .map_or("", String::as_str),
            ));
        }
        let mut reads = self.reads.borrow_mut();
        let reads = match &mut *reads {
            Some(reads) if crate::compare::same(&reads.value, first) => reads,
            slot => {
                if !first.conforms(plan, self.router_ty) {
                    return None;
                }
                slot.insert(Reads {
                    value: first.clone(),
                    router: self.router(first)?,
                    stack: None,
                    top: None,
                })
            }
        };
        let arg = || args.get(1)?.as_str();
        match f {
            Stdlib::Stack => {
                return Some(
                    reads
                        .stack
                        .get_or_insert_with(|| {
                            Value::list(
                                exact_route::stack(&reads.router)
                                    .iter()
                                    .map(|e| self.entry_value(e))
                                    .collect(),
                            )
                        })
                        .clone(),
                )
            }
            Stdlib::Top => {
                if reads.top.is_none() {
                    reads.top = Some(self.entry_value(exact_route::top(&reads.router)?));
                }
                return reads.top.clone();
            }
            Stdlib::Depth => return Some(Value::Number(exact_route::depth(&reads.router) as f64)),
            Stdlib::Params => {
                return Some(Value::list(
                    exact_route::params(&reads.router, arg()?)
                        .into_iter()
                        .map(Value::str)
                        .collect(),
                ))
            }
            _ => {}
        }
        let r = reads.router.clone();
        let sanitized = match f {
            Stdlib::Open | Stdlib::Push | Stdlib::Replace | Stdlib::Go => {
                Some(self.sanitize_location(arg()?))
            }
            _ => None,
        };
        let (after, refusal) = match f {
            Stdlib::Open => exact_route::open(&self.table, r, sanitized.as_deref()?),
            Stdlib::Push => exact_route::push(&self.table, r, sanitized.as_deref()?),
            Stdlib::Replace => exact_route::replace(&self.table, r, sanitized.as_deref()?),
            Stdlib::Back => exact_route::back(&self.table, r),
            Stdlib::Select => exact_route::select(&self.table, r, arg()?),
            Stdlib::Go => exact_route::go(&self.table, r, sanitized.as_deref()?),
            _ => return None,
        };
        if let Some(reason) = refusal {
            self.refuse_once(f.name(), &reason.message);
            return Some(first.clone());
        }
        let value = self.value(&after);
        if f != Stdlib::Back
            && f != Stdlib::Select
            && !exact_route::fragment_of(sanitized.as_deref().unwrap_or_default()).is_empty()
        {
            if let Some(top) = exact_route::top(&after) {
                let navigation = (value.clone(), top.id, top.fragment.clone());
                self.navigations.borrow_mut().push(navigation);
            }
        }
        Some(value)
    }

    /// Whether the router was assigned `value`, a navigation to `top` by a
    /// location with its fragment, in the commit being made.
    pub(super) fn activates(&self, value: &Value, top: &Entry) -> bool {
        (self.navigations.borrow().iter()).any(|(v, id, fragment)| {
            crate::compare::same(v, value) && *id == top.id && *fragment == top.fragment
        })
    }
}

pub(super) fn shape(
    plan: &Plan,
    ty: TypesId,
    name: &str,
    names: &[&str],
) -> Result<Vec<TypesId>, RunnerError> {
    let row = plan.type_(ty);
    if row.kind != TypeKind::Record
        || plan.str(row.name) != name
        || row.fields.len as usize != names.len()
    {
        return Err(invalid(format!("expected {name} shape")));
    }
    row.fields
        .iter()
        .zip(names)
        .map(|(f, name)| {
            let field = plan.field(f);
            if plan.str(field.name) != *name {
                return Err(invalid(format!("expected {name} field in declared order")));
            }
            Ok(field.ty)
        })
        .collect()
}

pub(super) fn primitive(plan: &Plan, ty: TypesId, kind: TypeKind) -> Result<(), RunnerError> {
    if plan.type_(ty).kind == kind {
        Ok(())
    } else {
        Err(invalid(format!("expected {} field", kind.name())))
    }
}

pub(super) fn element(plan: &Plan, ty: TypesId) -> Result<TypesId, RunnerError> {
    primitive(plan, ty, TypeKind::List)?;
    plan.type_(ty)
        .elem
        .ok_or_else(|| invalid("list needs an element type"))
}

pub(super) fn record(v: &Value) -> Option<&[Value]> {
    let Value::Record(v) = v else { return None };
    Some(v)
}

pub(super) fn list(v: &Value) -> Option<&[Value]> {
    let Value::List(v) = v else { return None };
    Some(v)
}

pub(super) fn integer(v: &Value) -> Option<u64> {
    let n = v.as_number()?;
    (n.fract() == 0.0 && (0.0..=9_007_199_254_740_991.0).contains(&n)).then_some(n as u64)
}
