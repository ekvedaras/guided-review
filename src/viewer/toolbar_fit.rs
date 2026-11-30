//! Which of the title bar's actions show their name and key, and which only their icon, for the room they have.

/// How one action is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionForm {
    /// The icon, the name and the key.
    Labelled,
    /// The icon alone; the name and the key move to a tooltip.
    IconOnly,
}

/// The width of one action in each of its forms.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ActionWidths {
    labelled: f32,
    icon_only: f32,
}

impl ActionWidths {
    pub const fn new(labelled: f32, icon_only: f32) -> Self {
        Self {
            labelled,
            icon_only,
        }
    }
}

/// The form of each action, given in order of importance, the most important first. All show their name
/// while they fit in `room`; when they do not, the least important turns to its icon, then the next, until
/// the rest fit or only icons are left.
pub fn fit_actions(room: f32, actions: &[ActionWidths]) -> Vec<ActionForm> {
    let mut forms = vec![ActionForm::Labelled; actions.len()];
    let width = |forms: &[ActionForm]| -> f32 {
        forms
            .iter()
            .zip(actions)
            .map(|(form, action)| match form {
                ActionForm::Labelled => action.labelled,
                ActionForm::IconOnly => action.icon_only,
            })
            .sum()
    };
    for least_important in (0..forms.len()).rev() {
        if width(&forms) <= room {
            break;
        }
        if let Some(form) = forms.get_mut(least_important) {
            *form = ActionForm::IconOnly;
        }
    }
    forms
}
