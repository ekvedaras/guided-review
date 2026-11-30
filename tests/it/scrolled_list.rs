use guided_review::viewer::{ScrolledLine, ScrolledList};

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
