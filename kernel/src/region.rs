//! One explicitly contained content publication, with UI-owned offer discovery.
//!
//! This is a kernel trial, not a native paint/selection or worker implementation.
//! Ordinary callbacks and the default profile retain final-only artifact semantics.
//! The explicit split profile separates exact measurement facts from final owners.
//! Hosts must paint
//! the selected publication, never read candidate source through live NodeRefs
//! while displaying an older publication. Opaque artifact bytes are host-budgeted;
//! the kernel bounds request counts, captured source bytes, and geometry entries.
mod state;
mod tree;
use crate::text::{Paragraph, TextRun, TextStyle};
use crate::{
    Frame, LayoutError, LayoutReceipt, NodeKey, Offer, ParagraphStamp, TextMeasureRequest,
    TextMetrics,
};
pub(crate) use state::RegionState;
use std::{
    any::Any,
    cell::RefCell,
    rc::Rc,
    sync::{Arc, Weak},
};

/// Maximum mounted nodes in either region branch (not logical document rows).
pub const REGION_NODES: usize = 4096;
/// Maximum distinct exact offers pinned by one candidate/publication.
pub const REGION_OFFERS: usize = 64;
/// Captured UTF-8 bytes per candidate/publication, excluding host artifacts.
pub const REGION_SOURCE_BYTES: usize = 16 * 1024 * 1024;

/// Explicit count policy. SplitFacts is not native byte admission or activation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RegionProfile {
    /// Existing64 retained exact-offer artifacts; no ownership-policy change.
    #[default]
    PinnedOffers,
    /// At most768 scalar facts and192 sources/final owners per generation.
    /// Two live reservations include externally held requests/artifacts/publications.
    /// Native adapters must separately admit bytes, external owners and paint context.
    SplitFacts,
}
/// What the current private request must deliver. Tuple equivalence alone is
/// insufficient: a final request is fresh even for an already measured offer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionRequestPurpose {
    /// Default profile: keep the artifact for every measured offer.
    RetainedOffer,
    /// Split profile: validate scalar metrics, release the supplied payload.
    Measurement,
    /// Split profile: retain final paint ownership with bit-identical metrics.
    FinalPaint,
}
const SPLIT_FACTS: usize = 768;
const SPLIT_PAINTS: usize = 192;
// Runtime-local two-slot admission; never a worker, waiter list or wake source.
// It survives registration/reset in Kernel. Tokens themselves are Send and
// payload-free, so request transport cannot carry UI ownership to a worker.
#[derive(Clone, Default)]
pub(crate) struct RegionLeases(Rc<RefCell<[Weak<()>; 2]>>);
impl RegionLeases {
    pub fn has_live(&self) -> bool {
        self.0.borrow().iter().any(|w| w.strong_count() != 0)
    }
    fn reserve(&self) -> Option<Arc<()>> {
        let mut slots = self.0.borrow_mut();
        let slot = slots.iter_mut().find(|w| w.strong_count() == 0)?;
        let lease = Arc::new(());
        *slot = Arc::downgrade(&lease);
        Some(lease)
    }
}
// Stamp/source/catalog provenance is stored once in the set/source table.
// Ordinary facts allocate no geometry; flowed facts share the request snapshot.
#[derive(Clone)]
struct ScalarFact {
    source: u16,
    offer: Offer,
    metrics: TextMetrics,
    exclusions: Option<Arc<Vec<crate::FlowShape>>>,
}
const _: () = assert!(std::mem::size_of::<ScalarFact>() <= 48);
#[derive(Default)]
struct FactSet {
    entries: Vec<ScalarFact>,
    sources: Vec<Arc<RegionTextSource>>,
    /// The installed measurer's `TextMeasurer::height_free` when these facts
    /// were gathered: a fact then answers every height at its width.
    height_free: bool,
}
impl FactSet {
    /// A paragraph's fact at an offer. Under a measurer whose metrics never
    /// depend on the height offered (`TextMeasurer::height_free`) a fact at
    /// the same width answers every height, as the ordinary path's
    /// measurement cache does: an intrinsic width probe under a definite,
    /// min-content or max-content height is one measurement, not three.
    fn find(
        &self,
        stamp: &ParagraphStamp,
        offer: Offer,
        exclusions: &[crate::FlowShape],
    ) -> Option<usize> {
        self.entries.iter().position(|f| {
            self.sources[f.source as usize].stamp == *stamp
                && crate::flow::shapes_eq(
                    f.exclusions.as_deref().map_or(&[], Vec::as_slice),
                    exclusions,
                )
                && if self.height_free {
                    same_axis(f.offer.width, offer.width)
                } else {
                    same_offer(f.offer, offer)
                }
        })
    }
    fn push(&mut self, fact: ScalarFact) {
        // One exact requested allocation; no geometric growth beyond M768.
        if self.entries.capacity() == 0 {
            self.entries.reserve_exact(SPLIT_FACTS);
        }
        assert!(self.entries.len() < SPLIT_FACTS);
        self.entries.push(fact);
    }
}
fn same_axis(a: crate::AxisOffer, b: crate::AxisOffer) -> bool {
    use crate::AxisOffer::*;
    match (a, b) {
        (Definite(a), Definite(b)) => a.to_bits() == b.to_bits(),
        (MinContent, MinContent) | (MaxContent, MaxContent) => true,
        _ => false,
    }
}
fn same_offer(a: Offer, b: Offer) -> bool {
    same_axis(a.width, b.width) && same_axis(a.height, b.height)
}
fn same_metrics(a: TextMetrics, b: TextMetrics) -> bool {
    a.width.to_bits() == b.width.to_bits()
        && a.height.to_bits() == b.height.to_bits()
        && a.first_baseline.map(f32::to_bits) == b.first_baseline.map(f32::to_bits)
        && a.pending == b.pending
}

/// Explicit direct children of an independently sized, clipped View.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContentRegion {
    /// The fixed external box; candidate intrinsic sizes cannot size it.
    pub owner: NodeKey,
    /// The candidate content child.
    pub content: NodeKey,
    /// The real authored first-load placeholder child.
    pub pending: NodeKey,
}
/// External identities that are not the global authored/typing epoch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegionInputs {
    /// Host-owned font/catalog identity. Advance before using a changed catalog.
    pub catalog: u64,
    /// Consumer source-map/collection snapshot identity, including row epochs.
    pub consumer_revision: u64,
}
/// Opaque lifetime identity for one source/offer/catalog candidate.
#[derive(Clone, Debug)]
pub struct RegionTicket(Arc<()>);
impl PartialEq for RegionTicket {
    fn eq(&self, o: &Self) -> bool {
        Arc::ptr_eq(&self.0, &o.0)
    }
}
impl Eq for RegionTicket {}

#[derive(Clone, Debug)]
pub(crate) struct TextKey {
    stamp: ParagraphStamp,
    offer: Offer,
    exclusions: Option<Arc<Vec<crate::FlowShape>>>,
}
impl TextKey {
    fn exclusions(&self) -> &[crate::FlowShape] {
        self.exclusions.as_deref().map_or(&[], Vec::as_slice)
    }
}
impl PartialEq for TextKey {
    fn eq(&self, other: &Self) -> bool {
        self.stamp == other.stamp
            && same_offer(self.offer, other.offer)
            && crate::flow::shapes_eq(self.exclusions(), other.exclusions())
    }
}
/// One immutable first-missing request. Cloning shares its snapshot; no worker
/// sees the arena or computes geometry. Only the current request may complete.
/// Equality identifies that private request; cloning preserves its identity.
#[derive(Clone)]
pub struct RegionTextRequest(Arc<RequestData>);
impl PartialEq for RegionTextRequest {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for RegionTextRequest {}
struct RequestData {
    ticket: RegionTicket,
    key: TextKey,
    catalog: u64,
    source: Arc<RegionTextSource>,
    purpose: RegionRequestPurpose,
    _lease: Option<Arc<()>>,
}
/// One immutable canonical source per full paragraph stamp, shared by all exact
/// offers and widths while the full stamp is unchanged. It retains no Kernel,
/// Arena or worker. This is metric input only: color, decoration, href and native
/// source/selection maps are NOT included. A future native adapter must capture
/// that metadata at this SAME full stamp before queuing work, and retain it with
/// the returned shape. Kernel marker payloads do not prove native painting.
pub struct RegionTextSource {
    stamp: ParagraphStamp,
    paragraph: Paragraph,
    runs: Vec<(Box<str>, TextStyle)>,
    bytes: usize,
}
impl RegionTextSource {
    /// Retained UTF-8 length. Host artifacts and vector/string spare capacity are
    /// separate; the core also bounds run/node/offer counts.
    pub fn bytes(&self) -> usize {
        self.bytes
    }
    /// Exact source/paint/metric revision of this owned snapshot.
    pub fn stamp(&self) -> &ParagraphStamp {
        &self.stamp
    }
}
impl RegionTextRequest {
    /// Retention/delivery policy of this exact private request.
    pub fn purpose(&self) -> RegionRequestPurpose {
        self.0.purpose
    }
    /// Candidate provenance, independent of sibling typing epochs.
    pub fn ticket(&self) -> &RegionTicket {
        &self.0.ticket
    }
    /// Exact canonical paragraph identity (including paint/source revision).
    pub fn stamp(&self) -> &ParagraphStamp {
        &self.0.key.stamp
    }
    /// Exact typed offer discovered on the UI executor.
    pub fn offer(&self) -> Offer {
        self.0.key.offer
    }
    /// Resolved exclusions in this paragraph's content coordinates, owned by this offer.
    pub fn exclusions(&self) -> &[crate::FlowShape] {
        self.0.key.exclusions()
    }
    /// Font/catalog identity that must select the worker's shaping context.
    pub fn catalog(&self) -> u64 {
        self.0.catalog
    }
    /// Shared canonical source; multiple offers do not duplicate UTF-8.
    pub fn source(&self) -> &Arc<RegionTextSource> {
        &self.0.source
    }
    /// Borrow the owned immutable input for manual/worker measurement.
    pub fn with_request<T>(&self, f: impl FnOnce(&TextMeasureRequest<'_>) -> T) -> T {
        let runs: Vec<_> = self
            .0
            .source
            .runs
            .iter()
            .map(|(text, style)| TextRun {
                text: (&**text).into(),
                style: *style,
                edges: Default::default(),
                inline: None,
            })
            .collect();
        f(&TextMeasureRequest {
            atoms: Default::default(),
            exclusions: self.exclusions(),
            runs: &runs,
            paragraph: self.0.source.paragraph,
            width: self.offer().width,
            height: self.offer().height,
        })
    }
}
/// Final metrics and an owned opaque source/shape artifact for one exact offer.
/// The payload must own everything a native painter/selection reader needs;
/// passing a metrics-only marker is suitable only for kernel tests.
#[derive(Clone)]
pub struct RegionArtifact {
    request: RegionTextRequest,
    metrics: TextMetrics,
    payload: Rc<dyn Any>,
}
impl RegionArtifact {
    /// Exact source/offer proof of this retained artifact.
    pub fn request(&self) -> &RegionTextRequest {
        &self.request
    }
    /// Final metrics associated with the same artifact.
    pub fn metrics(&self) -> TextMetrics {
        self.metrics
    }
    /// The retained native artifact, borrowed without copying.
    pub fn payload<T: Any>(&self) -> Option<&T> {
        self.payload.downcast_ref()
    }
}
/// Immutable frame facts, kept even after a key is destroyed. `frames()` returns
/// origin-zero coordinates; `projected_frames(origin)` returns world coordinates
/// accumulated parent-first at that origin. Neither changes keys or extents.
#[derive(Clone, Debug)]
pub struct RegionFrame {
    /// Original generation; never resurrects arena membership or action routing.
    pub node: NodeKey,
    /// Border box in the coordinate space selected by the producing accessor.
    pub frame: Frame,
    /// Local scrollable content extent from the same pass.
    pub content: (f32, f32),
    /// Whether that content flows from the end of each axis, x then y.
    pub(crate) reversed: [bool; 2],
    // LLP 1043.000 D3: proof from the engine that produced this frame.
    pub(crate) height_measured: bool,
}

const OWNER: u16 = u16::MAX;
const _: () = assert!(REGION_NODES < OWNER as usize);

type Origin = (f32, f32);

fn shifted((x, y): Origin, shift: Option<Origin>) -> Origin {
    match shift {
        Some((dx, dy)) => (x + dx, y + dy),
        None => (x, y),
    }
}

#[derive(Clone, Copy)]
enum RegionPosition {
    Box(Origin),
    Hidden,
    Inline,
}

// The parent's ordinal always names the structural parent, including for cells
// whose coordinates the table grid supplies.
#[derive(Clone, Copy)]
struct RegionOffset {
    parent: u16,
    position: RegionPosition,
    moves: Option<std::num::NonZeroU16>,
}

#[derive(Clone, Copy, Default, PartialEq)]
struct RegionMoves {
    grid: Option<Origin>,
    safe_area: Option<Origin>,
    flat: Option<Origin>,
}

impl RegionPosition {
    // The published border origin and the origin for children. Ordinary
    // layout adds the zero fragmentation shift only to the visible border.
    fn place(self, parent: Origin, moves: &RegionMoves) -> Result<(Origin, Origin), LayoutError> {
        let from = shifted(parent, moves.grid);
        let (border, children) = match self {
            Self::Box(local) => {
                let at = shifted(from, Some(local));
                (
                    shifted((at.0 + 0., at.1 + 0.), moves.safe_area),
                    shifted(at, moves.safe_area),
                )
            }
            Self::Hidden => (from, from),
            Self::Inline => ((0., 0.), (0., 0.)),
        };
        if !border.0.is_finite() || !border.1.is_finite() {
            return Err(LayoutError::ContentRegion("projection overflow"));
        }
        // A flat row or group is placed in the grid alongside its children.
        // Its own frame must still be finite before any child can be read.
        Ok((
            border,
            moves.flat.map_or(children, |d| shifted(from, Some(d))),
        ))
    }
}

#[derive(Clone, Default)]
pub(crate) struct RegionGeometry {
    frames: Vec<RegionFrame>,
    offsets: Vec<RegionOffset>,
    moves: Vec<RegionMoves>,
    facts: BoxFacts,
    provisional_chrome: bool,
}

/// What a few boxes of a pass have beside their frames, by node, so a region
/// without them allocates nothing: a native field's editor box, a native
/// button's containing width, a padding or border other than none, and the
/// margins of a box that ignores the band (LLP 1123 D4), each as this pass
/// resolved it. They belong to the immutable pass, not every retained node.
#[derive(Clone, Default)]
pub(crate) struct BoxFacts {
    pub(crate) field_content: crate::id::IdMap<NodeKey, Frame>,
    pub(crate) button_bases: crate::id::IdMap<NodeKey, Option<f32>>,
    pub(crate) insets: crate::id::IdMap<NodeKey, crate::id::BoxInset>,
    pub(crate) margins: crate::id::IdMap<NodeKey, [f32; 4]>,
}
impl RegionGeometry {
    fn validate(&self, origin: Frame) -> Result<(), LayoutError> {
        if !origin.x.is_finite() || !origin.y.is_finite() {
            return Err(LayoutError::ContentRegion("projection overflow"));
        }
        if self.frames.len() > REGION_NODES || self.frames.len() != self.offsets.len() {
            return Err(LayoutError::ContentRegion("invalid projection geometry"));
        }
        Ok(())
    }

    fn place(&self, index: usize, parent: Origin) -> Result<(Origin, Origin), LayoutError> {
        let offset = self.offsets[index];
        let moves = offset.moves.map(|i| &self.moves[usize::from(i.get()) - 1]);
        offset
            .position
            .place(parent, moves.unwrap_or(&RegionMoves::default()))
    }

    fn project(&self, origin: Frame) -> Result<Vec<RegionFrame>, LayoutError> {
        self.validate(origin)?;
        let mut projected = Vec::with_capacity(self.frames.len());
        let mut ancestors = vec![(OWNER, (origin.x, origin.y))];
        for (index, local) in self.frames.iter().enumerate() {
            let parent = self.offsets[index].parent;
            while ancestors.last().is_some_and(|&(i, _)| i != parent) {
                ancestors.pop();
            }
            let (_, from) = ancestors
                .last()
                .ok_or(LayoutError::ContentRegion("invalid projection parent"))?;
            let ((x, y), children) = self.place(index, *from)?;
            projected.push(RegionFrame {
                frame: Frame {
                    x,
                    y,
                    ..local.frame
                },
                ..*local
            });
            if self
                .offsets
                .get(index + 1)
                .is_some_and(|o| o.parent == index as u16)
            {
                ancestors.push((index as u16, children));
            }
        }
        Ok(projected)
    }

    fn frame(&self, node: NodeKey, origin: Frame) -> Option<Frame> {
        self.validate(origin).ok()?;
        let index = self.frames.iter().position(|f| f.node == node)?;
        let mut chain = vec![index];
        let mut at = index;
        while self.offsets[at].parent != OWNER {
            let parent = self.offsets[at].parent as usize;
            if parent >= at {
                return None;
            }
            chain.push(parent);
            at = parent;
        }
        let mut placed = ((origin.x, origin.y), (origin.x, origin.y));
        for i in chain.into_iter().rev() {
            placed = self.place(i, placed.1).ok()?;
        }
        let (x, y) = placed.0;
        Some(Frame {
            x,
            y,
            ..self.frames[index].frame
        })
    }
}
/// Immutable accepted geometry plus the exact pinned artifacts that produced it.
#[derive(Clone)]
pub struct RegionPublication {
    ticket: RegionTicket,
    inputs: RegionInputs,
    geometry: Rc<RegionGeometry>,
    facts: Arc<FactSet>,
    _lease: Option<Arc<()>>,
    artifacts: Vec<RegionArtifact>,
    paints: Vec<(NodeKey, usize)>,
}
impl RegionPublication {
    /// The accepted source/offer lifetime proof.
    pub fn ticket(&self) -> &RegionTicket {
        &self.ticket
    }
    /// Accepted catalog and consumer snapshot. Never replace these with current
    /// row epochs when displaying an older publication.
    pub fn inputs(&self) -> RegionInputs {
        self.inputs
    }
    /// Origin-zero flattened frames in paint order. Adding a nonzero origin to
    /// these flattened coordinates is not bit-equivalent to ordinary layout's
    /// parent-first f32 accumulation. Use `projected_frames` or `frame` for that
    /// projection; these local coordinates remain immutable source geometry.
    pub fn frames(&self) -> &[RegionFrame] {
        &self.geometry.frames
    }
    /// Local native editor content box from this accepted layout pass. It stays
    /// unchanged when frames are projected at another origin, and never reads
    /// live arena styles or aliases a node whose slot was reused.
    pub fn field_content_rect(&self, node: NodeKey) -> Option<Frame> {
        self.geometry.facts.field_content.get(&node).copied()
    }
    /// Origin-zero content box from the accepted pass, including its resolved
    /// padding and border. It never reads the live candidate's style.
    pub fn content_rect(&self, node: NodeKey) -> Option<Frame> {
        let frame = self.frames().iter().find(|f| f.node == node)?.frame;
        let inset = self
            .geometry
            .facts
            .insets
            .get(&node)
            .copied()
            .unwrap_or_default();
        Some(Frame {
            x: frame.x + inset.padding[0] + inset.border[0],
            y: frame.y + inset.padding[1] + inset.border[1],
            width: (frame.width
                - inset.padding[0]
                - inset.padding[2]
                - inset.border[0]
                - inset.border[2])
                .max(0.),
            height: (frame.height
                - inset.padding[1]
                - inset.padding[3]
                - inset.border[1]
                - inset.border[3])
                .max(0.),
        })
    }
    /// Default: all retained offers. Split profile: final paint owners only.
    pub fn artifacts(&self) -> &[RegionArtifact] {
        &self.artifacts
    }
    /// Artifact at this publication's final paragraph inner width. Native
    /// painters must consume this owner, never cold-shape current live source.
    pub fn paint_artifact(&self, node: NodeKey) -> Option<&RegionArtifact> {
        self.paints
            .iter()
            .find(|(k, _)| *k == node)
            .map(|(_, i)| &self.artifacts[*i])
    }
    /// Project all accepted frames in paint order with ordinary layout's exact
    /// parent-first f32 additions. Only origin.x/y are used; old widths/heights
    /// and content extents remain unchanged. Visible inline runs remain zero frames.
    ///
    /// One bounded O(W) pass, no arena reads or mutation. All results are checked
    /// before returning; an invalid/nonfinite projection returns an error, not
    /// a partial array. Native consumers must not translate a cached projection
    /// from a different origin and call it this projection.
    pub fn projected_frames(&self, origin: Frame) -> Result<Vec<RegionFrame>, LayoutError> {
        self.geometry.project(origin)
    }
    /// The same parent-first projection for one key, without squeezing its
    /// original dimensions. A bounded key scan plus ancestor walk; unknown keys
    /// or nonfinite/overflowing projections return None. No live arena lookup.
    pub fn frame(&self, node: NodeKey, origin: Frame) -> Option<Frame> {
        self.geometry.frame(node, origin)
    }
}
/// Explicit selection: no implicit live-content paint fallback while Pending.
#[derive(Clone)]
pub enum RegionSelection {
    /// Real authored placeholder; no accepted content yet.
    Pending(NodeKey),
    /// Owned accepted content, possibly from an older request/width/catalog.
    Accepted(Rc<RegionPublication>),
}
/// One shell publication plus selected content provenance.
#[derive(Clone)]
pub struct RegionLayoutReceipt {
    /// Shell/selected live-key frame changes for this turn.
    pub shell: LayoutReceipt,
    /// Current owner border box; also the clip (trial requires zero edges).
    pub origin: Frame,
    /// The branch a host must present.
    pub selection: RegionSelection,
    /// Whether accepted geometry matches the requested source/offer/inputs now.
    /// False means no current collection measurements, even for still-live keys.
    /// With no pending text request this can also mean both split reservations
    /// are occupied. The independent shell still publishes; a later compute may
    /// resume after an old lease drops. No timer or native wake is implied.
    pub current: bool,
}
impl RegionLayoutReceipt {
    /// A measurement-eligible frame, absent for retained older publications.
    /// Pair with `RegionPublication::inputs`, not a later collection snapshot.
    pub fn current_frame(&self, node: NodeKey) -> Option<Frame> {
        if !self.current {
            return None;
        }
        match &self.selection {
            RegionSelection::Accepted(p) => p.frame(node, self.origin),
            _ => None,
        }
    }
}

/// Retention owned by the current kernel region, excluding copies/handles held
/// by callers and opaque native payload bytes. UTF-8 is counted once per source
/// allocation within each publication/candidate, never once per offered width.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RegionRetention {
    /// Accepted immutable source bytes (old content may still be displayed).
    pub accepted_source_bytes: usize,
    /// Candidate immutable source bytes across discovery turns.
    pub candidate_source_bytes: usize,
    /// Bytes shared by Arc between the two categories (not a second allocation).
    pub shared_source_bytes: usize,
    /// Deduplicated UTF-8 bytes owned across accepted and candidate sources.
    pub total_source_bytes: usize,
    /// Accepted artifacts: all exact offers by default, final owners in SplitFacts.
    /// Payload sizes and externally extracted native objects are host-budgeted.
    pub accepted_offers: usize,
    /// Default ready answers plus pending request; split final owners plus a
    /// pending final request. Scalar-only answers are counted separately below.
    pub candidate_offers: usize,
    /// Exact scalar facts (default: same count as accepted retained offers).
    pub accepted_facts: usize,
    /// Candidate scalar facts plus a pending measurement slot (default: offers).
    pub candidate_facts: usize,
}

#[cfg(test)]
mod split_storage_tests {
    use super::*;

    #[test]
    fn visible_borders_normalize_negative_zero_but_children_keep_the_placement_origin() {
        let moves = RegionMoves::default();
        let (border, children) = RegionPosition::Box((-0., -0.))
            .place((-0., -0.), &moves)
            .unwrap();
        assert_eq!(border.1.to_bits(), 0.0_f32.to_bits());
        let (hidden, _) = RegionPosition::Hidden.place(children, &moves).unwrap();
        assert_eq!(hidden.1.to_bits(), (-0.0_f32).to_bits());
    }

    #[test]
    fn scalar_allocation_uses_exact_fixed_capacity_without_payload_owners() {
        let mut facts = FactSet::default();
        for _ in 0..SPLIT_FACTS {
            facts.push(ScalarFact {
                source: 0,
                offer: Offer::definite(1., 1.),
                metrics: TextMetrics::default(),
                exclusions: None,
            });
        }
        assert_eq!(facts.entries.len(), 768);
        assert_eq!(facts.entries.capacity(), 768);
        assert_eq!(std::mem::size_of::<ScalarFact>(), 48);
        assert_eq!(
            facts.entries.capacity() * std::mem::size_of::<ScalarFact>(),
            36_864
        );
        assert_eq!(
            2 * facts.entries.capacity() * std::mem::size_of::<ScalarFact>(),
            73_728
        );
        assert!(facts.entries.capacity() * std::mem::size_of::<ScalarFact>() <= 36 * 1024);
        facts.sources.reserve_exact(SPLIT_PAINTS);
        assert_eq!(facts.sources.capacity(), 192);
        assert_eq!(std::mem::size_of::<RegionFrame>(), 36);
        assert_eq!(std::mem::size_of::<RegionOffset>(), 16);
        assert_eq!(
            REGION_NODES
                * (std::mem::size_of::<RegionFrame>() + std::mem::size_of::<RegionOffset>()),
            212_992
        );
        let mut final_owners: Vec<RegionArtifact> = Vec::new();
        final_owners.reserve_exact(SPLIT_PAINTS);
        assert_eq!(final_owners.capacity(), 192);
        let mut final_ordinals: Vec<(NodeKey, usize)> = Vec::new();
        final_ordinals.reserve_exact(SPLIT_PAINTS);
        assert_eq!(final_ordinals.capacity(), 192);
        eprintln!("scalar_fact_bytes={} fact_capacity={} source_slot_bytes={} source_capacity={} frame_bytes={} offset_bytes={}",
            std::mem::size_of::<ScalarFact>(), facts.entries.capacity(),
            std::mem::size_of::<Arc<RegionTextSource>>(), facts.sources.capacity(),
            std::mem::size_of::<RegionFrame>(), std::mem::size_of::<RegionOffset>());
    }
}
