//! A candidate may commit only while its carried state and launch geometry are current.
use super::*;
impl<D: DataSource> Bridge<D> {
    pub(super) fn preparation_refusal(&mut self) -> Option<u32> {
        let candidate = self.prepared.as_ref()?;
        if candidate.module
            && !candidate.let_go
            && self.host.as_ref().is_some_and(|h| h.runner().has_pending())
        {
            return Some(self.refuse_pending());
        }
        let current = self.host.as_ref().map(Host::carry);
        let matches = match (&candidate.carried_from, &current) {
            (Some(before), Some(now)) => same_carried(before, now),
            (None, None) => true,
            _ => false,
        };
        if !matches || candidate.geometry != self.launch_layout.geometry {
            self.discard_plan();
            return Some(self.emit("{\"ops\":[],\"pending\":true}".into()));
        }
        None
    }

    /// Check all sessions in one owner job before the durable composition commit.
    pub fn check_prepared(&mut self) -> u32 {
        if self.prepared.is_none() {
            return self.prepare_error("no prepared plan");
        }
        self.preparation_refusal()
            .unwrap_or_else(|| self.emit("{\"ops\":[]}".into()))
    }
}

/// Value's language equality merges signed zeros; a reload must preserve
/// every distinction expressions can observe, including nested values.
fn same_carried(a: &exact_runner::Carried, b: &exact_runner::Carried) -> bool {
    use exact_runner::{
        compare::{equivalent, equivalent_all},
        Carried,
    };
    let Carried {
        generation,
        last_view_id,
        views,
        lists,
        epoch,
        fresh_state,
        router,
        data_revision,
        picked_count,
        shared_tokens,
        shared_claims,
        shared_visits,
        shared_ids,
        shared_file_tokens,
        keeps_answers,
        slots,
        panels,
        resources,
        waiting,
        streams,
        watched,
        store_readers,
        clock_readers,
        epoch_at_zero,
        keepers,
        read_contents,
        now_ms,
        store,
        forgot_waiting,
        // The commit shares the live fault table (`Runner::share_faults`), so
        // a fault a long poll takes meanwhile does not hold the commit back.
        faults: _,
        modes,
        uploads,
    } = a;
    generation == &b.generation
        && last_view_id == &b.last_view_id
        && views == &b.views
        && lists == &b.lists
        && epoch == &b.epoch
        && fresh_state == &b.fresh_state
        && router == &b.router
        && data_revision == &b.data_revision
        && picked_count == &b.picked_count
        && shared_claims == &b.shared_claims
        && shared_visits == &b.shared_visits
        && shared_ids == &b.shared_ids
        && shared_file_tokens == &b.shared_file_tokens
        && shared_tokens.len() == b.shared_tokens.len()
        && shared_tokens
            .iter()
            .zip(&b.shared_tokens)
            .all(|((an, av), (bn, bv))| an == bn && equivalent(av, bv))
        && keeps_answers == &b.keeps_answers
        && streams == &b.streams
        && watched == &b.watched
        && store_readers == &b.store_readers
        && clock_readers == &b.clock_readers
        && epoch_at_zero.to_bits() == b.epoch_at_zero.to_bits()
        && keepers == &b.keepers
        && read_contents == &b.read_contents
        && now_ms.to_bits() == b.now_ms.to_bits()
        && store == &b.store
        && forgot_waiting == &b.forgot_waiting
        && modes == &b.modes
        && slots.len() == b.slots.len()
        && slots
            .iter()
            .zip(&b.slots)
            .all(|((an, av), (bn, bv))| an == bn && equivalent(av, bv))
        && panels.len() == b.panels.len()
        && panels
            .iter()
            .zip(&b.panels)
            .all(|((ap, an, av), (bp, bn, bv))| ap == bp && an == bn && equivalent(av, bv))
        && resources.len() == b.resources.len()
        && resources
            .iter()
            .zip(&b.resources)
            .all(|((an, asrc, aa, av), (bn, bsrc, ba, bv))| {
                an == bn && asrc == bsrc && equivalent_all(aa, ba) && equivalent(av, bv)
            })
        && waiting.len() == b.waiting.len()
        && waiting.iter().zip(&b.waiting).all(
            |((an, asrc, aa, ad, asl), (bn, bsrc, ba, bd, bsl))| {
                an == bn && asrc == bsrc && equivalent_all(aa, ba) && ad == bd && asl == bsl
            },
        )
        && uploads.len() == b.uploads.len()
        && uploads.iter().zip(&b.uploads).all(|(a, b)| {
            use exact_runner::UploadEnd::{Answered, Failed, Sent};
            a.resource == b.resource
                && a.source == b.source
                && equivalent_all(&a.args, &b.args)
                && match (&a.end, &b.end) {
                    (Answered(av), Answered(bv)) => equivalent(av, bv),
                    (Sent(at), Sent(bt)) => at == bt,
                    (Failed(af), Failed(bf)) => af == bf,
                    _ => false,
                }
        })
}
