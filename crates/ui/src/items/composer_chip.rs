//! The chips attached to a [`Composer`](crate::Composer), and the focus of their ×: the composer
//! keeps the keyboard's place when one goes.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, FocusHandle, Window};

use crate::{AttachmentChip, ContextChip};

/// A chip attached to a [`Composer`](crate::Composer): a [`ContextChip`] or an
/// [`AttachmentChip`]. The composer owns its ×'s focus: when a chip goes with the focus on its ×,
/// the focus goes to the previous chip's ×, else the next one's, else the field.
pub struct ComposerChip(Chip);

enum Chip {
    Context(ContextChip),
    Attachment(AttachmentChip),
}

impl From<ContextChip> for ComposerChip {
    fn from(chip: ContextChip) -> Self {
        Self(Chip::Context(chip))
    }
}

impl From<AttachmentChip> for ComposerChip {
    fn from(chip: AttachmentChip) -> Self {
        Self(Chip::Attachment(chip))
    }
}

impl std::fmt::Debug for ComposerChip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("ComposerChip").field(self.id()).finish()
    }
}

impl ComposerChip {
    /// The chip's id.
    pub(crate) fn id(&self) -> &ElementId {
        match &self.0 {
            Chip::Context(chip) => chip.id(),
            Chip::Attachment(chip) => chip.id(),
        }
    }

    /// Whether it is attached to the message (an image, a file), not an item it is about: it goes
    /// with the message, blank text or not.
    pub(crate) fn is_attachment(&self) -> bool {
        matches!(self.0, Chip::Attachment(_))
    }

    /// The chip, its × focused through `remove`.
    pub(crate) fn into_element(self, remove: FocusHandle) -> AnyElement {
        match self.0 {
            Chip::Context(chip) => chip.remove_focus(remove).into_any_element(),
            Chip::Attachment(chip) => chip.remove_focus(remove).into_any_element(),
        }
    }
}

/// The focus of the × of the chips `ids` of the row `id`, in their order, each kept while its chip
/// is: as the row was last drawn, the focus on a × whose chip is gone goes to the previous chip
/// still there, else the next one, else to `field`: a chip removed from the keyboard. A click on a
/// × doesn't focus it, so the focus stays where it was.
pub(crate) fn remove_focus(
    id: &ElementId,
    ids: &[ElementId],
    field: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) -> Vec<FocusHandle> {
    let kept = window.use_keyed_state((id.clone(), "remove-focus"), cx, |_, _| {
        Vec::<(ElementId, FocusHandle)>::new()
    });
    let before = kept.read(cx).clone();
    let handles: Vec<FocusHandle> = ids
        .iter()
        .map(|chip| {
            before
                .iter()
                .find(|(was, _)| was == chip)
                .map_or_else(|| cx.focus_handle(), |(_, focus)| focus.clone())
        })
        .collect();
    let still = |(was, _): &(ElementId, FocusHandle)| ids.iter().position(|chip| chip == was);
    if let Some(gone) = before
        .iter()
        .position(|entry| still(entry).is_none() && entry.1.is_focused(window))
    {
        let target = before[..gone]
            .iter()
            .rev()
            .find_map(still)
            .or_else(|| before[gone + 1..].iter().find_map(still))
            .map_or_else(|| field.clone(), |index| handles[index].clone());
        window.focus(&target, cx);
    }
    kept.update(cx, |kept, _| {
        *kept = ids.iter().cloned().zip(handles.iter().cloned()).collect();
    });
    handles
}
