//! Open all pieces / Fold all pieces: what the step toolbar's fold button does, and the same on a
//! basic tour's file screen, whose boxes fold on their own with no step to fold.

use std::collections::BTreeSet;
use std::sync::Arc;

use super::jump::PaletteAction;
use super::page::{Page, PageRow};
use super::review::Review;
use super::screen::Screen;
use crate::file_path::FilePath;
use crate::tour::StepId;

/// What opens or folds all the pieces of the open screen at once.
pub enum ScreenFold {
    /// The toolbar's button: the step's own fold.
    Step { step: StepId, is_folded: bool },
    /// A file screen has no step fold; its boxes are flipped one by one.
    Boxes {
        screen: Screen,
        paths: Vec<FilePath>,
        is_folded: bool,
    },
}

impl ScreenFold {
    fn is_folded(&self) -> bool {
        match self {
            Self::Step { is_folded, .. } | Self::Boxes { is_folded, .. } => *is_folded,
        }
    }

    fn action(&self) -> PaletteAction {
        if self.is_folded() {
            PaletteAction::OpenAllPieces
        } else {
            PaletteAction::FoldAllPieces
        }
    }
}

impl Page {
    /// `None` where the screen has nothing to open or fold all at once.
    pub fn screen_fold(&self) -> Option<ScreenFold> {
        let toolbar = self.rows().iter().find_map(|row| match row {
            PageRow::Toolbar(toolbar) => Some(toolbar),
            _ => None,
        })?;
        if let Some(fold) = &toolbar.fold {
            return Some(ScreenFold::Step {
                step: fold.step.clone(),
                is_folded: fold.is_folded,
            });
        }
        let boxes: Vec<_> = self
            .rows()
            .iter()
            .filter_map(|row| match row {
                PageRow::PieceHeader(header) => header.fold.as_ref(),
                _ => None,
            })
            .filter(|fold| matches!(fold.screen, Screen::File(_)))
            .collect();
        let screen = boxes.first()?.screen.clone();
        let is_folded = boxes.iter().all(|fold| fold.is_folded);
        let paths: BTreeSet<_> = boxes.iter().map(|fold| fold.path.clone()).collect();
        Some(ScreenFold::Boxes {
            screen,
            paths: paths.into_iter().collect(),
            is_folded,
        })
    }
}

impl Review {
    /// `Shift+O`: opens or folds the file box of the focused change. The focus stays in the box, so
    /// the next press acts on it again. Says whether it did: not with no focused change.
    pub fn toggle_focused_box_fold(&mut self) -> bool {
        let Some((screen, path)) = self.focused_box() else {
            return false;
        };
        self.toggle_box_fold(&screen, &path);
        let page = Arc::clone(self.page());
        if let Some(change) = page.changes().iter().find(|change| *change.path() == path) {
            self.focus(change);
        }
        true
    }

    /// `X`: marks the focused change's file box read, or unread. On a file screen the box is the
    /// file, so it ticks the file. Says whether it did.
    pub fn toggle_focused_box_read(&mut self) -> anyhow::Result<bool> {
        let Some((screen, path)) = self.focused_box() else {
            return Ok(false);
        };
        match screen {
            Screen::Step(step) => self.toggle_section_read(&step, &path)?,
            Screen::File(file) => {
                if self.is_file_ticked(&file) {
                    self.untick_file(&file)?;
                } else {
                    self.tick_file(&file)?;
                }
            }
            Screen::Summary | Screen::Overview | Screen::SafetyNet => return Ok(false),
        }
        Ok(true)
    }

    /// The file box the reader is at: the focused change's, else, with that change hidden in a
    /// folded box, the last box whose header is at or above the top of the view.
    fn focused_box(&self) -> Option<(Screen, FilePath)> {
        let page = self.page();
        let boxes: Vec<(usize, &FilePath)> = page
            .rows()
            .iter()
            .enumerate()
            .filter_map(|(at, row)| match row {
                PageRow::PieceHeader(header) => header.fold.as_ref().map(|fold| (at, &fold.path)),
                _ => None,
            })
            .collect();
        let path = if let Some(change) = page.focused_change() {
            boxes.iter().find(|(_, path)| *path == change.path())?.1
        } else {
            let top = self.spot_row();
            let at_top = boxes.iter().rev().find(|(at, _)| *at <= top);
            at_top.or_else(|| boxes.first())?.1
        };
        Some((self.screen().clone(), path.clone()))
    }

    /// The palette's entry for it, offered only where the screen has the toggle.
    pub(super) fn screen_fold_action(&self) -> Option<PaletteAction> {
        self.page().screen_fold().as_ref().map(ScreenFold::action)
    }

    /// `O`: opens every piece of the screen, or folds them again once all are open. Says whether it
    /// did: not on a screen with no fold toggle.
    pub fn toggle_screen_fold(&mut self) -> bool {
        let Some(fold) = self.page().screen_fold() else {
            return false;
        };
        match fold {
            ScreenFold::Step { step, .. } => self.toggle_fold(&step),
            ScreenFold::Boxes {
                screen,
                paths,
                is_folded,
            } => self.set_boxes_folded(&screen, &paths, !is_folded),
        }
        true
    }
}
