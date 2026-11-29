//! Keeps the app in the colours and the corners of the Omarchy theme, as the reader switches it.

use std::path::Path;
use std::time::Duration;

use gpui::{App, AppContext, AsyncApp};

use super::components::palette::{Appearance, Colors, Theme};
use crate::platform::{Hyprland, OmarchyPalette, OmarchyTheme, Os, WindowRounding};

/// A switch reads as immediate, and a look is one read of a small file and one question over a socket.
const LOOK_EVERY: Duration = Duration::from_millis(500);

/// Sets the theme the app starts in, and gives the appearance it has. Off Omarchy nothing is watched.
pub fn start_following(home: &Path, cx: &mut App) -> Appearance {
    let Some(theme) = Os::RUNNING.omarchy_theme(home) else {
        return Theme::start(None, cx);
    };
    let desktop = Desktop {
        theme,
        hyprland: Hyprland::running(|name| std::env::var_os(name)),
    };
    let found = desktop.look();
    let appearance = Theme::start(found.palette.as_ref().copied().ok().flatten(), cx);
    if let Ok(Some(rounding)) = found.rounding {
        Colors::follow_windows(rounding, cx);
    }
    cx.spawn(async move |cx| follow(desktop, found, cx).await)
        .detach();
    appearance
}

#[derive(Clone)]
struct Desktop {
    theme: OmarchyTheme,
    hyprland: Option<Hyprland>,
}

/// What one look at the desktop found; what it did not find stays as it is in the app.
struct Found {
    palette: anyhow::Result<Option<OmarchyPalette>>,
    rounding: anyhow::Result<Option<WindowRounding>>,
}

impl Desktop {
    fn look(&self) -> Found {
        Found {
            palette: self.theme.palette(),
            rounding: self
                .hyprland
                .as_ref()
                .map(Hyprland::window_rounding)
                .transpose(),
        }
    }
}

async fn follow(desktop: Desktop, mut found: Found, cx: &mut AsyncApp) {
    let mut colors_kept = Kept::default();
    let mut corners_kept = Kept::default();
    loop {
        if let Some(palette) = colors_kept.unless_found("colours", found.palette) {
            cx.update(|cx| Theme::follow_omarchy(palette, cx));
        }
        if let Some(rounding) = corners_kept.unless_found("corners", found.rounding) {
            cx.update(|cx| Colors::follow_windows(rounding, cx));
        }
        cx.background_executor().timer(LOOK_EVERY).await;
        let looked_at = desktop.clone();
        found = cx.background_spawn(async move { looked_at.look() }).await;
    }
}

/// Says why the app keeps what it has, once and not at every look.
#[derive(Default)]
struct Kept {
    told: Option<String>,
}

impl Kept {
    fn unless_found<T>(&mut self, what: &str, found: anyhow::Result<Option<T>>) -> Option<T> {
        match found {
            Ok(found) => {
                self.told = None;
                found
            }
            Err(error) => {
                let reason = format!("{error:#}");
                if self.told.as_ref() != Some(&reason) {
                    eprintln!("kept the {what}: {reason}");
                }
                self.told = Some(reason);
                None
            }
        }
    }
}
