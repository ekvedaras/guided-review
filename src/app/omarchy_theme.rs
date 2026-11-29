//! Keeps the app in the colours of the Omarchy theme, as the reader switches it.

use std::path::Path;
use std::time::Duration;

use gpui::{App, AppContext, AsyncApp};

use super::components::palette::{Appearance, Theme};
use crate::platform::{OmarchyPalette, OmarchyTheme, Os};

/// A switch reads as immediate, and a look is one read of a small file.
const LOOK_EVERY: Duration = Duration::from_millis(500);

/// Sets the theme the app starts in, and gives the appearance it has. Off Omarchy nothing is watched.
pub fn start_following(home: &Path, cx: &mut App) -> Appearance {
    let Some(omarchy) = Os::RUNNING.omarchy_theme(home) else {
        return Theme::start(None, cx);
    };
    let found = omarchy.palette();
    let appearance = Theme::start(found.as_ref().copied().ok().flatten(), cx);
    cx.spawn(async move |cx| follow(omarchy, found, cx).await)
        .detach();
    appearance
}

/// A theme that cannot be read, or is not there in the middle of a switch, leaves the colours as they are.
async fn follow(
    omarchy: OmarchyTheme,
    mut found: anyhow::Result<Option<OmarchyPalette>>,
    cx: &mut AsyncApp,
) {
    let mut told = None;
    loop {
        match found {
            Ok(Some(palette)) => {
                cx.update(|cx| {
                    if Theme::active(cx) != Theme::Omarchy(palette) {
                        Theme::follow_omarchy(palette, cx);
                    }
                });
                told = None;
            }
            Ok(None) => {}
            Err(error) => {
                let reason = format!("{error:#}");
                if told.as_ref() != Some(&reason) {
                    eprintln!("kept the colours, the Omarchy theme gives none: {reason}");
                }
                told = Some(reason);
            }
        }
        cx.background_executor().timer(LOOK_EVERY).await;
        let looked_at = omarchy.clone();
        found = cx
            .background_spawn(async move { looked_at.palette() })
            .await;
    }
}
