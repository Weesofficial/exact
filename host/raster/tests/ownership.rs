use exact_raster::*;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

const MIB: u64 = 1024 * 1024;

fn demand(view: u64, source: u64, output_mib: u64, scratch_mib: u64) -> Demand {
    let pixels = PixelSize {
        width: 256,
        height: (output_mib * 1024) as u32,
    };
    Demand {
        view: ViewKey {
            view,
            generation: 1,
        },
        key: RasterKey {
            source,
            generation: 1,
            pixels,
            variant: variant::SRGB8,
            crop: Crop::default(),
        },
        metadata: Metadata {
            natural: PixelSize {
                width: 4000,
                height: 2000,
            },
            encoded_bytes: 100,
            header_bytes: 33,
        },
        cost: DecodeCost::checked(1024, pixels.height, scratch_mib * MIB, 0).unwrap(),
        priority: Priority::Visible,
    }
}

struct Backing {
    pixels: Vec<u8>,
    _charge: AllocationCharge,
    drops: Arc<AtomicUsize>,
}
impl Drop for Backing {
    fn drop(&mut self) {
        drop(std::mem::take(&mut self.pixels));
        self.drops.fetch_add(1, Ordering::SeqCst);
    }
}
fn backing(permit: &DecodePermit, drops: &Arc<AtomicUsize>) -> Arc<Backing> {
    Arc::new(Backing {
        pixels: vec![17; permit.cost().output_bytes as usize],
        _charge: permit.allocation_charge(),
        drops: drops.clone(),
    })
}
fn complete(permit: DecodePermit, drops: &Arc<AtomicUsize>) {
    let pixels = backing(&permit, drops);
    let bytes = ResidentBytes {
        output: permit.cost().output_bytes,
        copy: 0,
    };
    assert!(permit.complete(pixels, bytes).unwrap());
}
fn total(session: &RasterSession) -> u64 {
    let s = session.stats();
    s.resident_bytes + s.reserved_bytes
}

#[test]
fn rest_retains_recent_cold_pictures_and_pressure_drops_them() {
    let gate = Gate::new();
    let session = gate.session();
    let drops = Arc::new(AtomicUsize::new(0));
    for source in 1..=3 {
        let request = session.request(demand(source, source, 2, 0)).unwrap();
        complete(gate.next_decode().unwrap(), &drops);
        drop(session.take_ready(request).unwrap());
        session.cancel(request);
    }
    let live = session.request(demand(4, 4, 2, 0)).unwrap();
    complete(gate.next_decode().unwrap(), &drops);
    let displayed = session.take_ready(live).unwrap();

    session.trim_to(4 * MIB);
    assert_eq!(session.stats().cold_bytes, 4 * MIB);
    assert_eq!(session.stats().evicted, 1);
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    let again = session.request(demand(2, 2, 2, 0)).unwrap();
    assert!(gate.next_decode().is_none());
    drop(session.take_ready(again).unwrap());
    session.cancel(again);

    session.trim_to(2 * MIB);
    assert_eq!(session.stats().cold_bytes, 2 * MIB);
    assert_eq!(session.stats().evicted, 2);
    let recent = session.request(demand(2, 2, 2, 0)).unwrap();
    assert!(gate.next_decode().is_none());
    drop(session.take_ready(recent).unwrap());
    session.cancel(recent);
    assert_eq!(session.stats().dedup_hits, 2);

    session.trim();
    assert_eq!(session.stats().cold_bytes, 0);
    assert_eq!(session.stats().cold_entries, 0);
    assert_eq!(session.stats().evicted, 3);
    assert_eq!(drops.load(Ordering::SeqCst), 3);
    assert_eq!(session.stats().pinned_bytes, 2 * MIB);
    assert_eq!(total(&session), 2 * MIB);
    session.cancel(live);
    drop(displayed);
    session.trim();
    assert_eq!(total(&session), 0);
}

#[test]
fn trimming_a_generation_drops_only_its_cold_pictures() {
    let gate = Gate::new();
    let session = gate.session();
    let drops = Arc::new(AtomicUsize::new(0));
    let small = demand(1, 1, 1, 0);
    let live = session.request(demand(2, 1, 2, 0)).unwrap();
    complete(gate.next_decode().unwrap(), &drops);
    let displayed = session.take_ready(live).unwrap();
    let request = session.request(small).unwrap();
    complete(gate.next_decode().unwrap(), &drops);
    drop(session.take_ready(request).unwrap());
    session.cancel(request);

    let pinned = session.request(demand(3, 1, 3, 0)).unwrap();
    complete(gate.next_decode().unwrap(), &drops);
    let lease = session.take_ready(pinned).unwrap();
    session.cancel(pinned);
    let mut other = demand(4, 2, 1, 0);
    other.key.generation = 2;
    let request = session.request(other).unwrap();
    complete(gate.next_decode().unwrap(), &drops);
    drop(session.take_ready(request).unwrap());
    session.cancel(request);
    let queued = session.request(demand(5, 1, 4, 0)).unwrap();

    session.trim_generation(1);
    assert_eq!(session.stats().cold_entries, 1);
    assert_eq!(session.stats().evicted, 1);
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    assert_eq!(session.stats().subscribers, 2);
    assert_eq!(session.status(live), Some(RequestStatus::Ready));
    assert_eq!(session.status(queued), Some(RequestStatus::Queued));
    assert_eq!(session.stats().pinned_bytes, 5 * MIB);
    assert_eq!(total(&session), 6 * MIB);
    assert_eq!(displayed.key().pixels.height, 2 * 1024);
    assert_eq!(lease.key().pixels.height, 3 * 1024);

    let request = session.request(other).unwrap();
    assert_eq!(session.status(request), Some(RequestStatus::Ready));
    session.cancel(request);
    session.cancel(queued);
    let request = session.request(small).unwrap();
    let permit = gate.next_decode().unwrap();
    assert_eq!(permit.key(), small.key);
    complete(permit, &drops);
    drop(session.take_ready(request).unwrap());
    assert_eq!(session.stats().dedup_hits, 1);
}

#[test]
fn cancelled_allocated_decoders_keep_budget_and_slots_until_real_owner_drop() {
    let gate = Gate::new();
    let session = gate.session();
    let drops = Arc::new(AtomicUsize::new(0));
    let a = session.request(demand(1, 1, 20, 0)).unwrap();
    complete(gate.next_decode().unwrap(), &drops);
    let displayed = session.take_ready(a).unwrap();
    let painter = displayed.payload::<Arc<Backing>>().unwrap().clone();
    let b1 = session.request(demand(2, 2, 4, 2)).unwrap();
    let b2 = session.request(demand(3, 3, 4, 2)).unwrap();
    let worker1 = gate.next_decode().unwrap();
    let worker2 = gate.next_decode().unwrap();
    let pixels1 = backing(&worker1, &drops);
    let pixels2 = backing(&worker2, &drops);
    let scratch1 = vec![1u8; 2 * MIB as usize];
    let scratch2 = vec![1u8; 2 * MIB as usize];
    assert_eq!(total(&session), 32 * MIB);
    assert!(session.cancel(b1));
    assert!(session.cancel(b2));
    let mut replacement = demand(2, 2, 4, 2);
    replacement.view.generation = 2;
    replacement.key.generation = 2;
    let c = session.request(replacement).unwrap();
    assert!(worker1.is_cancelled() && worker2.is_cancelled());
    assert_eq!(total(&session), 32 * MIB);
    assert_eq!(gate.stats().running, 2);
    assert!(gate.next_decode().is_none());
    assert!(!session.cancel(b1));
    assert!(session.take_ready(b1).is_none());
    drop(scratch1);
    assert!(!worker1
        .complete(
            pixels1,
            ResidentBytes {
                output: 4 * MIB,
                copy: 0
            }
        )
        .unwrap());
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    assert_eq!(total(&session), 26 * MIB);
    let current = gate.next_decode().unwrap();
    assert_eq!(current.key().generation, 2);
    assert_eq!(total(&session), 32 * MIB);
    assert!(session.take_ready(b1).is_none());
    assert_eq!(session.status(c), Some(RequestStatus::Decoding));
    session.reset();
    assert_eq!(
        total(&session),
        32 * MIB,
        "reset cannot refund workers or a displayed backing"
    );
    drop(scratch2);
    drop(pixels2);
    drop(worker2);
    drop(current);
    assert_eq!(total(&session), 20 * MIB);
    drop(displayed);
    assert_eq!(
        total(&session),
        20 * MIB,
        "native painter outlives RasterLease"
    );
    drop(painter);
    assert_eq!(total(&session), 0);
    assert_eq!(drops.load(Ordering::SeqCst), 3);
    assert_eq!(gate.stats().running, 0);
}

#[test]
fn two_unconsumed_results_do_not_starve_other_sessions() {
    let gate = Gate::new();
    let a = gate.session();
    let b = gate.session();
    let c = gate.session();
    let drops = Arc::new(AtomicUsize::new(0));
    for i in 1..=3 {
        a.request(demand(i, i, 1, 0)).unwrap();
    }
    complete(gate.next_decode().unwrap(), &drops);
    complete(gate.next_decode().unwrap(), &drops);
    assert_eq!(a.stats().ready, 2);
    assert_eq!(a.stats().delivery_cells, 2);
    assert_eq!(gate.stats().running, 0);
    b.request(demand(1, 10, 1, 0)).unwrap();
    c.request(demand(1, 11, 1, 0)).unwrap();
    let first = gate.next_decode().unwrap();
    let second = gate.next_decode().unwrap();
    assert_eq!([first.session_id(), second.session_id()], [b.id(), c.id()]);
    assert!(gate.next_decode().is_none());
    a.pause();
    assert_eq!(
        drops.load(Ordering::SeqCst),
        2,
        "no UI consumer needed to destroy results"
    );
    assert_eq!(a.stats().delivery_cells, 0);
    assert_eq!(total(&a), 0);
    drop(first);
    drop(second);
}

#[test]
fn cache_two_views_and_native_painter_share_one_allocation_until_last_drop() {
    let gate = Gate::new();
    let session = gate.session();
    let drops = Arc::new(AtomicUsize::new(0));
    let a = session.request(demand(1, 1, 1, 0)).unwrap();
    let b = session.request(demand(2, 1, 1, 0)).unwrap();
    assert_eq!(session.stats().pending_jobs, 1);
    complete(gate.next_decode().unwrap(), &drops);
    let one = session.take_ready(a).unwrap();
    let two = session.take_ready(b).unwrap();
    assert_eq!(
        one.metadata().natural,
        PixelSize {
            width: 4000,
            height: 2000
        }
    );
    let native = one.payload::<Arc<Backing>>().unwrap().clone();
    session.cancel(a);
    session.cancel(b);
    session.trim();
    drop(one);
    assert_eq!(total(&session), MIB);
    assert_eq!(drops.load(Ordering::SeqCst), 0);
    drop(two);
    session.trim();
    assert_eq!(session.stats().retiring_bytes, MIB);
    session.shutdown();
    assert_eq!(total(&session), MIB);
    drop(native);
    assert_eq!(total(&session), 0);
    assert_eq!(drops.load(Ordering::SeqCst), 1);
}

#[test]
fn stale_completion_and_duplicate_consumption_never_retire_replacement() {
    let gate = Gate::new();
    let session = gate.session();
    let drops = Arc::new(AtomicUsize::new(0));
    let old = session.request(demand(1, 1, 1, 0)).unwrap();
    complete(gate.next_decode().unwrap(), &drops);
    let mut next = demand(1, 1, 2, 0);
    next.key.generation = 2;
    let current = session.request(next).unwrap();
    assert!(session.take_ready(old).is_none());
    assert!(!session.cancel(old));
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    let permit = gate.next_decode().unwrap();
    assert_eq!(total(&session), 2 * MIB);
    complete(permit, &drops);
    let a = session.take_ready(current).unwrap();
    let b = session.take_ready(current).unwrap();
    assert_eq!(session.stats().delivery_cells, 0);
    assert_eq!(total(&session), 2 * MIB);
    drop(a);
    drop(b);
    session.reset();
    assert_eq!(total(&session), 0);
}

#[test]
fn scratch_and_independent_copy_are_reserved_before_allocation() {
    let gate = Gate::new();
    let session = gate.session();
    let mut d = demand(1, 1, 4, 2);
    d.cost.copy_bytes = 4 * MIB;
    let id = session.request(d).unwrap();
    let permit = gate.next_decode().unwrap();
    let output = permit.allocation_charge();
    let copy = permit.copy_charge().unwrap();
    assert_eq!(total(&session), 10 * MIB);
    assert!(permit
        .complete(
            (),
            ResidentBytes {
                output: 4 * MIB,
                copy: 4 * MIB
            }
        )
        .unwrap());
    assert_eq!(session.stats().resident_bytes, 8 * MIB);
    assert_eq!(session.stats().reserved_bytes, 0);
    let lease = session.take_ready(id).unwrap();
    session.reset();
    drop(lease);
    assert_eq!(total(&session), 8 * MIB);
    drop(output);
    assert_eq!(total(&session), 4 * MIB);
    drop(copy);
    assert_eq!(total(&session), 0);
    let reservation = session.reserve_allocation(3 * MIB).unwrap();
    let provider = reservation.charge();
    let committed = reservation.commit(2 * MIB).unwrap();
    assert_eq!(total(&session), 2 * MIB);
    drop(committed);
    assert_eq!(total(&session), 2 * MIB);
    drop(provider);
    assert_eq!(total(&session), 0);
}

#[test]
fn budget_waiter_retries_when_last_native_owner_releases_bytes() {
    let gate = Gate::new();
    let session = gate.session();
    let held = session
        .reserve_allocation(30 * MIB)
        .unwrap()
        .commit(30 * MIB)
        .unwrap();
    let id = session.request(demand(1, 1, 4, 0)).unwrap();
    assert!(gate.next_decode().is_none());
    assert_eq!(session.status(id), Some(RequestStatus::WaitingBudget));
    let (tx, rx) = std::sync::mpsc::channel();
    let worker_gate = gate.clone();
    let worker = std::thread::spawn(move || {
        tx.send(worker_gate.wait_decode(std::time::Duration::from_secs(2)))
            .unwrap();
    });
    assert!(matches!(
        rx.recv_timeout(std::time::Duration::from_millis(30)),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout)
    ));
    drop(held);
    let permit = rx
        .recv_timeout(std::time::Duration::from_secs(3))
        .unwrap()
        .unwrap();
    assert_eq!(permit.key().source, 1);
    drop(permit);
    worker.join().unwrap();
}

/// A source to read arrives as a wake with no decode: a worker waiting for
/// work returns at once to read it.
#[test]
fn a_wake_with_no_decode_returns_a_waiting_worker() {
    let gate = Gate::new();
    let session = gate.session();
    let (tx, rx) = std::sync::mpsc::channel();
    let worker_gate = gate.clone();
    let worker = std::thread::spawn(move || {
        let started = std::time::Instant::now();
        let permit = worker_gate.wait_work(std::time::Duration::from_secs(10));
        tx.send((permit.is_none(), started.elapsed())).unwrap();
    });
    // Wake until the worker has returned: a wake before it waits is seen by
    // its sequence check, one after by the condition variable.
    let (none, waited) = loop {
        session.wake();
        if let Ok(result) = rx.recv_timeout(std::time::Duration::from_millis(10)) {
            break result;
        }
    };
    assert!(none);
    assert!(waited < std::time::Duration::from_secs(5), "{waited:?}");
    worker.join().unwrap();
}

#[test]
fn metadata_queue_subscribers_and_retired_source_history_are_bounded() {
    let gate = Gate::new();
    let session = gate.session();
    let first = session.request(demand(1, 1, 1, 0)).unwrap();
    for view in 2..=SUBSCRIPTIONS as u64 {
        session.request(demand(view, 1, 1, 0)).unwrap();
    }
    assert_eq!(session.stats().pending_jobs, 1);
    assert_eq!(
        session.request(demand(1025, 1, 1, 0)),
        Err(Refusal::SubscriberLimit)
    );
    session.reset();
    assert!(session.status(first).is_none());
    for view in 1..=PENDING_JOBS as u64 {
        session.request(demand(view, view, 1, 0)).unwrap();
    }
    assert_eq!(
        session.request(demand(100, 100, 1, 0)),
        Err(Refusal::QueueFull)
    );
    session.reset();
    for view in 1..=100 {
        let id = session.request(demand(view, view, 1, 0)).unwrap();
        let p = gate.next_decode().unwrap();
        p.complete((), ResidentBytes { output: 1, copy: 0 })
            .unwrap();
        drop(session.take_ready(id).unwrap());
        session.cancel(id);
        assert!(session.stats().cold_entries <= COLD_ENTRIES);
    }
    session.trim();
    assert_eq!(total(&session), 0);
}

/// A delivered picture is cache and a failed decode its views' answer:
/// neither holds a place in the queue, and a cancelled queued one leaves it
/// at once. An eager page's first `PENDING_JOBS` pictures, every one kept on
/// screen or failed, must not refuse the rest for good.
#[test]
fn delivered_and_failed_entries_hold_no_place_in_the_queue() {
    let gate = Gate::new();
    let session = gate.session();
    let small = |view: u64| {
        let mut d = demand(view, view, 1, 0);
        d.key.pixels.height = 16;
        d.cost = DecodeCost::checked(1024, 16, 0, 0).unwrap();
        d
    };
    let mut leases = Vec::new();
    for view in 1..=PENDING_JOBS as u64 {
        let id = session.request(small(view)).unwrap();
        let permit = gate.next_decode().unwrap();
        if view % 2 == 0 {
            permit
                .complete((), ResidentBytes { output: 1, copy: 0 })
                .unwrap();
            leases.push(session.take_ready(id).unwrap());
        } else {
            permit.fail();
            assert_eq!(
                session.status(id),
                Some(RequestStatus::Failed(Refusal::DecodeFailed))
            );
        }
    }
    assert_eq!(session.stats().subscribers, PENDING_JOBS);
    assert_eq!(session.stats().pending_jobs, 0);
    let next = session.request(small(100)).unwrap();
    assert_eq!(session.status(next), Some(RequestStatus::Queued));
    for view in 101..100 + PENDING_JOBS as u64 {
        session.request(small(view)).unwrap();
    }
    assert_eq!(session.stats().pending_jobs, PENDING_JOBS);
    assert_eq!(session.request(small(200)), Err(Refusal::QueueFull));
    // A view whose decode failed held no place, so at a full queue its next
    // source has none to take over; a queued view's replacement keeps its.
    let mut replaced = small(1);
    replaced.key.source = 201;
    assert_eq!(session.request(replaced), Err(Refusal::QueueFull));
    let mut replaced = small(101);
    replaced.key.source = 202;
    session.request(replaced).unwrap();
    assert_eq!(session.stats().pending_jobs, PENDING_JOBS);
    assert!(session.cancel(next));
    assert_eq!(session.stats().pending_jobs, PENDING_JOBS - 1);
    session.request(small(200)).unwrap();
    drop(leases);
}

#[test]
fn invalid_metadata_and_peak_overflow_leave_old_demand_untouched() {
    let gate = Gate::new();
    let session = gate.session();
    let d = demand(1, 1, 1, 0);
    let id = session.request(d).unwrap();
    let mut bad = d;
    bad.metadata.encoded_bytes = MAX_ENCODED_BYTES + 1;
    assert_eq!(session.request(bad), Err(Refusal::EncodedLimit));
    bad = d;
    bad.metadata.header_bytes = MAX_HEADER_BYTES + 1;
    assert_eq!(session.request(bad), Err(Refusal::HeaderLimit));
    bad = d;
    bad.metadata.natural.width = 0;
    assert_eq!(session.request(bad), Err(Refusal::InvalidDimensions));
    bad = d;
    bad.cost.scratch_bytes = SESSION_BYTES;
    assert_eq!(session.request(bad), Err(Refusal::TooLarge));
    assert_eq!(
        DecodeCost::checked(u64::MAX, 2, 0, 0),
        Err(Refusal::Overflow)
    );
    assert_eq!(
        DecodeCost::checked(4, 1, u64::MAX, 0),
        Err(Refusal::Overflow)
    );
    assert_eq!(session.status(id), Some(RequestStatus::Queued));
    assert_eq!(session.stats().subscribers, 1);
}

#[test]
fn completion_racing_shutdown_drops_payload_and_can_reenter_stats_outside_locks() {
    struct Probe {
        session: RasterSession,
        sent: std::sync::mpsc::Sender<()>,
    }
    impl Drop for Probe {
        fn drop(&mut self) {
            let _ = self.session.stats();
            self.sent.send(()).unwrap();
        }
    }
    let gate = Gate::new();
    let session = gate.session();
    session.request(demand(1, 1, 1, 0)).unwrap();
    let p = gate.next_decode().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let probe = Probe {
        session: session.clone(),
        sent: tx,
    };
    session.shutdown();
    let worker = std::thread::spawn(move || {
        assert!(!p
            .complete(
                probe,
                ResidentBytes {
                    output: MIB,
                    copy: 0
                }
            )
            .unwrap());
    });
    rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
    worker.join().unwrap();
    assert_eq!(gate.stats().running, 0);
    assert_eq!(total(&session), 0);
}

#[test]
fn round_robin_and_visible_priority_do_not_depend_on_polling_one_session() {
    let gate = Gate::new();
    let a = gate.session();
    let b = gate.session();
    let mut overscan = demand(1, 1, 1, 0);
    overscan.priority = Priority::Overscan;
    a.request(overscan).unwrap();
    a.request(demand(2, 2, 1, 0)).unwrap();
    b.request(demand(1, 3, 1, 0)).unwrap();
    let first = gate.next_decode().unwrap();
    let second = gate.next_decode().unwrap();
    assert_eq!(first.key().source, 2);
    assert_eq!(second.session_id(), b.id());
    drop(first);
    drop(second);
}

#[test]
fn reclaimed_cold_bytes_admit_visible_before_smaller_overscan() {
    let gate = Gate::new();
    let session = gate.session();
    let drops = Arc::new(AtomicUsize::new(0));
    let old = session.request(demand(1, 1, 28, 0)).unwrap();
    complete(gate.next_decode().unwrap(), &drops);
    drop(session.take_ready(old).unwrap());
    assert!(session.cancel(old));
    assert_eq!(session.stats().cold_bytes, 28 * MIB);

    let visible = session.request(demand(2, 2, 8, 0)).unwrap();
    let mut overscan = demand(3, 3, 4, 0);
    overscan.priority = Priority::Overscan;
    let overscan = session.request(overscan).unwrap();
    let first = gate.next_decode().unwrap();
    assert_eq!(
        first.key().source,
        2,
        "reclaim cold bytes before admitting a lower-priority fitting request"
    );
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    assert_eq!(session.stats().evicted, 1);
    assert_eq!(session.status(visible), Some(RequestStatus::Decoding));
    assert_eq!(session.status(overscan), Some(RequestStatus::Queued));
    assert_eq!(total(&session), 8 * MIB);
    let second = gate.next_decode().unwrap();
    assert_eq!(second.key().source, 3);
    assert_eq!(gate.stats().running, RUNNING_DECODES);
    assert_eq!(session.stats().delivery_cells, DELIVERY_CELLS);
    drop(first);
    drop(second);
}

#[test]
fn a_decode_short_of_budget_evicts_only_the_oldest_cold_bytes_it_needs() {
    let gate = Gate::new();
    let session = gate.session_with_budget(64 * MIB);
    let drops = Arc::new(AtomicUsize::new(0));
    // Three cold images, oldest first: 20 + 20 + 20 of 64 MiB.
    for source in 1..=3 {
        let request = session.request(demand(source, source, 20, 0)).unwrap();
        complete(gate.next_decode().unwrap(), &drops);
        drop(session.take_ready(request).unwrap());
        assert!(session.cancel(request));
    }
    assert_eq!(session.stats().cold_bytes, 60 * MIB);
    // 10 MiB more fits after evicting the oldest alone.
    let next = session.request(demand(4, 4, 10, 0)).unwrap();
    let permit = gate.next_decode().unwrap();
    assert_eq!(permit.key().source, 4);
    assert_eq!(session.stats().evicted, 1);
    assert_eq!(session.stats().cold_bytes, 40 * MIB);
    complete(permit, &drops);
    drop(session.take_ready(next).unwrap());
    // The two newer images are still cached: asking again decodes nothing.
    let again = session.request(demand(5, 3, 20, 0)).unwrap();
    assert_eq!(session.status(again), Some(RequestStatus::Ready));
    assert_eq!(session.stats().dedup_hits, 1);
}

#[test]
fn a_decode_all_cold_bytes_cannot_make_room_for_evicts_none() {
    let gate = Gate::new();
    let session = gate.session_with_budget(64 * MIB);
    let drops = Arc::new(AtomicUsize::new(0));
    // 8 MiB cold, 40 MiB shown: 16 MiB free of 64.
    let cold = session.request(demand(1, 1, 8, 0)).unwrap();
    complete(gate.next_decode().unwrap(), &drops);
    drop(session.take_ready(cold).unwrap());
    assert!(session.cancel(cold));
    let shown = session.request(demand(2, 2, 40, 0)).unwrap();
    complete(gate.next_decode().unwrap(), &drops);
    let displayed = session.take_ready(shown).unwrap();
    assert_eq!(session.stats().cold_bytes, 8 * MIB);
    // 30 MiB is 14 short: evicting every cold picture still leaves it short.
    let waiting = session.request(demand(3, 3, 30, 0)).unwrap();
    assert!(gate.next_decode().is_none());
    assert_eq!(session.status(waiting), Some(RequestStatus::WaitingBudget));
    assert_eq!(
        session.stats().evicted,
        0,
        "an eviction that admits nothing"
    );
    assert_eq!(session.stats().cold_bytes, 8 * MIB);
    assert_eq!(drops.load(Ordering::SeqCst), 0);
    // The cold picture is still cached: asking again decodes nothing.
    let again = session.request(demand(4, 1, 8, 0)).unwrap();
    assert_eq!(session.status(again), Some(RequestStatus::Ready));
    session.cancel(again);
    session.cancel(waiting);
    session.cancel(shown);
    drop(displayed);
}

#[test]
fn retained_cold_backing_allows_fitting_overscan_without_spinning() {
    let gate = Gate::new();
    let session = gate.session();
    let drops = Arc::new(AtomicUsize::new(0));
    let old = session.request(demand(1, 1, 28, 0)).unwrap();
    complete(gate.next_decode().unwrap(), &drops);
    let lease = session.take_ready(old).unwrap();
    let native = lease.payload::<Arc<Backing>>().unwrap().clone();
    drop(lease);
    assert!(session.cancel(old));
    let visible = session.request(demand(2, 2, 8, 0)).unwrap();
    let mut overscan = demand(3, 3, 4, 0);
    overscan.priority = Priority::Overscan;
    session.request(overscan).unwrap();

    // Evicting metadata cannot free a backing retained by the native painter.
    // A bounded wait makes a retry loop that expects those bytes to disappear
    // fail deterministically instead of hanging the ownership suite.
    let (tx, rx) = std::sync::mpsc::channel();
    let worker_gate = gate.clone();
    let worker = std::thread::spawn(move || tx.send(worker_gate.next_decode()).unwrap());
    let first = rx
        .recv_timeout(std::time::Duration::from_secs(2))
        .expect("admission must skip bytes still retained by an external owner")
        .unwrap();
    worker.join().unwrap();
    assert_eq!(first.key().source, 3);
    assert_eq!(drops.load(Ordering::SeqCst), 0);
    assert_eq!(session.stats().retiring_bytes, 28 * MIB);
    assert_eq!(session.stats().evicted, 1);
    assert_eq!(total(&session), SESSION_BYTES);
    assert_eq!(session.status(visible), Some(RequestStatus::WaitingBudget));

    drop(native);
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    let second = gate.next_decode().unwrap();
    assert_eq!(second.key().source, 2);
    assert_eq!(total(&session), 12 * MIB);
    assert!(session.stats().peak_bytes <= SESSION_BYTES);
    drop(first);
    drop(second);
}

#[test]
fn displayed_lease_preserves_cached_dedup_while_replacement_waits_for_budget() {
    let gate = Gate::new();
    let session = gate.session();
    let drops = Arc::new(AtomicUsize::new(0));
    let old = session.request(demand(1, 1, 20, 0)).unwrap();
    complete(gate.next_decode().unwrap(), &drops);
    let displayed = session.take_ready(old).unwrap();
    let replacement = session.request(demand(1, 2, 16, 0)).unwrap();
    assert!(gate.next_decode().is_none());
    assert_eq!(
        session.status(replacement),
        Some(RequestStatus::WaitingBudget)
    );
    session.trim();
    assert_eq!(
        session.stats().evicted,
        0,
        "displayed backing remains indexed"
    );
    let again = session.request(demand(2, 1, 20, 0)).unwrap();
    assert_eq!(session.status(again), Some(RequestStatus::Ready));
    let shared = session.take_ready(again).unwrap();
    assert!(Arc::ptr_eq(
        displayed.payload::<Arc<Backing>>().unwrap(),
        shared.payload::<Arc<Backing>>().unwrap()
    ));
    session.cancel(again);
    drop(shared);
    assert_eq!(total(&session), 20 * MIB);
    drop(displayed);
    let next = gate.next_decode().unwrap();
    assert_eq!(next.key().source, 2);
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    assert_eq!(total(&session), 16 * MIB);
}

#[test]
fn detached_pinned_metadata_is_bounded_and_final_unpin_bounds_cold_entries() {
    let gate = Gate::new();
    let session = gate.session();
    let mut leases = Vec::new();
    let mut d = demand(1, 1, 1, 0);
    d.key.pixels = PixelSize {
        width: 1,
        height: 1,
    };
    d.cost = DecodeCost::checked(4, 1, 0, 0).unwrap();
    let mut last = None;
    for source in 1..=SUBSCRIPTIONS as u64 {
        d.key.source = source;
        let id = session.request(d).unwrap();
        gate.next_decode()
            .unwrap()
            .complete((), ResidentBytes { output: 4, copy: 0 })
            .unwrap();
        leases.push(session.take_ready(id).unwrap());
        last = Some(id);
    }
    d.key.source += 1;
    assert_eq!(session.request(d), Err(Refusal::SubscriberLimit));
    assert_eq!(
        session.status(last.unwrap()),
        Some(RequestStatus::Ready),
        "failed replacement preserves current interest"
    );
    session.cancel(last.unwrap());
    assert_eq!(session.stats().cold_entries, 0);
    assert_eq!(total(&session), SUBSCRIPTIONS as u64 * 4);
    // Reattaching one pinned entry does not consume another metadata slot.
    d.key.source = 1;
    let id = session.request(d).unwrap();
    assert_eq!(session.status(id), Some(RequestStatus::Ready));
    session.cancel(id);
    drop(leases);
    assert_eq!(session.stats().cold_entries, COLD_ENTRIES);
    assert_eq!(total(&session), COLD_ENTRIES as u64 * 4);
    session.trim();
    assert_eq!(total(&session), 0);
}

#[test]
fn forged_costs_and_conflicts_cannot_replace_a_ready_subscription() {
    let gate = Gate::new();
    let session = gate.session();
    let d = demand(1, 1, 1, 0);
    let id = session.request(d).unwrap();
    gate.next_decode()
        .unwrap()
        .complete(
            (),
            ResidentBytes {
                output: MIB,
                copy: 0,
            },
        )
        .unwrap();
    let mut cases = Vec::new();
    let mut bad = d;
    bad.cost.output_bytes -= 1;
    cases.push((bad, Refusal::InvalidDimensions));
    bad = d;
    bad.cost.height /= 2;
    bad.cost.output_bytes /= 2;
    cases.push((bad, Refusal::InvalidDimensions));
    bad = d;
    bad.cost.stride /= 2;
    bad.cost.output_bytes /= 2;
    cases.push((bad, Refusal::InvalidDimensions));
    bad = d;
    bad.key.pixels.width = 0;
    cases.push((bad, Refusal::InvalidDimensions));
    bad = d;
    bad.cost.stride = u64::MAX;
    cases.push((bad, Refusal::Overflow));
    bad = d;
    bad.metadata.natural.width += 1;
    cases.push((bad, Refusal::ConflictingMetadata));
    bad = d;
    bad.cost.scratch_bytes += 1;
    cases.push((bad, Refusal::ConflictingMetadata));
    for (bad, expected) in cases {
        assert_eq!(session.request(bad), Err(expected));
        assert_eq!(session.status(id), Some(RequestStatus::Ready));
        assert_eq!(session.stats().subscribers, 1);
        assert_eq!(total(&session), MIB);
    }
    assert!(session.take_ready(id).is_some());
}

#[test]
fn final_session_drop_drains_completed_mailbox_without_ui_or_account_cycle() {
    let gate = Gate::new();
    let session = gate.session();
    let drops = Arc::new(AtomicUsize::new(0));
    session.request(demand(1, 1, 1, 0)).unwrap();
    let permit = gate.next_decode().unwrap();
    let native = backing(&permit, &drops);
    let native_weak = Arc::downgrade(&native);
    permit
        .complete(
            native,
            ResidentBytes {
                output: MIB,
                copy: 0,
            },
        )
        .unwrap();
    assert_eq!(gate.stats().ready, 1);
    drop(session);
    assert_eq!(gate.stats().sessions, 0);
    assert_eq!(gate.stats().ready, 0);
    assert!(native_weak.upgrade().is_none());
    assert_eq!(drops.load(Ordering::SeqCst), 1);
}

#[test]
fn pause_destroys_completed_payload_outside_gate_lock() {
    struct Probe {
        gate: Gate,
        sent: std::sync::mpsc::Sender<()>,
    }
    impl Drop for Probe {
        fn drop(&mut self) {
            assert_eq!(self.gate.stats().ready, 0);
            self.sent.send(()).unwrap();
        }
    }
    let gate = Gate::new();
    let session = gate.session();
    session.request(demand(1, 1, 1, 0)).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    gate.next_decode()
        .unwrap()
        .complete(
            Probe {
                gate: gate.clone(),
                sent: tx,
            },
            ResidentBytes {
                output: MIB,
                copy: 0,
            },
        )
        .unwrap();
    let owner = session.clone();
    let worker = std::thread::spawn(move || owner.pause());
    rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
    worker.join().unwrap();
    assert_eq!(total(&session), 0);
    assert_eq!(session.request(demand(2, 2, 1, 0)), Err(Refusal::Paused));
    session.resume();
    session.request(demand(2, 2, 1, 0)).unwrap();
    assert!(gate.next_decode().is_some());
}

#[test]
fn blocked_waiter_skips_full_mailbox_when_another_session_becomes_runnable() {
    let gate = Gate::new();
    let paused_ui = gate.session();
    let next_session = gate.session();
    for source in 1..=3 {
        paused_ui.request(demand(source, source, 1, 0)).unwrap();
    }
    for _ in 0..DELIVERY_CELLS {
        gate.next_decode()
            .unwrap()
            .complete(
                (),
                ResidentBytes {
                    output: MIB,
                    copy: 0,
                },
            )
            .unwrap();
    }
    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let (result_tx, result_rx) = std::sync::mpsc::channel();
    let worker_gate = gate.clone();
    let worker = std::thread::spawn(move || {
        started_tx.send(()).unwrap();
        result_tx
            .send(worker_gate.wait_decode(std::time::Duration::from_secs(2)))
            .unwrap();
    });
    started_rx
        .recv_timeout(std::time::Duration::from_secs(1))
        .unwrap();
    assert!(matches!(
        result_rx.recv_timeout(std::time::Duration::from_millis(30)),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout)
    ));
    next_session.request(demand(1, 10, 1, 0)).unwrap();
    let permit = result_rx
        .recv_timeout(std::time::Duration::from_secs(2))
        .unwrap()
        .unwrap();
    assert_eq!(permit.session_id(), next_session.id());
    assert_eq!(paused_ui.stats().ready, DELIVERY_CELLS);
    assert_eq!(paused_ui.stats().queued, 1);
    assert_eq!(gate.stats().running, 1);
    drop(permit);
    worker.join().unwrap();
}

#[test]
fn a_decodes_peak_uses_the_sessions_current_budget() {
    let gate = Gate::new();
    let session = gate.session();
    let large = demand(1, 1, 4, 44);
    assert_eq!(session.request(large), Err(Refusal::TooLarge));
    session.set_budget(64 * MIB);
    let first = session.request(large).unwrap();
    let permit = gate.next_decode().unwrap();
    assert_eq!(total(&session), 48 * MIB);
    let second = session.request(demand(2, 2, 4, 44)).unwrap();
    assert!(gate.next_decode().is_none());
    assert_eq!(session.status(second), Some(RequestStatus::WaitingBudget));
    assert_eq!(session.request(demand(2, 3, 4, 61)), Err(Refusal::TooLarge));
    assert_eq!(session.status(second), Some(RequestStatus::WaitingBudget));
    session.set_budget(32 * MIB);
    session.cancel(first);
    drop(permit);
    assert_eq!(total(&session), 0);
    assert!(gate.next_decode().is_none());
    session.set_budget(64 * MIB);
    let permit = gate.next_decode().unwrap();
    assert_eq!(permit.cost(), large.cost);
    assert_eq!(total(&session), 48 * MIB);
    session.cancel(second);
    drop(permit);
    assert_eq!(total(&session), 0);
    assert!(session.stats().peak_bytes <= 64 * MIB);
}

#[test]
fn a_decode_in_flight_leaves_a_waiting_one_its_room() {
    let gate = Gate::new();
    let session = gate.session_with_budget(64 * MIB);
    let first = session.request(demand(1, 1, 4, 44)).unwrap();
    let permit = gate.next_decode().unwrap();
    let second = session.request(demand(2, 2, 4, 44)).unwrap();
    assert!(gate.next_decode().is_none());
    assert_eq!(session.status(second), Some(RequestStatus::WaitingBudget));
    assert_eq!(session.available_bytes(), 16 * MIB);
    assert_eq!(session.unheld_bytes(), 64 * MIB);
    // Landed and shown, it is held; let go of, it is cold.
    complete(permit, &Arc::new(AtomicUsize::new(0)));
    let lease = session.take_ready(first).unwrap();
    assert_eq!(session.unheld_bytes(), 60 * MIB);
    drop(lease);
    session.cancel(first);
    assert_eq!(session.unheld_bytes(), 64 * MIB);
    session.cancel(second);
}

#[test]
fn viewport_budget_shrink_preserves_backings_and_growth_wakes_queued_decodes() {
    let gate = Gate::new();
    let session = gate.session_with_budget(64 * MIB);
    let drops = Arc::new(AtomicUsize::new(0));
    let a = session.request(demand(1, 1, 24, 0)).unwrap();
    complete(gate.next_decode().unwrap(), &drops);
    let displayed_a = session.take_ready(a).unwrap();
    let b = session.request(demand(2, 2, 24, 0)).unwrap();
    complete(gate.next_decode().unwrap(), &drops);
    let displayed_b = session.take_ready(b).unwrap();
    session.set_budget(32 * MIB);
    assert_eq!(total(&session), 48 * MIB);
    assert_eq!(drops.load(Ordering::SeqCst), 0);
    assert!(matches!(
        session.reserve_allocation(1),
        Err(Refusal::Budget)
    ));
    let pending = session.request(demand(3, 3, 8, 0)).unwrap();
    assert!(gate.next_decode().is_none());
    session.set_budget(64 * MIB);
    complete(gate.next_decode().unwrap(), &drops);
    assert!(session.take_ready(pending).is_some());
    assert!(session.cancel(a));
    drop(displayed_a);
    assert_eq!(session.stats().cold_bytes, 24 * MIB);
    session.set_budget(32 * MIB);
    assert_eq!(session.stats().cold_bytes, 0);
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    assert!(displayed_b.payload::<Arc<Backing>>().is_some());
    assert!(session.cancel(b));
    drop(displayed_b);
    session.trim();
    assert!(session.reserve_allocation(1).is_ok());
}

#[test]
fn concurrent_budget_changes_keep_decode_admission_atomic() {
    let gate = Gate::new();
    let session = gate.session_with_budget(64 * MIB);
    // This retained allocation leaves 40 MiB at the larger capacity, but
    // only 8 MiB after shrinking: a 24 MiB decode fits in just one state.
    let held = session.reserve_allocation(24 * MIB).unwrap();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for _ in 0..5000 {
                session.set_budget(32 * MIB);
                session.set_budget(64 * MIB);
            }
        });
        for source in 1..=5000 {
            let request = session.request(demand(1, source, 16, 8)).unwrap();
            let permit = gate.next_decode();
            session.cancel(request);
            drop(permit);
        }
    });
    drop(held);
    session.set_budget(32 * MIB);
    let request = session.request(demand(1, 5001, 16, 8)).unwrap();
    let permit = gate.next_decode().expect("the gate remains usable");
    session.cancel(request);
    drop(permit);
    assert_eq!(total(&session), 0);
}

#[test]
fn a_decode_its_view_let_go_of_before_taking_it_stays_cold_for_the_next_view() {
    let gate = Gate::new();
    let session = gate.session();
    let drops = Arc::new(AtomicUsize::new(0));
    let first = session.request(demand(1, 1, 4, 0)).unwrap();
    complete(gate.next_decode().unwrap(), &drops);
    assert_eq!(session.stats().delivery_cells, 1);
    // Its row left the screen before the picture was taken.
    assert!(session.cancel(first));
    assert_eq!(session.stats().delivery_cells, 0);
    assert_eq!(session.stats().cold_bytes, 4 * MIB);
    assert_eq!(drops.load(Ordering::SeqCst), 0);
    // Another view showing the same picture decodes nothing.
    let again = session.request(demand(2, 1, 4, 0)).unwrap();
    assert_eq!(session.status(again), Some(RequestStatus::Ready));
    assert!(gate.next_decode().is_none());
    assert_eq!(session.stats().dedup_hits, 1);
    drop(session.take_ready(again).unwrap());
}

#[test]
fn a_variant_names_its_bytes_per_pixel_and_an_unknown_one_is_refused() {
    let gate = Gate::new();
    let session = gate.session();
    // 256 pixels wide: 1024 bytes a row at 4 bytes a pixel, 2048 at 8.
    let base = demand(1, 1, 1, 0);
    for v in [
        variant::SRGB8,
        variant::OWN8,
        variant::REDUCED8,
        variant::HARDWARE_SRGB8,
    ] {
        let mut d = base;
        d.key.variant = v;
        d.view.view = u64::from(v);
        assert!(session.request(d).is_ok(), "variant {v} at 4 bytes a pixel");
    }
    for v in [variant::DEEP, variant::HDR] {
        let mut d = base;
        d.key.variant = v;
        d.view.view = u64::from(v);
        assert_eq!(
            session.request(d),
            Err(Refusal::InvalidDimensions),
            "variant {v} needs 8 bytes a pixel"
        );
        d.cost = DecodeCost::checked(2048, d.key.pixels.height / 2, 0, 0).unwrap();
        d.key.pixels.height /= 2;
        assert!(session.request(d).is_ok(), "variant {v} at 8 bytes a pixel");
    }
    for v in [0, 7, u32::MAX] {
        let mut d = base;
        d.key.variant = v;
        d.view.view = 100 + u64::from(v % 1000);
        assert_eq!(
            session.request(d),
            Err(Refusal::InvalidDimensions),
            "unknown variant {v}"
        );
    }
}

#[test]
fn the_same_pixels_in_two_variants_are_two_entries() {
    let gate = Gate::new();
    let session = gate.session();
    let mut wide = demand(1, 1, 1, 0);
    wide.key.variant = variant::OWN8;
    let mut reduced = demand(2, 1, 1, 0);
    reduced.key.variant = variant::REDUCED8;
    session.request(wide).unwrap();
    session.request(reduced).unwrap();
    // Two keys, so two decodes: a variant never answers for another.
    assert!(gate.next_decode().is_some());
    assert!(gate.next_decode().is_some());
}

/// Two parts of one picture at one size (a photo in two boxes of different
/// shape) are two entries; a view asking for a part again shares it; and no
/// part is offered to a view that wants the picture whole (`covering`).
#[test]
fn a_part_answers_only_for_its_own_crop() {
    let gate = Gate::new();
    let session = gate.session();
    let drops = Arc::new(AtomicUsize::new(0));
    let full = PixelSize {
        width: 1024,
        height: 1024,
    };
    let part = |view, x| {
        let mut d = demand(view, 1, 1, 0);
        d.key.crop = Crop { x, y: 0, full };
        d
    };
    let left = session.request(part(1, 0)).unwrap();
    let right = session.request(part(2, 768)).unwrap();
    let again = session.request(part(3, 0)).unwrap();
    assert_eq!(session.stats().pending_jobs, 2, "one decode for each crop");
    complete(gate.next_decode().unwrap(), &drops);
    complete(gate.next_decode().unwrap(), &drops);
    assert!(gate.next_decode().is_none());
    let (left, right, again) = (
        session.take_ready(left).unwrap(),
        session.take_ready(right).unwrap(),
        session.take_ready(again).unwrap(),
    );
    let pixels = |r: &RasterLease| Arc::as_ptr(r.payload::<Arc<Backing>>().unwrap());
    assert_eq!(pixels(&left), pixels(&again));
    assert_ne!(pixels(&left), pixels(&right));
    let at_least = PixelSize {
        width: 1,
        height: 1,
    };
    assert_eq!(
        session.covering(1, 1, variant::SRGB8, at_least, u64::MAX),
        None,
        "a part is never the whole picture"
    );
    let whole = session.request(demand(4, 1, 1, 0)).unwrap();
    complete(gate.next_decode().unwrap(), &drops);
    assert!(session.take_ready(whole).is_some());
    assert_eq!(
        session.covering(1, 1, variant::SRGB8, at_least, u64::MAX),
        Some(demand(4, 1, 1, 0).key.pixels)
    );
}

/// A source to read that arrives while a worker looks for one, after it
/// read the wake sequence and before it waits, ends the wait at once: the
/// worker does not sleep through it to the backstop.
#[test]
fn a_wake_while_the_worker_looked_ends_its_wait_at_once() {
    let gate = Gate::new();
    let session = gate.session();
    let since = gate.wake_sequence();
    session.wake();
    let started = std::time::Instant::now();
    assert!(gate
        .wait_work_since(since, Some(std::time::Duration::from_secs(10)))
        .is_none());
    let waited = started.elapsed();
    assert!(waited < std::time::Duration::from_secs(5), "{waited:?}");
}

#[test]
fn published_images_share_the_budget_and_eviction_falls_back_to_the_file() {
    let gate = Gate::new();
    let session = gate.session();
    let first = demand(1, 1, 16, 0);
    let second = demand(2, 2, 16, 0);
    let third = demand(3, 3, 16, 0);
    for d in [first, second] {
        session.publish(d, |charge| (d.key.source, charge)).unwrap();
    }
    let sub = session.request_cached(first).unwrap();
    let lease = session.take_ready(sub).unwrap();
    session.cancel(sub);
    assert_eq!(session.stats().pinned_bytes, 16 * MIB);
    session.publish(third, |charge| (3u64, charge)).unwrap();
    assert_eq!(session.request_cached(second), Err(Refusal::Stale));
    assert_eq!(session.stats().resident_bytes, 32 * MIB);
    assert_eq!(session.stats().pending_jobs, 0);
    // An offer that cannot fit even after evicting every cold picture evicts none.
    let fourth = demand(4, 4, 24, 0);
    assert_eq!(
        session.publish(fourth, |charge| (4u64, charge)),
        Err(Refusal::Budget)
    );
    assert_eq!(session.stats().cold_bytes, 16 * MIB);
    assert_eq!(lease.payload::<(u64, AllocationCharge)>().unwrap().0, 1);
    drop(lease);
    session.retire_generation(first.key.generation);
    assert_eq!(session.stats().resident_bytes, 0);
}

/// Published pixels are lent to the readers of their file: once the last
/// lets go they leave, since only a file that still holds them could serve
/// them again (expo/exact#1315).
#[test]
fn a_published_picture_leaves_when_its_last_reader_lets_go() {
    let gate = Gate::new();
    let session = gate.session();
    let still = demand(1, 1, 8, 0);
    session.publish(still, |charge| (1u64, charge)).unwrap();
    // Unread, it waits for its readers, through one that leaves untaken.
    let left = session.request_cached(demand(3, 1, 8, 0)).unwrap();
    session.cancel(left);
    assert_eq!(session.stats().cold_bytes, 8 * MIB);
    let canvas = session.request_cached(demand(2, 1, 8, 0)).unwrap();
    let image = session.request_cached(still).unwrap();
    let held = session.take_ready(canvas).unwrap();
    let shown = session.take_ready(image).unwrap();
    session.cancel(canvas);
    session.cancel(image);
    drop(held);
    assert_eq!(session.stats().pinned_bytes, 8 * MIB);
    drop(shown);
    assert_eq!(session.stats().resident_bytes, 0);
    assert_eq!(session.request_cached(still), Err(Refusal::Stale));
}

/// A canvas's picture is the canvas's: released, it leaves. The same
/// picture a view asked for stays cold for the next view.
#[test]
fn a_held_picture_leaves_unless_a_view_keeps_it() {
    let gate = Gate::new();
    let session = gate.session();
    let drops = Arc::new(AtomicUsize::new(0));
    let request = session.request_held(demand(1, 1, 4, 0)).unwrap();
    complete(gate.next_decode().unwrap(), &drops);
    let lease = session.take_ready(request).unwrap();
    session.cancel(request);
    assert_eq!(session.stats().pinned_bytes, 4 * MIB);
    drop(lease);
    assert_eq!(
        (session.stats().resident_bytes, drops.load(Ordering::SeqCst)),
        (0, 1)
    );

    let canvas = session.request_held(demand(1, 2, 4, 0)).unwrap();
    let view = session.request(demand(2, 2, 4, 0)).unwrap();
    complete(gate.next_decode().unwrap(), &drops);
    drop(session.take_ready(canvas).unwrap());
    drop(session.take_ready(view).unwrap());
    session.cancel(canvas);
    session.cancel(view);
    assert_eq!(session.stats().cold_bytes, 4 * MIB);

    // One view that asks again to keep it, too.
    let held = session.request_held(demand(3, 3, 4, 0)).unwrap();
    assert_eq!(session.request(demand(3, 3, 4, 0)), Ok(held));
    complete(gate.next_decode().unwrap(), &drops);
    drop(session.take_ready(held).unwrap());
    session.cancel(held);
    assert_eq!(session.stats().cold_bytes, 8 * MIB);
}

/// A forgotten source's cold pictures go at once and its held ones at
/// their release; another source's stay cached.
#[test]
fn a_forgotten_sources_pictures_leave_the_cache() {
    let gate = Gate::new();
    let session = gate.session();
    let drops = Arc::new(AtomicUsize::new(0));
    let mut leases = Vec::new();
    for source in 1..=3 {
        let request = session.request(demand(source, source, 2, 0)).unwrap();
        complete(gate.next_decode().unwrap(), &drops);
        leases.push(session.take_ready(request).unwrap());
        session.cancel(request);
    }
    let shown = leases.pop().unwrap();
    leases.clear();
    assert_eq!(session.stats().cold_bytes, 4 * MIB);
    session.forget_source(1, 1);
    session.forget_source(3, 1);
    assert_eq!(session.stats().cold_bytes, 2 * MIB);
    assert_eq!(session.stats().pinned_bytes, 2 * MIB);
    drop(shown);
    assert_eq!(session.stats().resident_bytes, 2 * MIB);
    // A source's id in another generation is another source.
    session.forget_source(2, 9);
    assert_eq!(session.stats().cold_bytes, 2 * MIB);
}
