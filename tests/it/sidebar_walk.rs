//! `Alt+Down` and `Alt+Up` walk the screens the sidebar lists, coming round at its ends, and `A`
//! shows the tour agent.

use crate::support::FixtureRepo;
use guided_review::local_git::LocalGit;
use guided_review::tour::GuidedTour;
use guided_review::viewer::{
    AgentStatus, Command, Effect, Intent, KeyScope, Review, ReviewChange, ReviewStateFile, Screen,
    SidebarStep, TerminalId, TourAgentState, WindowMoment,
};
use serde_json::json;

/// Three steps that show nothing, so the README's change waits in the safety net after them.
fn three_step_review(repo: &FixtureRepo) -> Review {
    repo.write("README.md", "hello\n");
    let base = repo.commit("base");
    repo.write("README.md", "hello\nworld\n");
    let head = repo.commit("head");
    let tour: GuidedTour = serde_json::from_value(json!({
        "pr": "https://github.com/acme/shop/pull/7",
        "base": base,
        "head": head,
        "title": "Hello world",
        "steps": [
            {"id": "one", "title": "One"},
            {"id": "two", "title": "Two"},
            {"id": "three", "title": "Three"},
        ],
    }))
    .unwrap();
    let source = LocalGit::find(&crate::support::shop_on_github(), repo.path())
        .unwrap()
        .unwrap();
    let state_file = ReviewStateFile::for_subject(
        &repo.folders(),
        &"https://github.com/acme/shop/pull/7".parse().unwrap(),
    );
    Review::open(
        tour,
        &source,
        state_file,
        crate::support::fake_ports::every_capability(),
    )
    .unwrap()
}

fn walk(review: &mut Review, step: SidebarStep) {
    let effect = review.decide(Intent::WalkSidebar(step), WindowMoment::default());
    assert_eq!(effect, Effect::Change(ReviewChange::WalkSidebar(step)));
    review.walk_sidebar(step);
}

#[test]
fn walking_down_the_sidebar_goes_screen_by_screen_and_comes_round_to_the_summary() {
    let repo = FixtureRepo::cloned_from("acme/shop");
    let mut review = three_step_review(&repo);

    walk(&mut review, SidebarStep::Down);
    assert_eq!(review.screen(), &Screen::Step("one".into()));
    review.go_to(&"three".into());
    walk(&mut review, SidebarStep::Down);
    assert_eq!(review.screen(), &Screen::SafetyNet);
    walk(&mut review, SidebarStep::Down);
    assert_eq!(review.screen(), &Screen::Summary);
}

#[test]
fn walking_up_from_the_summary_comes_round_to_the_last_screen() {
    let repo = FixtureRepo::cloned_from("acme/shop");
    let mut review = three_step_review(&repo);

    walk(&mut review, SidebarStep::Up);
    assert_eq!(review.screen(), &Screen::SafetyNet);
    walk(&mut review, SidebarStep::Up);
    assert_eq!(review.screen(), &Screen::Step("three".into()));
}

#[test]
fn the_sidebar_walk_takes_alt_and_the_arrows_and_show_agent_takes_a() {
    assert_eq!(
        Command::NextInSidebar.default_chords()[0].keystroke(),
        "alt-down"
    );
    assert_eq!(
        Command::PreviousInSidebar.default_chords()[0].keystroke(),
        "alt-up"
    );
    assert_eq!(Command::ShowTourAgent.default_chords()[0].keystroke(), "a");
    assert_eq!(Command::NextInSidebar.config_name(), "next_in_sidebar");
    assert_eq!(
        Command::PreviousInSidebar.config_name(),
        "previous_in_sidebar"
    );
    assert_eq!(Command::ShowTourAgent.config_name(), "show_tour_agent");
    for command in [
        Command::NextInSidebar,
        Command::PreviousInSidebar,
        Command::ShowTourAgent,
    ] {
        assert_eq!(command.scope(), KeyScope::Page);
        assert!(Command::ALL.contains(&command));
    }
}

#[test]
fn the_show_agent_key_says_why_when_there_is_no_tour_agent_to_show() {
    let agent = TourAgentState::Agent {
        terminal: TerminalId::new("t1"),
        status: AgentStatus::Idle,
    };

    assert_eq!(agent.why_none_to_show(), None);
    assert_eq!(
        TourAgentState::None.why_none_to_show().as_deref(),
        Some("This review has no tour agent yet")
    );
    assert!(
        TourAgentState::Choose(vec![TerminalId::new("t1"), TerminalId::new("t2")])
            .why_none_to_show()
            .is_some_and(|why| why.contains("pick one in the sidebar"))
    );
}
