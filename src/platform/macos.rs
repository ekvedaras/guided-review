#[cfg(target_os = "macos")]
pub mod accent_color;
/// Plain files, so it compiles and is tested on every host.
pub mod app_bundle;
#[cfg(target_os = "macos")]
pub mod dock_icon;
#[cfg(target_os = "macos")]
pub mod word_keys;

use std::sync::Arc;

use super::{
    Adapter, AppMenu, FontChoice, HerdrRaise, KeySpelling, NativeLook, PrimaryKey, RaiseFailed,
    TextEdit, WindowButtons,
};
use app_bundle::AppBundle;

/// `AppleAccentColor` from the user's preferences, none for Multicolor.
fn accent_preference() -> Option<i64> {
    #[cfg(target_os = "macos")]
    {
        accent_color::preference()
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

pub(super) const ADAPTER: Adapter = Adapter {
    triple_system: "apple-darwin",
    text_font: FontChoice::ComesWithOs("Helvetica Neue"),
    code_font: FontChoice::ComesWithOs("Menlo"),
    emoji_families: &["Apple Color Emoji", ".AppleColorEmojiUI"],
    primary_key: PrimaryKey::Command,
    key_spelling: KeySpelling {
        primary: "⌘",
        ctrl: "⌃",
        alt: "⌥",
        shift: "⇧",
        joiner: "",
    },
    text_keys: &[
        ("alt-backspace", TextEdit::BackspaceWord),
        ("cmd-backspace", TextEdit::BackspaceLine),
        ("alt-delete", TextEdit::DeleteWord),
        ("alt-left", TextEdit::WordLeft),
        ("alt-right", TextEdit::WordRight),
        ("cmd-left", TextEdit::LineStart),
        ("cmd-right", TextEdit::LineEnd),
        ("cmd-up", TextEdit::TextStart),
        ("cmd-down", TextEdit::TextEnd),
        ("alt-shift-left", TextEdit::SelectWordLeft),
        ("alt-shift-right", TextEdit::SelectWordRight),
        ("cmd-shift-left", TextEdit::SelectLineStart),
        ("cmd-shift-right", TextEdit::SelectLineEnd),
        ("cmd-a", TextEdit::SelectAll),
        ("cmd-c", TextEdit::Copy),
        ("cmd-x", TextEdit::Cut),
        ("cmd-v", TextEdit::Paste),
    ],
    // The traffic lights.
    window_buttons: Some(WindowButtons {
        corner: gpui::px(14.),
        inset: gpui::px(80.),
    }),
    // macOS shows Quit's key beside it.
    app_menu: Some(AppMenu {
        name: "guided-review",
        quit: "Quit guided-review",
    }),
    herdr_raise: HerdrRaise {
        program: "/usr/bin/open",
        args: &["-a", "Herdr"],
        when_it_fails: RaiseFailed::FailsShowing,
    },
    native_look: Some(NativeLook::MacOs),
    accent_preference,
    omarchy_theme: |_| None,
    desktop_entry: |home, bin_link| Arc::new(AppBundle::in_home(home, bin_link)),
};
