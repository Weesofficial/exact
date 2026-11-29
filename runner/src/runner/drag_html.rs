//! @ref LLP 1094.000 D19 — a drag's formatted text as the commit hands it
//! on. The markup the compiler bound (`dataTransferMarkup`) reaches no host:
//! it is read into its canonical form (`dataTransferHtml`) against the node's
//! admitted files and pictures, and read again whenever any of the three
//! changes, so a picture follows the files it shows.

use super::drag_files::{set_or_clear, DragPart, Refusal};
use super::*;
use exact_kernel::{Op, PropId, ViewId};

/// A node's formatted text as bound, and what it is admitted against.
#[derive(Default)]
pub(crate) struct DragHtml {
    markup: String,
    files: Vec<String>,
    pictures: Vec<String>,
    /// Whether `files` as bound hold an entry: `pictures` count only while
    /// they hold none, so every host agrees on which count.
    bound_files: bool,
    /// Whether the last batch set the formatted text, so a change that
    /// leaves none clears it.
    set: bool,
    /// The batch's last op of the node's drag props, which the formatted
    /// text follows, while the batch changed one of them.
    after: Option<usize>,
}

impl<D: DataSource> Runner<D> {
    pub(super) fn html_files(&mut self, id: ViewId, at: usize, bound: bool, admitted: &str) {
        let state = self.drag_html.entry(id).or_default();
        state.files = lines(admitted);
        state.bound_files = bound;
        state.after = Some(at);
    }

    pub(super) fn html_pictures(&mut self, id: ViewId, at: usize, admitted: &str) {
        let state = self.drag_html.entry(id).or_default();
        state.pictures = lines(admitted);
        state.after = Some(at);
    }

    pub(super) fn html_markup(&mut self, id: ViewId, at: usize, markup: &str) {
        let state = self.drag_html.entry(id).or_default();
        markup.clone_into(&mut state.markup);
        state.after = Some(at);
    }

    /// The formatted text of each node the batch changed, and the op it
    /// follows, its refusals journaled once while they stand.
    pub(super) fn admit_drag_html(&mut self) -> Vec<(usize, Op)> {
        let mut out = Vec::new();
        let changed: Vec<ViewId> = (self.drag_html.iter())
            .filter(|(_, s)| s.after.is_some())
            .map(|(id, _)| *id)
            .collect();
        for id in changed {
            let state = self.drag_html.get_mut(&id).expect("listed above");
            let after = state.after.take().expect("listed above");
            if state.markup.is_empty() && !state.set {
                continue;
            }
            let (html, refused) = admitted_html(state);
            state.set = !html.is_empty();
            self.journal_drag(id, DragPart::Html, refused);
            out.push((after, set_or_clear(id, PropId::DataTransferHtml, html)));
        }
        out
    }
}

/// The canonical form of `state`'s markup, and why each part it left out
/// was refused.
pub(super) fn admitted_html(state: &DragHtml) -> (String, Vec<Refusal>) {
    if state.markup.is_empty() {
        return (String::new(), Vec::new());
    }
    let files: Vec<&str> = state.files.iter().map(String::as_str).collect();
    let pictures: Vec<&str> = state.pictures.iter().map(String::as_str).collect();
    let canonical = exact_plan::canonical_html(
        &state.markup,
        &files,
        &pictures,
        !state.bound_files,
        &is_role,
    );
    let refused = (canonical.refused.into_iter())
        .map(|line| Refusal {
            what: line.clone(),
            line,
        })
        .collect();
    (canonical.html, refused)
}

/// A detached runner's formatted text (`document_tree`): the markup read
/// against the files and pictures it admitted.
pub(super) fn detached_html(
    markup: &str,
    files: &str,
    pictures: &str,
    bound_files: bool,
) -> String {
    let state = DragHtml {
        markup: markup.to_owned(),
        files: lines(files),
        pictures: lines(pictures),
        bound_files,
        ..DragHtml::default()
    };
    admitted_html(&state).0
}

/// Whether `name` is one of the kernel's colour roles, as `-exact-<name>`
/// names it (LLP 1095).
fn is_role(name: &str) -> bool {
    exact_kernel::style::roles::role(&format!("-exact-{name}")).is_some()
}

fn lines(joined: &str) -> Vec<String> {
    joined
        .split('\n')
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect()
}
