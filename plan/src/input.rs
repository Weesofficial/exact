//! Shared input to plan admission. Only a decoder can attest to validation.
use crate::{Plan, PlanError};

pub(crate) enum Lending {
    All(&'static [u8]),
    Pools(&'static [u8]),
}

impl Plan {
    /// This plan's bytes through the decoder of its own surface's hosts
    /// (LLP 1101.003 D9): how a tool that reads a plan of either surface, a
    /// type generator, checks one a caller built.
    pub fn redecode(&self) -> Result<Plan, PlanError> {
        let bytes = self.encode();
        match self.surface.as_str() {
            "terminal" => Plan::decode_terminal(&bytes),
            _ => Plan::decode(&bytes),
        }
    }
}

/// Shared plan reference: `Arc<Plan>` on `std` targets (supporting `ExactApp` multi-window
/// sharing per `LLP 1212.000` D1), `Rc<Plan>` on `no_std` targets.
#[cfg(not(exact_core_no_std))]
pub type PlanRef = alloc::sync::Arc<Plan>;
#[cfg(exact_core_no_std)]
/// Shared plan on targets without atomic reference counting.
pub type PlanRef = alloc::rc::Rc<Plan>;

/// The plan a session holds for as long as it lives, shared by reference count with the
/// engine and the sites built on it. A caller that hands its plan over, or shares it, is
/// not copied; a caller that only lends its plan keeps it, and the session holds a copy.
pub trait IntoPlan {
    /// Obtain the shared plan without a validation guarantee.
    fn into_plan(self) -> PlanRef;

    /// Keep the decoder’s guarantee when this is an immutable input.
    fn into_input(self) -> PlanInput
    where
        Self: Sized,
    {
        PlanInput(self.into_plan(), None)
    }
}

/// A decoded plan keeps its validation mask only while the plan is immutable.
/// Extracting a bare PlanRef loses the proof, even if the caller shares it again.
#[derive(Clone)]
pub struct PlanInput(PlanRef, Option<u128>);

impl PlanInput {
    /// Decode and validate under exactly the selected format tables.
    pub fn decode<const TABLES: u128>(bytes: &[u8]) -> Result<Self, PlanError> {
        Self::decode_product::<TABLES, true>(bytes)
    }

    /// Keep the validation proof for the product's selected owned decoder.
    pub fn decode_product<const TABLES: u128, const PAGED: bool>(
        bytes: &[u8],
    ) -> Result<Self, PlanError> {
        let plan = Plan::decode_product::<TABLES, PAGED>(bytes)?;
        Ok(Self(PlanRef::new(plan), Some(TABLES)))
    }

    /// Validate a permanent mapping, borrowing node rows, strings, bytecode and data.
    pub fn decode_mapped<const TABLES: u128>(bytes: &'static [u8]) -> Result<Self, PlanError> {
        let plan = Plan::decode_admitted_mapped::<TABLES>(bytes)?;
        Ok(Self(PlanRef::new(plan), Some(TABLES)))
    }

    /// Keep the validation proof unless a portable page needs a host binding.
    pub fn for_page_target(mut self, target: &str) -> Result<Self, &'static str> {
        if self.0.needs_page_target() {
            PlanRef::make_mut(&mut self.0).bind_page_target(target)?;
            self.1 = None;
        } else {
            self.0.check_page_target(target)?;
        }
        Ok(self)
    }

    /// Borrow the shared allocation. A copy-on-write edit detaches the caller.
    pub fn plan(&self) -> &PlanRef {
        &self.0
    }

    /// Lend the plan and its validation guarantee together.
    pub fn view(&self) -> PlanView<'_> {
        PlanView(&self.0, self.1)
    }
}

impl IntoPlan for PlanInput {
    fn into_plan(self) -> PlanRef {
        self.0
    }

    fn into_input(self) -> PlanInput {
        self
    }
}
impl IntoPlan for PlanRef {
    fn into_plan(self) -> PlanRef {
        self
    }
}
impl IntoPlan for &PlanRef {
    fn into_plan(self) -> PlanRef {
        self.clone()
    }
}
#[cfg(not(exact_core_no_std))]
impl IntoPlan for alloc::rc::Rc<Plan> {
    fn into_plan(self) -> PlanRef {
        alloc::sync::Arc::new((*self).clone())
    }
}
#[cfg(not(exact_core_no_std))]
impl IntoPlan for &alloc::rc::Rc<Plan> {
    fn into_plan(self) -> PlanRef {
        alloc::sync::Arc::new((**self).clone())
    }
}
impl IntoPlan for Plan {
    fn into_plan(self) -> PlanRef {
        PlanRef::new(self)
    }
}
impl IntoPlan for &Plan {
    fn into_plan(self) -> PlanRef {
        PlanRef::new(self.clone())
    }
}

/// An admission pass can reuse validation only for the same immutable plan
/// and table mask. Page selection also changes instruction operand checks.
pub struct PlanView<'p>(&'p Plan, Option<u128>);

impl<'p> From<&'p Plan> for PlanView<'p> {
    fn from(plan: &'p Plan) -> Self {
        Self(plan, None)
    }
}

impl<'p> PlanView<'p> {
    /// Return the plan after checking all references under the requested mask.
    pub fn validated<const TABLES: u128>(self) -> Result<&'p Plan, PlanError> {
        if self.1 != Some(TABLES) {
            self.0.validate_admitted::<TABLES>()?;
        }
        Ok(self.0)
    }
}

/// The fixed text session admits only font and type metadata, the leaf and its binding.
pub const TEXT_ROOT_TABLES: u128 = {
    use crate::table_id::*;
    (1 << TYPES) | (1 << STACKS) | (1 << STACK_MEMBERS) | (1 << NODES) | (1 << BINDINGS)
};

/// The Format 7 table groups a product can decode. The wire reader and the
/// validation pass must select the same groups for a given plan.
#[derive(Clone, Copy)]
pub struct Tables {
    /// Component and frame records for typed routes or compiled components.
    pub components: bool,
    /// Resource pagination metadata, independent of code pool paging.
    pub paginated: bool,
    /// Shared arithmetic functions.
    #[cfg(exact_functions)]
    pub functions: bool,
    /// Private failure actions for mutations.
    pub failures: bool,
    /// Fallback JSON members for failed HTTP requests.
    pub refusals: bool,
    /// Sources whose answers are kept up to date.
    #[cfg(exact_live_reads)]
    pub lives: bool,
    /// Expressions read when gated or keyed one-shots arm.
    pub timer_delays: bool,
    /// Declared scalar literals for omitted fields.
    #[cfg(exact_field_defaults)]
    pub field_defaults: bool,
}

/// Validate a view with the selected table groups and resource page policy.
pub type Validator = for<'a> fn(PlanView<'a>, bool) -> Result<&'a Plan, PlanError>;

impl Tables {
    const fn base(components: bool, paginated: bool) -> u128 {
        use crate::table_id::*;
        let mut mask = if cfg!(exact_text_root) {
            TEXT_ROOT_TABLES
        } else {
            BASE_MASK
        };
        if components {
            mask |= COMPONENT_MASK | FRAMES_MASK;
        }
        if paginated {
            mask |= PAGINATED_MASK;
        }
        mask
    }

    /// Table IDs the wire reader may admit for this product.
    pub const fn mask(&self) -> u128 {
        let mut mask = Self::base(self.components, self.paginated);
        #[cfg(exact_functions)]
        if self.functions {
            mask |= crate::table_id::FUNCTION_MASK;
        }
        if self.failures {
            mask |= crate::table_id::FAILURE_MASK;
        }
        if self.refusals {
            mask |= crate::table_id::REFUSAL_MASK;
        }
        #[cfg(exact_live_reads)]
        if self.lives {
            mask |= crate::table_id::LIVE_MASK;
        }
        #[cfg(exact_field_defaults)]
        if self.field_defaults {
            mask |= crate::table_id::DEFAULT_MASK;
        }
        if self.timer_delays {
            mask |= crate::table_id::TIMER_MASK;
        }
        mask
    }

    /// Choose a specialized entry so unused tables have no validation code.
    pub const fn validator(&self) -> Validator {
        use crate::table_id::{FAILURE_MASK, REFUSAL_MASK, TIMER_MASK};
        macro_rules! specialized {
            ($extra:expr) => {{
                const BASE: u128 = Tables::base(false, false) | $extra;
                const COMPONENT: u128 = Tables::base(true, false) | $extra;
                const RESOURCES: u128 = Tables::base(false, true) | $extra;
                const ALL: u128 = Tables::base(true, true) | $extra;
                match (self.components, self.paginated) {
                    (false, false) => Self::check::<BASE, BASE>,
                    (true, false) => Self::check::<COMPONENT, COMPONENT>,
                    (false, true) => Self::check::<BASE, RESOURCES>,
                    (true, true) => Self::check::<COMPONENT, ALL>,
                }
            }};
        }
        macro_rules! select {
            ($extra:expr) => {{
                #[cfg(exact_field_defaults)]
                if self.field_defaults {
                    return specialized!($extra | crate::table_id::DEFAULT_MASK);
                }
                specialized!($extra)
            }};
        }
        macro_rules! functions {
            ($extra:expr) => {{
                #[cfg(exact_functions)]
                if self.functions {
                    return select!($extra | crate::table_id::FUNCTION_MASK);
                }
                select!($extra)
            }};
        }
        macro_rules! refusals {
            ($extra:expr) => {{
                if self.refusals {
                    functions!($extra | REFUSAL_MASK)
                } else {
                    functions!($extra)
                }
            }};
        }
        macro_rules! failures {
            ($extra:expr) => {{
                #[cfg(exact_live_reads)]
                if self.lives {
                    return refusals!($extra | crate::table_id::LIVE_MASK);
                }
                refusals!($extra)
            }};
        }
        match (self.timer_delays && TIMER_MASK != 0, self.failures) {
            (false, false) => failures!(0),
            (true, false) => failures!(TIMER_MASK),
            (false, true) => failures!(FAILURE_MASK),
            (true, true) => failures!(TIMER_MASK | FAILURE_MASK),
        }
    }

    fn check<const ORDINARY: u128, const RESOURCES: u128>(
        input: PlanView<'_>,
        pages: bool,
    ) -> Result<&Plan, PlanError> {
        if pages {
            input.validated::<RESOURCES>()
        } else {
            input.validated::<ORDINARY>()
        }
    }
}
