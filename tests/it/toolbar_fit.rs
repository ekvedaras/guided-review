use ActionForm::{IconOnly, Labelled};
use guided_review::viewer::{ActionForm, ActionWidths, fit_actions};

/// Three actions, the most important first: labelled 100, 80 and 60 wide, 30 wide as icons.
fn three() -> Vec<ActionWidths> {
    vec![
        ActionWidths::new(100., 30.),
        ActionWidths::new(80., 30.),
        ActionWidths::new(60., 30.),
    ]
}

#[test]
fn every_action_shows_its_name_when_the_room_holds_them_all() {
    assert_eq!(fit_actions(400., &three()), [Labelled, Labelled, Labelled]);
}

#[test]
fn the_least_important_action_turns_to_its_icon_first() {
    // 240 labelled; the last turned to an icon is 210.
    assert_eq!(fit_actions(239., &three()), [Labelled, Labelled, IconOnly]);
}

#[test]
fn actions_turn_to_icons_one_at_a_time_from_the_least_important_until_the_rest_fit() {
    // Two icons and the first labelled: 100 + 30 + 30 = 160.
    assert_eq!(fit_actions(209., &three()), [Labelled, IconOnly, IconOnly]);
    assert_eq!(fit_actions(160., &three()), [Labelled, IconOnly, IconOnly]);
}

#[test]
fn every_action_is_an_icon_when_the_room_is_tight() {
    assert_eq!(fit_actions(159., &three()), [IconOnly, IconOnly, IconOnly]);
    assert_eq!(fit_actions(0., &three()), [IconOnly, IconOnly, IconOnly]);
}

#[test]
fn room_equal_to_the_width_of_the_names_keeps_them_all() {
    assert_eq!(fit_actions(240., &three()), [Labelled, Labelled, Labelled]);
}

#[test]
fn room_equal_to_the_width_after_one_icon_keeps_the_others_labelled() {
    assert_eq!(fit_actions(210., &three()), [Labelled, Labelled, IconOnly]);
}

#[test]
fn no_actions_need_no_room() {
    assert_eq!(fit_actions(0., &[]), []);
}
