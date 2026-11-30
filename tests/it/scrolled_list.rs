use guided_review::viewer::{HoveredLine, ListCursor, ScrolledLine, ScrolledList};

/// A heading 20 tall over ten rows 30 tall, seen through a view 100 tall.
fn ten_rows() -> ScrolledList {
    ScrolledList::new(
        std::iter::once(ScrolledLine::Heading(20.))
            .chain(std::iter::repeat_n(ScrolledLine::Row(30.), 10)),
        100.,
    )
}

#[test]
fn a_row_below_the_view_scrolls_the_list_only_until_it_touches_the_bottom_edge() {
    let list = ten_rows();

    assert_eq!(list.revealing(4, 0.), 40., "the fourth row ends at 140");
}

#[test]
fn a_row_in_sight_leaves_the_list_where_it_is() {
    let list = ten_rows();
    let scrolled = list.revealing(8, 0.);

    assert_eq!(
        list.revealing(7, scrolled),
        scrolled,
        "moving up from the bottom edge"
    );
    assert_eq!(list.revealing(6, scrolled), scrolled);
}

#[test]
fn a_row_above_the_view_comes_to_the_top_edge_with_its_heading_when_it_leads_its_group() {
    let list = ten_rows();
    let scrolled = list.revealing(10, 0.);

    assert_eq!(
        list.revealing(3, scrolled),
        80.,
        "the third row starts at 80"
    );
    assert_eq!(
        list.revealing(1, scrolled),
        0.,
        "the heading over the first row"
    );
}

#[test]
fn the_line_at_the_top_edge_is_found_from_how_far_the_list_is_scrolled_and_back() {
    let list = ten_rows();

    assert_eq!(list.line_at(65.), (2, 15.));
    assert_eq!(list.scrolled_at(2, 15.), 65.);
    assert_eq!(
        list.line_at(900.),
        (7, 20.),
        "no farther than the last row at the bottom edge"
    );
}

#[test]
fn down_on_the_last_row_comes_round_to_the_first() {
    let cursor = ListCursor::on(4, 5);

    assert_eq!(cursor.down().at(), 0);
    assert_eq!(ListCursor::on(1, 5).down().at(), 2);
}

#[test]
fn up_on_the_first_row_comes_round_to_the_last() {
    let cursor = ListCursor::on(0, 5);

    assert_eq!(cursor.up().at(), 4);
    assert_eq!(ListCursor::on(3, 5).up().at(), 2);
}

#[test]
fn a_cursor_past_the_rows_there_are_is_on_the_last_and_a_list_with_none_keeps_it_at_the_start() {
    assert_eq!(ListCursor::on(9, 5).at(), 4);
    assert_eq!(ListCursor::on(0, 0).down().at(), 0);
    assert_eq!(ListCursor::on(0, 0).up().at(), 0);
}

#[test]
fn under_a_pinned_heading_a_row_above_the_view_comes_to_just_under_the_heading() {
    let list = ten_rows().with_headings_pinned();
    let scrolled = list.revealing(10, 0.);

    assert_eq!(
        list.revealing(5, scrolled),
        120.,
        "the fifth row starts at 140, under a heading 20 tall"
    );
}

#[test]
fn a_list_with_a_row_open_takes_the_most_height_its_view_has() {
    let list = ScrolledList::new(
        [
            ScrolledLine::Row(30.),
            ScrolledLine::Open(30.),
            ScrolledLine::Row(30.),
        ],
        200.,
    );

    assert_eq!(
        list.view_height(),
        200.,
        "an open row is as tall as it is drawn"
    );
}

#[test]
fn a_line_measured_taller_than_it_said_moves_the_rows_under_it() {
    let list = ten_rows().with_heights_measured(|line| (line == 2).then_some(90.));

    assert_eq!(
        list.revealing(4, 0.),
        100.,
        "the fourth row ends at 200, not 140"
    );
}

#[test]
fn leaving_a_line_after_entering_the_next_keeps_the_next_one_hovered() {
    let mut hovered = HoveredLine::default();

    hovered.enter(3);
    hovered.enter(4);
    hovered.leave(3);
    assert_eq!(hovered.line(), Some(4));
    hovered.leave(4);

    assert_eq!(hovered.line(), None);
}
