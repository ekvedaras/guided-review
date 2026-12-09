use gpui::{
    App, ClickEvent, IntoElement, ParentElement, RenderOnce, StatefulInteractiveElement, Styled,
    Window, div,
};

use crate::pull_request::Sha;
use crate::viewer::{Command, JobProgress, OldHead};

use super::button::{ButtonKind, ButtonSize, button_keys, icon_label_button};
use super::chip::{dropping_in, notice_band};
use super::icon::Icon;
use super::palette::{Colors, Tone};
use super::selectable_text::SelectableText;

type OnRepin = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// Offers to move the tour to the PR's new commits. Nothing moves until the button is clicked.
#[derive(IntoElement)]
pub struct NewCommitsBanner {
    old_head: OldHead,
    progress: JobProgress,
    on_repin: OnRepin,
}

impl NewCommitsBanner {
    pub fn new(
        old_head: OldHead,
        progress: JobProgress,
        on_repin: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            old_head,
            progress,
            on_repin: Box::new(on_repin),
        }
    }
}

impl RenderOnce for NewCommitsBanner {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = Colors::active(cx);
        let message = match &self.progress {
            JobProgress::Running { .. } => "Updating the tour…".to_owned(),
            JobProgress::Idle | JobProgress::Failed(_) => format!(
                "The PR has new commits ({} → {}). Update the tour to comment.",
                short(&self.old_head.tour_head),
                short(&self.old_head.pr_head)
            ),
        };
        let button_label = match &self.progress {
            JobProgress::Failed(_) => "Try again",
            JobProgress::Idle | JobProgress::Running { .. } => "Update tour",
        };
        let button = (!matches!(self.progress, JobProgress::Running { .. })).then(|| {
            icon_label_button(
                &colors,
                "update-tour",
                ButtonKind::Secondary,
                ButtonSize::Small,
                Icon::Refresh,
                button_label,
            )
            .child(button_keys(
                &colors,
                ButtonKind::Secondary,
                Command::UpdateTour,
                cx,
            ))
            .on_click(self.on_repin)
        });
        let error = match &self.progress {
            JobProgress::Failed(error) => Some(
                div()
                    .text_color(colors.danger)
                    .child(SelectableText::new("repin-error", error.to_string())),
            ),
            JobProgress::Idle | JobProgress::Running { .. } => None,
        };
        let band = notice_band(&colors, Tone::Warning)
            .py(colors.sizes.space.s2)
            .flex_col()
            .items_start()
            .gap(colors.sizes.space.s1)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(colors.sizes.space.s3)
                    .child(message)
                    .children(button),
            )
            .children(error);
        dropping_in(band, "new-commits-banner")
    }
}

fn short(sha: &Sha) -> &str {
    sha.as_str().get(..7).unwrap_or(sha.as_str())
}
