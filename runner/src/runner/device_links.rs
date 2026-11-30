//! The device capabilities a host links that are generic over its data
//! source (LLP 1047 D3; LLP 1069's device requests): each capability's
//! entries, or `None` when the artifact doesn't link it, so its code is gone.
//! Native hosts and tests boot with every one ([`DeviceLinks::ALL`], set by
//! the plain boots); the web host passes what its entry registered
//! ([`Runner::set_device_links`]), from what the plan and its data module use
//! ([`crate::uses`]). A plan that uses one unlinked is refused at boot, by
//! name; a request that reaches one unlinked is refused as unlinked.

use super::Runner;
use crate::DataSource;

/// `openAuthSession` (LLP 1069.006): the entries of [`crate::auth`] that
/// check a session, which the core reaches from an agent's answer. Settling
/// and delivering an outcome stay in the core: an unlinked host refuses a
/// session with them.
pub struct AuthLinks<D: DataSource> {
    /// A held session's answer, checked before the hold is spent.
    pub check_answer: fn(&mut Runner<D>, u64, &str) -> Result<(), String>,
}

/// A host command's ruling: [`crate::commands::request`]'s arms.
pub type CommandLink<D> = fn(&mut Runner<D>, &str) -> String;

/// An answer to a held command, the agent's or the host's, and a host's
/// refusal, for its journal line.
pub type AnswerLink<D> = fn(&mut Runner<D>, &str, Option<&str>);

/// An agent's files for a file input's hold, checked.
pub type PickCheck<D> = fn(&Runner<D>, Option<exact_kernel::ViewId>, &str) -> Result<(), String>;

/// `input type="file"` and `showPicker` (LLP 1069.002):
/// [`super::picker`]'s entries the core reaches, from the agent and a hold.
pub struct PickerLinks<D: DataSource> {
    /// What `showPicker(id)` names.
    pub picker: fn(&Runner<D>, &str) -> Option<super::PickerRequest>,
    /// `showPicker(id)` held for the agent.
    pub hold: fn(&mut Runner<D>, &str) -> Result<u64, String>,
    /// A file input activated by view, including one with no authored id.
    pub hold_view: fn(&mut Runner<D>, exact_kernel::ViewId) -> Result<u64, String>,
    /// A picked file's name under `app:/tmp/picked/`.
    pub picked_path: fn(&mut Runner<D>, &str) -> String,
    /// An agent's files, checked against the input before the hold is spent.
    pub check: PickCheck<D>,
}

impl<D: DataSource> Clone for PickerLinks<D> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<D: DataSource> Copy for PickerLinks<D> {}

impl<D: DataSource> PickerLinks<D> {
    /// [`super::picker`]'s entries.
    pub const LINKED: PickerLinks<D> = PickerLinks {
        picker: Runner::<D>::picker,
        hold: Runner::<D>::hold_picker,
        hold_view: Runner::<D>::hold_picker_view,
        picked_path: Runner::<D>::picked_path,
        check: Runner::<D>::check_pick,
    };
}

/// `share(…)` (LLP 1069.003) and `showFile(…)` (LLP 1069.012): their rulings
/// and hold answers, linked together under `Capability::Share`.
pub struct ShareLinks<D: DataSource> {
    /// `share` command ruling (`exact_command`).
    pub share: CommandLink<D>,
    /// `share` hold answer journal line.
    pub share_answered: AnswerLink<D>,
    /// `showFile` command ruling (`exact_command`).
    pub show_file: CommandLink<D>,
    /// `showFile` hold answer journal line.
    pub show_file_answered: AnswerLink<D>,
}

impl<D: DataSource> Clone for ShareLinks<D> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<D: DataSource> Copy for ShareLinks<D> {}

impl<D: DataSource> ShareLinks<D> {
    /// Linked [`crate::share`] and [`crate::show_file`] entries.
    pub const LINKED: ShareLinks<D> = ShareLinks {
        share: crate::share::request::<D>,
        share_answered: crate::share::answered::<D>,
        show_file: crate::show_file::request::<D>,
        show_file_answered: crate::show_file::answered::<D>,
    };
}

/// What a runner links of the device capabilities.
pub struct DeviceLinks<D: DataSource> {
    /// `openAuthSession` (LLP 1069.006).
    pub auth: Option<AuthLinks<D>>,
    /// `share(…)` (LLP 1069.003) and `showFile(…)` (LLP 1069.012).
    pub share: Option<ShareLinks<D>>,
    /// `saveFile` (LLP 1069.010 D3) and the file pickers (D2): their rulings.
    pub documents: Option<(CommandLink<D>, CommandLink<D>)>,
    /// `input type="file"` and `showPicker` (LLP 1069.002).
    pub picker: Option<PickerLinks<D>>,
}

impl<D: DataSource> Clone for AuthLinks<D> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<D: DataSource> Copy for AuthLinks<D> {}

impl<D: DataSource> Clone for DeviceLinks<D> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<D: DataSource> Copy for DeviceLinks<D> {}

impl<D: DataSource> AuthLinks<D> {
    /// [`crate::auth`]'s entries.
    pub const LINKED: AuthLinks<D> = AuthLinks {
        check_answer: crate::auth::check_answer::<D>,
    };
}

impl<D: DataSource> DeviceLinks<D> {
    /// Every device capability.
    pub const ALL: DeviceLinks<D> = DeviceLinks {
        auth: Some(AuthLinks::LINKED),
        share: Some(ShareLinks::LINKED),
        documents: Some((
            crate::save_file::request::<D>,
            crate::file_pickers::request::<D>,
        )),
        picker: Some(PickerLinks::LINKED),
    };

    /// The core alone.
    pub const CORE: DeviceLinks<D> = DeviceLinks {
        auth: None,
        share: None,
        documents: None,
        picker: None,
    };
}

impl<D: DataSource> Runner<D> {
    /// This runner, linking every device capability: the plain boots'.
    pub(crate) fn linking_every_device(mut self) -> Self {
        self.device_links = DeviceLinks::ALL;
        self
    }

    /// What this runner links of the device capabilities: the web host's
    /// entry sets it after boot; the plain boots link every one.
    pub fn set_device_links(&mut self, links: DeviceLinks<D>) {
        self.device_links = links;
    }

    /// What this runner links of the device capabilities.
    pub fn device_links(&self) -> DeviceLinks<D> {
        self.device_links
    }
}
