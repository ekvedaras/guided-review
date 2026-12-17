//! The title bar: the PR's title, its merge route, status, checks and related issues.

use crate::app::components::palette::WithTextSize;
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, Context, Div, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, SharedString, Stateful, StatefulInteractiveElement, Styled, Window, div,
    px,
};

use super::OneStepLayout;
use super::issue_card::{CardSide, issue_card};
use super::title_bar_fit::{ActionKey, Drawn, Part, PartRole};
use crate::app::components::avatar::avatar_circle;
use crate::app::components::button::{
    ButtonKind, button, button_keys, icon_label_button, toolbar_action,
};
use crate::app::components::chip::chip;
use crate::app::components::icon::{Icon, icon, sized_icon};
use crate::app::components::key_cap::{KeyLabel, key_cap};
use crate::app::components::markdown_view::{InlineMarkdown, PreparedMarkdown};
use crate::app::components::motion::{glide_to, glide_to_share};
use crate::app::components::overlay::popover;
use crate::app::components::palette::{Colors, Tone, ToolbarLook, TrailStage};
use crate::app::components::scrollbar::scrollbar;
use crate::app::components::title_bar::{TitleBarArea, TitleBarEdge};
use crate::app::components::tooltip::tooltip;
use crate::viewer::RelatedIssue;
use crate::viewer::{
    ActionForm, AutoMerge, CheckList, CheckState, Checks, Command, Intent, MergeChange, MergeOffer,
    Merging, OpenPrStatus, PrStatus, Readiness,
};

impl OneStepLayout {
    /// The PR this review is of, and the window-wide actions.
    pub(super) fn title_bar(
        &self,
        is_writing_tour: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = Colors::active(cx);
        let review = self.session.read(cx).review();
        let subject_name = review.subject().short();
        let title = review.title().to_owned();
        let local_heading = review.local_heading().map(SharedString::from);
        let is_local = local_heading.is_some();
        let host = review
            .subject()
            .pull_request()
            .map(|pr| pr.host)
            .filter(|_| review.can_open_on_host());
        let status = review.pr_status();
        let merge_in_flight = review.merge_in_flight();
        let merging = review.merging();
        let issue_label = issue_label(&self.session.read(cx).review().related_issues());
        let mut present: Vec<(ActionKey, SharedString)> = Vec::new();
        if review.can_open_pr() {
            present.push((ActionKey::OpenPr, "Open PR".into()));
        }
        present.extend(
            issue_label
                .as_ref()
                .map(|(label, _)| (ActionKey::Issue, label.clone())),
        );
        present.extend(host.map(|_| (ActionKey::CopyLink, "Copy link".into())));
        present.extend(host.map(|host| (ActionKey::Host, host.name().into())));
        present.push((ActionKey::Jump, "Jump".into()));
        let window_width = window.viewport_size().width;
        let icon_width = colors.button_height(colors.sizes.toolbar);
        let adapts = colors.toolbar_look() == ToolbarLook::Adapts;
        let forms = if adapts {
            self.title_bar_fit
                .borrow()
                .forms(window_width, &present, icon_width)
        } else {
            vec![ActionForm::Labelled; present.len()]
        };
        let form_of = |key: ActionKey| {
            present
                .iter()
                .zip(&forms)
                .find_map(|((acts, _), form)| (*acts == key).then_some(*form))
                .unwrap_or(ActionForm::Labelled)
        };
        let jump = toolbar_action(
            "title-bar-jump",
            Icon::Search,
            "Jump",
            None,
            Command::Jump,
            form_of(ActionKey::Jump),
            cx,
        )
        .aria_label("Jump to a step or action")
        .on_click(cx.listener(|this, _, window, cx| this.act(Intent::ToggleJump, window, cx)));
        let open_on_host = host.map(|host| {
            toolbar_action(
                "title-bar-open-on-host",
                Icon::ExternalLink,
                host.name(),
                None,
                Command::OpenOnHost,
                form_of(ActionKey::Host),
                cx,
            )
            .aria_label(format!("Open on {}", host.name()))
            .on_click(cx.listener(|this, _, window, cx| this.act(Intent::OpenOnHost, window, cx)))
        });
        let copy_link = host.map(|_| {
            toolbar_action(
                "title-bar-copy-link",
                Icon::Copy,
                "Copy link",
                None,
                Command::CopyPrLink,
                form_of(ActionKey::CopyLink),
                cx,
            )
            .aria_label("Copy the pull request's link")
            .on_click(cx.listener(|this, _, window, cx| this.act(Intent::CopyPrLink, window, cx)))
        });
        let open_pr = review.can_open_pr().then(|| {
            toolbar_action(
                "title-bar-open-pr",
                Icon::PullRequest,
                "Open PR",
                Some("Ask your agent to open the PR: it types `pr it`".into()),
                Command::OpenPr,
                form_of(ActionKey::OpenPr),
                cx,
            )
            .aria_label("Open PR")
            .on_click(cx.listener(|this, _, window, cx| this.act(Intent::OpenPr, window, cx)))
        });
        let title_text = local_heading
            .as_ref()
            .map_or_else(|| title.replace('`', ""), ToString::to_string);
        let title_width = text_width(
            colors.fonts.text,
            colors.sizes.text.body.to_pixels(window.rem_size()),
            FontWeight::MEDIUM,
            &title_text,
            cx,
        );
        let bar = cx.entity_id();
        let title_fit = Rc::clone(&self.title_bar_fit);
        let mut switch_pr = div()
            .on_children_prepainted(move |bounds, _, cx| {
                // Before the chevron and the switch keys.
                let shown = bounds
                    .len()
                    .checked_sub(3)
                    .and_then(|title| bounds.get(title))
                    .map(|title| title.size.width);
                if let Some(shown) = shown
                    && title_fit.borrow_mut().title_cut(title_width, shown)
                {
                    cx.notify(bar);
                }
            })
            .id("title-bar-switch-pr");
        switch_pr.style().flex_shrink = Some(TITLE_SHRINKS_FIRST);
        let switch_pr = switch_pr
            .min_w(px(PR_TITLE_MIN_WIDTH))
            .overflow_hidden()
            .flex()
            .items_center()
            .gap(colors.sizes.space.s2)
            .px(colors.sizes.space.s2)
            .py(colors.sizes.space.s1)
            .rounded(colors.control_corner(colors.button_height(colors.sizes.toolbar)))
            .cursor_pointer()
            .hover(|button| button.bg(colors.hover))
            .active(|button| button.bg(colors.pressed))
            .tooltip(tooltip(move |_| {
                if is_local {
                    "Switch review"
                } else {
                    "Switch pull request"
                }
                .into()
            }))
            .role(gpui::Role::Button)
            .aria_label(if is_local {
                "Switch review"
            } else {
                "Switch pull request"
            })
            .on_click(
                cx.listener(|this, _, window, cx| this.act(Intent::TogglePrSwitcher, window, cx)),
            )
            .child(icon(
                if is_local {
                    Icon::FolderGit
                } else {
                    Icon::PullRequest
                },
                match &status {
                    Some(PrStatus::Open(OpenPrStatus {
                        readiness: Readiness::Ready,
                        ..
                    })) => colors.success,
                    Some(PrStatus::Merged) => colors.accent,
                    Some(PrStatus::Closed) => colors.danger,
                    Some(PrStatus::Open(_)) | None => colors.muted_text,
                },
            ))
            .children(match local_heading {
                Some(heading) => vec![
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(heading)
                        .into_any_element(),
                ],
                None => vec![
                    div()
                        .flex_none()
                        .text_color(colors.muted_text)
                        .child(subject_name)
                        .into_any_element(),
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(InlineMarkdown::new("title-bar-title", &title))
                        .into_any_element(),
                ],
            })
            .child(sized_icon(Icon::ChevronDown, colors.muted_text, px(12.)))
            .child(button_keys(
                &colors,
                ButtonKind::Toolbar,
                Command::SwitchPr,
                cx,
            ));
        let page_share = scrolled_share(
            -self.screen_list.state().scroll_px_offset_for_scrollbar().y,
            self.screen_list.state().max_offset_for_scrollbar().y,
        );
        let mut parts = vec![Part::new(PartRole::Title, switch_pr)];
        parts.extend(self.merge_route_parts(&colors, window.rem_size(), cx));
        parts.extend(status.as_ref().map(|status| {
            let chip = match status {
                PrStatus::Open(open) => self.status_chip(&colors, open, cx).into_any_element(),
                PrStatus::Merged => {
                    closed_pr_chip(&colors, Tone::Accent, Icon::GitMerge, status.label())
                        .into_any_element()
                }
                PrStatus::Closed => {
                    closed_pr_chip(&colors, Tone::Danger, Icon::Close, status.label())
                        .into_any_element()
                }
            };
            Part::new(PartRole::Fixed, chip)
        }));
        parts.extend(
            merging
                .and_then(|merging| merge_button(&colors, merging, merge_in_flight, cx))
                .map(|button| Part::new(PartRole::Fixed, button)),
        );
        parts.extend(
            merging
                .filter(|merging| merging.has_conflicts())
                .map(|_| Part::new(PartRole::Fixed, self.conflicts_and_rebase(&colors, cx))),
        );
        parts.push(Part::new(PartRole::Spacer, div().flex_1()));
        let action = |key: ActionKey, element: AnyElement| {
            let name = present
                .iter()
                .find_map(|(acts, name)| (*acts == key).then(|| name.clone()))
                .unwrap_or_default();
            Part::new(PartRole::Action(key, name), element)
        };
        parts.push(action(ActionKey::Jump, jump.into_any_element()));
        parts.extend(
            self.issue_button(&colors, form_of(ActionKey::Issue), cx)
                .map(|button| action(ActionKey::Issue, button.into_any_element())),
        );
        parts.extend(open_pr.map(|button| action(ActionKey::OpenPr, button.into_any_element())));
        parts
            .extend(copy_link.map(|button| action(ActionKey::CopyLink, button.into_any_element())));
        parts.extend(open_on_host.map(|button| action(ActionKey::Host, button.into_any_element())));
        let (roles, elements) = Part::split(parts);
        let drawn = Drawn {
            window_width,
            actions: present,
            icon_width,
            forms,
            gap: colors.sizes.space.s2.to_pixels(window.rem_size()),
            padding: colors.sizes.space.s4.to_pixels(window.rem_size()),
            roles,
            bar: cx.entity_id(),
        };
        let fit = Rc::clone(&self.title_bar_fit);
        let row = div()
            .flex_1()
            .min_w_0()
            .px(colors.sizes.space.s4)
            .flex()
            .items_center()
            .gap(colors.sizes.space.s2)
            .with_text_size(colors.sizes.text.body)
            .children(elements)
            .when(adapts, |row| {
                row.child(div().absolute().size_full())
                    .on_children_prepainted(move |bounds, _, cx| {
                        fit.borrow_mut().measure(&drawn, &bounds, cx);
                    })
            });
        TitleBarArea::new("title-bar", gpui::transparent_black())
            .edge(TitleBarEdge::Open)
            .child(row)
            .when(!is_writing_tour, |bar| {
                bar.child(page_hairline(&colors, page_share))
            })
    }

    /// Beside the title: the PR author's picture, the branch it merges into, and the branch it comes
    /// from. Each is a child of the bar so that the head branch alone is cut, before the title.
    fn merge_route_parts(&self, colors: &Colors, rem: Pixels, cx: &mut Context<Self>) -> Vec<Part> {
        let review = self.session.read(cx).review();
        let (Some(route), Some(sentence)) = (review.merge_route(), review.merge_route_sentence())
        else {
            return Vec::new();
        };
        let sentence = SharedString::from(sentence);
        let explained = |id: &'static str| {
            let sentence = sentence.clone();
            div().id(id).tooltip(tooltip(move |_| sentence.clone()))
        };
        let picture = review.pr_author().cloned().map(|author| {
            explained("title-bar-pr-author")
                .flex_none()
                .child(avatar_circle(
                    colors,
                    &author.login,
                    author.avatar_url.as_deref(),
                    ROUTE_AVATAR_SIZE,
                    cx,
                ))
                .into_any_element()
        });
        let base_name = route.base.to_string();
        let base_full = base_chip_width(&base_name, cx);
        let base_least = base_full.min(px(BASE_BRANCH_MIN_WIDTH));
        let head_text = format!("← {}", route.head);
        let head_full = text_width(
            colors.fonts.code,
            colors.sizes.text.caption.to_pixels(rem),
            FontWeight::NORMAL,
            &head_text,
            cx,
        );
        let mut base = explained("title-bar-base-branch");
        base.style().flex_shrink = Some(BASE_BRANCH_SHRINKS_BEFORE_TITLE);
        let mut base_chip = chip(colors, Tone::Neutral);
        base_chip.style().flex_shrink = Some(1.);
        let base = base
            .min_w(base_least)
            .flex()
            .child(
                base_chip
                    .min_w_0()
                    .font_family(colors.fonts.code)
                    .child(div().min_w_0().truncate().child(route.base.to_string())),
            )
            .into_any_element();
        let mut head = explained("title-bar-head-branch");
        head.style().flex_shrink = Some(HEAD_BRANCH_SHRINKS_BEFORE_TITLE);
        let head = head
            .min_w_0()
            .truncate()
            .font_family(colors.fonts.code)
            .with_text_size(colors.sizes.text.caption)
            .text_color(colors.muted_text)
            .child(head_text)
            .into_any_element();
        picture
            .map(|picture| Part::new(PartRole::Fixed, picture))
            .into_iter()
            .chain([
                Part::new(PartRole::Cut(base_full), base),
                Part::new(PartRole::Cut(head_full), head),
            ])
            .collect()
    }

    /// The review's issue, or how many there are; a click is the key `I`.
    fn issue_button(
        &self,
        colors: &Colors,
        form: ActionForm,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let issues = self.session.read(cx).review().related_issues();
        let (label, tip) = issue_label(&issues)?;
        let several = issues.len() > 1;
        let list = (self.issue_list_open && several).then(|| self.issue_list(colors, &issues, cx));
        let button = toolbar_action(
            "title-bar-issue",
            Icon::CircleDot,
            label,
            several.then_some(tip),
            Command::OpenIssue,
            form,
            cx,
        )
        .aria_label(if several {
            "Related issues"
        } else {
            "Open related issue"
        })
        .on_click(cx.listener(|this, _, window, cx| this.act(Intent::OpenIssue, window, cx)));
        let card = match (&*issues, self.issue_hover.shown()) {
            ([only], Some(0)) => Some(popover(self.issue_card_element(
                colors,
                only,
                0,
                CardSide::Below,
                cx,
            ))),
            _ => None,
        };
        Some(
            div()
                .id("title-bar-issue-hover")
                .flex_none()
                .when(!several, |wrapper| {
                    wrapper.on_hover(cx.listener(|this, is_hovered: &bool, _, cx| {
                        this.issue_hover.target = is_hovered.then_some(0);
                        cx.notify();
                    }))
                })
                .child(button)
                .children(card)
                .children(list),
        )
    }

    /// The card of one issue, with a gap on the side it is opened from that the mouse may cross.
    fn issue_card_element(
        &self,
        colors: &Colors,
        issue: &RelatedIssue,
        place: usize,
        side: CardSide,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let details = self.session.read(cx).review().issue_details(&issue.link);
        let body = details.as_ref().and_then(|details| {
            let mut prepared = self.issue_card_body.borrow_mut();
            let is_current = prepared
                .as_ref()
                .is_some_and(|(shown, _)| Arc::ptr_eq(shown, details));
            if !is_current {
                let markdown = details.body.clone()?;
                *prepared = Some((Arc::clone(details), Rc::new(PreparedMarkdown::of(markdown))));
            }
            prepared.as_ref().map(|(_, body)| Rc::clone(body))
        });
        div()
            .id(("title-bar-issue-card", place))
            .on_hover(cx.listener(move |this, is_hovered: &bool, _, cx| {
                if !*is_hovered && this.issue_card_drag.is_dragging() {
                    return;
                }
                this.issue_hover.card = is_hovered.then_some(place);
                cx.notify();
            }))
            .map(|element| match side {
                CardSide::Below => element.pt(colors.sizes.space.s1),
                CardSide::Right => element.pl(colors.sizes.space.s2),
            })
            // The thumb is drawn from the scroll offset, so a wheel turn redraws the card.
            .on_scroll(cx.listener(|_, _, _, cx| cx.notify()))
            .child(issue_card(
                colors,
                &issue.link,
                details.as_deref(),
                body,
                &self.issue_card_scroll,
                self.issue_card_scrollbar(colors, cx),
            ))
    }

    /// The card description's scrollbar, shown only when some of it is out of sight.
    fn issue_card_scrollbar(&self, colors: &Colors, cx: &mut Context<Self>) -> Option<AnyElement> {
        let bar = scrollbar(
            colors,
            "issue-card-scrollbar",
            &self.issue_card_scroll,
            &self.issue_card_drag,
        )?;
        Some(
            bar.top(px(8.))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.issue_card_drag
                            .press(&this.issue_card_scroll, event.position);
                        cx.notify();
                    }),
                )
                .into_any_element(),
        )
    }

    /// Under the issue button: each issue with its number key; a click or the key opens it.
    fn issue_list(
        &self,
        colors: &Colors,
        issues: &[RelatedIssue],
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let rows = issues.iter().enumerate().map(|(place, issue)| {
            let title = issue
                .title
                .as_deref()
                .map_or_else(|| issue.link.to_string(), str::to_owned);
            div()
                .id(("title-bar-issue-row", place))
                .flex()
                .items_center()
                .gap(colors.sizes.space.s2)
                .px(colors.sizes.space.s2)
                .h(colors.sizes.control.row)
                .rounded(colors.capsule_or(colors.radii.inner, colors.sizes.control.row))
                .cursor_pointer()
                .hover(|row| row.bg(colors.hover))
                .on_hover(cx.listener(move |this, is_hovered: &bool, _, cx| {
                    let leaves_row = !is_hovered && this.issue_hover.target == Some(place);
                    if *is_hovered {
                        this.issue_hover.target = Some(place);
                    } else if leaves_row {
                        this.issue_hover.target = None;
                    }
                    cx.notify();
                }))
                .role(gpui::Role::Button)
                .aria_label(format!("Open issue {title}"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.act(Intent::OpenIssueAt(place), window, cx);
                }))
                .children(
                    ISSUE_KEYS
                        .get(place)
                        .map(|key| key_cap(colors, KeyLabel::Text(key))),
                )
                .child(
                    div()
                        .flex_none()
                        .text_color(colors.muted_text)
                        .child(issue.link.label()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(InlineMarkdown::new(
                            format!("title-bar-issue-title-{place}"),
                            &title,
                        )),
                )
        });
        let rows: Vec<_> = rows.collect();
        let card = self.issue_hover.shown().and_then(|place| {
            let issue = issues.get(place)?;
            Some(
                self.issue_card_element(colors, issue, place, CardSide::Right, cx)
                    .absolute()
                    .top_0()
                    .left(gpui::relative(1.)),
            )
        });
        popover(
            div()
                .id("title-bar-issue-list")
                .relative()
                .mt(colors.sizes.space.s1)
                .w(px(CHECKS_LIST_WIDTH))
                .p(colors.sizes.space.s1)
                .flex()
                .flex_col()
                .with_text_size(colors.sizes.text.body)
                .bg(colors.overlay)
                .border_1()
                .border_color(colors.border)
                .rounded(px(colors.radii.panel))
                .shadow(colors.overlay_shadow())
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.issue_list_open = false;
                    cx.notify();
                }))
                .children(rows)
                .children(card),
        )
    }

    /// While the issue list is open, a number opens its issue and Escape closes it.
    pub(super) fn pick_issue_by_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        if key == "escape" {
            self.issue_list_open = false;
            cx.stop_propagation();
            cx.notify();
        } else if let Some(place) = ISSUE_KEYS.iter().position(|face| *face == key) {
            cx.stop_propagation();
            self.act(Intent::OpenIssueAt(place), window, cx);
        }
    }

    /// Draft or ready, in the colour and with the icon of the checks, which a hover lists. Pressing
    /// it is the key `D`.
    fn status_chip(
        &self,
        colors: &Colors,
        status: &OpenPrStatus,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let tone = match status.checks {
            Checks::Failing => Tone::Danger,
            Checks::Running => Tone::Warning,
            Checks::Passing => Tone::Success,
            Checks::NoneRun => Tone::Neutral,
        };
        let mark = match status.checks {
            Checks::Failing => Some(Icon::Close),
            Checks::Running => Some(Icon::Clock),
            Checks::Passing => Some(Icon::Check),
            Checks::NoneRun => None,
        };
        let text_color = colors.tone(tone).text;
        let list = status.check_list();
        let is_listed = self.checks_hover.is_on() && !list.shown.is_empty();
        let tinted = colors.tone(tone);
        let chip = button(
            colors,
            "title-bar-pr-status",
            ButtonKind::Toolbar,
            colors.sizes.toolbar,
        )
        .bg(tinted.background)
        .border_color(colors.control_outline(tinted.border))
        .text_color(tinted.text)
        .children(mark.map(|mark| sized_icon(mark, text_color, colors.sizes.toolbar.icon_size())))
        .child(status.label())
        .when(status.viewer_may_change_readiness, |chip| {
            chip.child(button_keys(
                colors,
                ButtonKind::Toolbar,
                Command::ToggleDraft,
                cx,
            ))
            .aria_label(format!("{} pull request, toggle draft", status.label()))
            .on_click(cx.listener(|this, _, window, cx| {
                this.act(Intent::ToggleDraft, window, cx);
            }))
        })
        .when(!status.viewer_may_change_readiness, |chip| {
            chip.cursor_default()
        });
        div()
            .id("title-bar-checks")
            .flex_none()
            .on_hover(cx.listener(|this, is_hovered: &bool, _, cx| {
                this.checks_hover.chip = *is_hovered;
                cx.notify();
            }))
            .child(chip)
            .when(is_listed, |wrapper| {
                wrapper.child(self.checks_list(colors, &list, cx))
            })
    }

    /// Under the chip: each check with where it stands, failing first; a click opens its run.
    fn checks_list(
        &self,
        colors: &Colors,
        list: &CheckList,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let rows = list.shown.iter().enumerate().map(|(place, check)| {
            let (mark, color, state) = match check.state {
                CheckState::Failing => (Icon::Close, colors.danger, "failing"),
                CheckState::Running => (Icon::Clock, colors.warning, "running"),
                CheckState::Passing => (Icon::Check, colors.success, "passing"),
                CheckState::Neutral => (Icon::Square, colors.muted_text, "neutral"),
                CheckState::Skipped => (Icon::Minus, colors.muted_text, "skipped"),
            };
            div()
                .id(("title-bar-check", place))
                .flex()
                .items_center()
                .gap(colors.sizes.space.s2)
                .px(colors.sizes.space.s2)
                .h(colors.sizes.control.row)
                .rounded(colors.capsule_or(colors.radii.inner, colors.sizes.control.row))
                .cursor_pointer()
                .hover(|row| row.bg(colors.hover))
                .role(gpui::Role::Button)
                .aria_label(format!("Open check {} ({state})", check.name))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.act(Intent::OpenCheck(place), window, cx);
                }))
                .child(sized_icon(mark, color, px(12.)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(SharedString::from(check.name.to_string())),
                )
                .child(
                    div()
                        .flex_none()
                        .with_text_size(colors.sizes.text.caption)
                        .text_color(color)
                        .child(state),
                )
        });
        let more = (list.hidden > 0).then(|| {
            div()
                .id("title-bar-checks-more")
                .flex()
                .items_center()
                .px(colors.sizes.space.s2)
                .h(colors.sizes.control.row)
                .rounded(colors.capsule_or(colors.radii.inner, colors.sizes.control.row))
                .cursor_pointer()
                .text_color(colors.muted_text)
                .hover(|row| row.bg(colors.hover).text_color(colors.text))
                .role(gpui::Role::Button)
                .aria_label("Show more checks")
                .on_click({
                    let past_the_list = list.shown.len();
                    cx.listener(move |this, _, window, cx| {
                        this.act(Intent::OpenCheck(past_the_list), window, cx);
                    })
                })
                .child(format!("and {} more on the checks page", list.hidden))
        });
        popover(
            div()
                .id("title-bar-checks-hover")
                .on_hover(cx.listener(|this, is_hovered: &bool, _, cx| {
                    this.checks_hover.list = *is_hovered;
                    cx.notify();
                }))
                .child(div().h(px(4.)))
                .child(
                    div()
                        .id("title-bar-checks-list")
                        .w(px(CHECKS_LIST_WIDTH))
                        .p(colors.sizes.space.s1)
                        .flex()
                        .flex_col()
                        .with_text_size(colors.sizes.text.body)
                        .bg(colors.overlay)
                        .border_1()
                        .border_color(colors.border)
                        .rounded(px(colors.radii.panel))
                        .shadow(colors.overlay_shadow())
                        .children(rows)
                        .children(more),
                ),
        )
    }
}

const CHECKS_LIST_WIDTH: f32 = 340.;
/// The keys that open the issue list's rows, in order.
const ISSUE_KEYS: [&str; 9] = ["1", "2", "3", "4", "5", "6", "7", "8", "9"];
/// The issue button's name, and what its tooltip says: one issue's title, or that several are listed.
fn issue_label(issues: &[RelatedIssue]) -> Option<(SharedString, SharedString)> {
    match issues {
        [] => None,
        [only] => Some((
            only.link.label().into(),
            only.title
                .as_deref()
                .map_or_else(|| format!("Open {}", only.link), str::to_owned)
                .into(),
        )),
        several => Some((
            format!("{} issues", several.len()).into(),
            "List the related issues".into(),
        )),
    }
}

/// What the PR's name and title keep of the bar: its icon, the name (which never truncates), the
/// chevron and the switch keys, with a few characters of title. Past it the title is cut with an ellipsis, down to
/// nothing, and the controls to its right keep their width.
const PR_TITLE_MIN_WIDTH: f32 = 290.;
/// The head branch gives up its room first, then the base branch down to a few characters, then the
/// PR's title; the author's picture never shrinks.
const HEAD_BRANCH_SHRINKS_BEFORE_TITLE: f32 = TITLE_SHRINKS_FIRST * 100.;
const BASE_BRANCH_SHRINKS_BEFORE_TITLE: f32 = TITLE_SHRINKS_FIRST * 10.;
const BASE_BRANCH_MIN_WIDTH: f32 = 120.;

/// The base branch's chip at its full width: its `text_xs` code, its padding and its border, as `chip` draws
/// them. The title bar keeps `BASE_BRANCH_MIN_WIDTH` of it when short of room, but never more than the chip:
/// a fixed minimum left a short name like `main` with a gap beside its chip.
fn base_chip_width(name: &str, cx: &App) -> Pixels {
    const CHIP_TEXT_SIZE: f32 = 12.;
    const CHIP_EDGES: f32 = 14.;
    text_width(
        Colors::active(cx).fonts.code,
        px(CHIP_TEXT_SIZE),
        FontWeight::NORMAL,
        name,
        cx,
    ) + px(CHIP_EDGES)
}

/// How wide `text` sets on one line, from each letter's advance; kerning is left out.
fn text_width(
    font: &'static str,
    size: Pixels,
    weight: FontWeight,
    text: &str,
    cx: &App,
) -> Pixels {
    let system = cx.text_system();
    let mut font = gpui::font(font);
    font.weight = weight;
    let font_id = system.resolve_font(&font);
    text.chars()
        .filter_map(|ch| system.advance(font_id, size, ch).ok())
        .fold(Pixels::ZERO, |width, glyph| width + glyph.width)
}
const ROUTE_AVATAR_SIZE: f32 = 18.;
/// The PR's name and title shrink this many times faster than the status chip, so they give up
/// room down to their minimum before the chip loses any.
const TITLE_SHRINKS_FIRST: f32 = 10_000.;

/// In place of the status chip and the merge button once the PR is merged or closed, in GitHub's
/// colour for it. Nothing is left to change, so it is no button.
fn closed_pr_chip(colors: &Colors, tone: Tone, mark: Icon, label: &'static str) -> Div {
    let strong = colors.strong_tone(tone);
    chip(colors, tone)
        .bg(strong.background)
        .border_color(strong.border)
        .text_color(strong.text)
        .h(colors.button_height(colors.sizes.toolbar))
        .px(colors.sizes.space.s2)
        .gap(colors.sizes.space.s1p5)
        .rounded(colors.control_corner(colors.button_height(colors.sizes.toolbar)))
        .font_weight(FontWeight::MEDIUM)
        .child(sized_icon(
            mark,
            strong.text,
            colors.sizes.toolbar.icon_size(),
        ))
        .child(label)
}

/// Beside the PR status: Auto-merge, Auto-merge on or Merge now, as `Shift+M` would act; hidden
/// where the host would refuse. A click is the key, so it too needs a second click within 10 s.
/// From the confirming click until the host answers it is a chip saying what is under way, so there
/// is nothing to click twice.
fn merge_button(
    colors: &Colors,
    merging: Merging,
    in_flight: Option<MergeChange>,
    cx: &mut Context<OneStepLayout>,
) -> Option<AnyElement> {
    let label = merging.button_label()?;
    if let Some(change) = in_flight {
        let doing = match change {
            MergeChange::MergeNow(_) => "Merging",
            MergeChange::EnableAutoMerge(_) => "Turning on auto-merge",
            MergeChange::DisableAutoMerge => "Turning off auto-merge",
        };
        return Some(
            closed_pr_chip(colors, Tone::Accent, Icon::GitMerge, doing).into_any_element(),
        );
    }
    let icon = match merging.offer().ok()? {
        MergeOffer::DisableAutoMerge => Icon::Clock,
        MergeOffer::EnableAutoMerge | MergeOffer::MergeNow => Icon::GitMerge,
    };
    let kind = match merging.auto_merge {
        AutoMerge::On(_) => ButtonKind::Pressed,
        AutoMerge::Off => ButtonKind::Toolbar,
    };
    let method = match merging.auto_merge {
        AutoMerge::On(method) => Some(method.label()),
        AutoMerge::Off => None,
    };
    Some(
        icon_label_button(
            colors,
            "title-bar-merge",
            kind,
            colors.sizes.toolbar,
            icon,
            label,
        )
        .children(method.map(|method| div().text_color(colors.muted_text).child(method)))
        .child(button_keys(colors, kind, Command::ToggleAutoMerge, cx))
        .tooltip(tooltip(|_| "Click twice to confirm".into()))
        .on_click(cx.listener(|this, _, window, cx| {
            this.act(Intent::ToggleAutoMerge, window, cx);
        }))
        .into_any_element(),
    )
}

impl OneStepLayout {
    /// In the merge button's place while the PR conflicts with its base, which takes no merge: says
    /// so, and Rebase asks the tour agent to rebase the branch, as Open PR asks it to open one.
    fn conflicts_and_rebase(&self, colors: &Colors, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .items_center()
            .gap(colors.sizes.space.s2)
            .child(closed_pr_chip(
                colors,
                Tone::Danger,
                Icon::CircleAlert,
                "Conflicts",
            ))
            .child(
                icon_label_button(
                    colors,
                    "title-bar-rebase",
                    ButtonKind::Toolbar,
                    colors.sizes.toolbar,
                    Icon::GitMerge,
                    "Rebase",
                )
                .tooltip(tooltip(|_| {
                    "Ask the tour agent to rebase the branch onto its base".into()
                }))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.act(Intent::AskToRebase, window, cx);
                })),
            )
            .into_any_element()
    }
}

/// How far down the screen the reader is, gliding after the scroll; at the end the green fades in
/// over the trail. The steps read are the sidebar's meter.
fn page_hairline(colors: &Colors, share: f32) -> impl IntoElement {
    let is_at_end = share >= 1.;
    let green = glide_to(
        div()
            .absolute()
            .inset_0()
            .bg(colors.trail_fill(TrailStage::Complete)),
        "page-hairline-green",
        if is_at_end { 1. } else { 0. },
        |green, shown| green.opacity(shown.clamp(0., 1.)),
    );
    div()
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h(px(2.))
        .bg(colors.subtle_border)
        .child(glide_to_share(
            div()
                .relative()
                .h_full()
                .bg(colors.trail_fill(TrailStage::UnderWay))
                .child(green),
            "page-hairline-fill",
            share,
        ))
}

/// How far down its page the reader is, 0 at the top and 1 at the end; a page that fits is read whole.
fn scrolled_share(scrolled: Pixels, scrollable: Pixels) -> f32 {
    if scrollable <= Pixels::ZERO {
        return 1.;
    }
    (scrolled / scrollable).clamp(0., 1.)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_line_follows_the_scroll_from_top_to_end() {
        assert_eq!(scrolled_share(px(0.), px(400.)), 0.);
        assert_eq!(scrolled_share(px(100.), px(400.)), 0.25);
        assert_eq!(scrolled_share(px(400.), px(400.)), 1.);
    }

    #[test]
    fn a_page_that_fits_the_window_is_seen_whole() {
        assert_eq!(scrolled_share(px(0.), px(0.)), 1.);
    }
}
