//! The title bar's actions show their name and key while the bar has room and only their icon when it has
//! not. The room comes from what the bar measured of its last frame, not of this one, since the layout that
//! says how wide the other parts are is only known after the actions are placed.

use std::collections::HashMap;

use gpui::{AnyElement, App, Bounds, EntityId, Pixels, SharedString};

use crate::viewer::{ActionForm, ActionWidths, fit_actions};

/// An action of the bar, in order of importance, the most important first. A name tells what an icon
/// cannot: "Open PR" is the verb of the one thing the reader may still do to the review, the issue's number
/// says which issue, the host's name says where the link goes. Jump's magnifier is the one icon that needs no
/// name, and its key is in the tooltip, so it turns to its icon first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) enum ActionKey {
    OpenPr,
    Issue,
    Host,
    CopyLink,
    Jump,
}

/// How a child of the bar takes its share of the width.
#[derive(Debug, Clone)]
pub(super) enum PartRole {
    /// Keeps its width.
    Fixed,
    /// The PR's name and title: cut once every action is an icon, so it counts at its full width, which is
    /// its width now and what the cut took off, as the bar read it.
    Title,
    /// A branch chip: cut with the title, so it counts at this, its full width.
    Cut(Pixels),
    /// Takes what is left.
    Spacer,
    Action(ActionKey, SharedString),
}

/// One child of the bar and how it takes room.
pub(super) struct Part {
    role: PartRole,
    element: AnyElement,
}

impl Part {
    pub(super) fn new(role: PartRole, element: impl gpui::IntoElement) -> Self {
        Self {
            role,
            element: element.into_any_element(),
        }
    }

    pub(super) fn split(parts: Vec<Self>) -> (Vec<PartRole>, Vec<AnyElement>) {
        parts
            .into_iter()
            .map(|part| (part.role, part.element))
            .unzip()
    }
}

/// What the bar knows of its last frame.
#[derive(Debug, Default)]
pub(super) struct TitleBarFit {
    measured: Option<Measured>,
    /// What each action measured when it last showed its name, with that name: the width of its other form
    /// cannot be read from a frame that drew only the icon.
    labelled: HashMap<ActionKey, (SharedString, Pixels)>,
    /// How much of the PR's title the bar cut off in the last frame.
    title_overhang: Pixels,
}

#[derive(Debug, Clone, Copy)]
struct Measured {
    /// The window's width less the bar's: the sidebar, if one is beside it.
    beside: Pixels,
    /// The bar's padding, its gaps, and every part that is not an action, the title and the branches at their full width.
    kept: Pixels,
}

/// What a frame draws of the bar: the room it measured, and how it was drawn.
pub(super) struct Drawn {
    pub(super) window_width: Pixels,
    pub(super) actions: Vec<(ActionKey, SharedString)>,
    pub(super) icon_width: Pixels,
    pub(super) forms: Vec<ActionForm>,
    pub(super) gap: Pixels,
    pub(super) padding: Pixels,
    pub(super) roles: Vec<PartRole>,
    pub(super) bar: EntityId,
}

impl TitleBarFit {
    /// Reads how much of the title, whose text is `full` wide, shows in `shown`. True when it differs from the
    /// last reading, so the bar is drawn again with it.
    pub(super) fn title_cut(&mut self, full: Pixels, shown: Pixels) -> bool {
        let overhang = (full - shown).max(Pixels::ZERO);
        let changed = (overhang - self.title_overhang).abs() > Pixels::from(0.5);
        self.title_overhang = overhang;
        changed
    }

    /// The form of each action, most important first. Until a frame has been measured, and for an action not
    /// yet seen with its name, the name is taken to fit: the next frame corrects it.
    pub(super) fn forms(
        &self,
        window_width: Pixels,
        actions: &[(ActionKey, SharedString)],
        icon_width: Pixels,
    ) -> Vec<ActionForm> {
        let Some(measured) = self.measured else {
            return vec![ActionForm::Labelled; actions.len()];
        };
        let widths: Vec<ActionWidths> = actions
            .iter()
            .map(|(key, name)| {
                let labelled = self
                    .labelled
                    .get(key)
                    .filter(|(seen, _)| seen == name)
                    .map_or(icon_width, |(_, width)| *width);
                ActionWidths::new(f32::from(labelled), f32::from(icon_width))
            })
            .collect();
        fit_actions(
            f32::from(window_width - measured.beside - measured.kept),
            &widths,
        )
    }

    /// Reads the frame just laid out. `bounds` are the bar's children as `drawn.roles` names them, then a
    /// marker as wide as the bar. Asks for another frame when this one would have decided otherwise.
    pub(super) fn measure(&mut self, drawn: &Drawn, bounds: &[Bounds<Pixels>], cx: &mut App) {
        let Some((bar, children)) = bounds.split_last() else {
            return;
        };
        let mut kept = drawn.padding * 2. + drawn.gap * children.len().saturating_sub(1) as f32;
        for (role, bounds) in drawn.roles.iter().zip(children) {
            match role {
                PartRole::Fixed => kept += bounds.size.width,
                PartRole::Title => kept += bounds.size.width + self.title_overhang,
                PartRole::Cut(full) => kept += *full,
                PartRole::Spacer => {}
                PartRole::Action(key, name) => {
                    let shows_name = drawn
                        .actions
                        .iter()
                        .zip(&drawn.forms)
                        .any(|((acts, _), form)| acts == key && *form == ActionForm::Labelled);
                    if shows_name {
                        self.labelled
                            .insert(*key, (name.clone(), bounds.size.width));
                    }
                }
            }
        }
        self.measured = Some(Measured {
            beside: drawn.window_width - bar.size.width,
            kept,
        });
        let now = self.forms(drawn.window_width, &drawn.actions, drawn.icon_width);
        if now != drawn.forms {
            cx.notify(drawn.bar);
        }
    }
}
