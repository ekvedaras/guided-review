use guided_review::viewer::{MatchKind, SearchQuery};

fn ranked(query: &str, texts: &[&str]) -> Vec<String> {
    SearchQuery::new(query)
        .ranked(texts.to_vec(), |text| vec![(*text).to_owned()])
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn kind_of(query: &str, text: &str) -> Option<MatchKind> {
    SearchQuery::new(query)
        .find(&[text])
        .map(|found| found.rank().kind())
}

#[test]
fn the_four_kinds_of_match_rank_exact_then_prefix_then_substring_then_fuzzy() {
    assert_eq!(
        ranked(
            "order",
            &["o-r-d-e-r list", "reorder", "Order totals", "order"]
        ),
        ["order", "Order totals", "reorder", "o-r-d-e-r list"]
    );
}

#[test]
fn each_kind_is_told_from_the_next() {
    assert_eq!(kind_of("order", "ORDER"), Some(MatchKind::Exact));
    assert_eq!(kind_of("ord", "Order totals"), Some(MatchKind::Prefix));
    assert_eq!(kind_of("total", "Order totals"), Some(MatchKind::Prefix));
    assert_eq!(kind_of("order", "app/Order.php"), Some(MatchKind::Prefix));
    assert_eq!(kind_of("order", "isOrderPaid"), Some(MatchKind::Prefix));
    assert_eq!(kind_of("rder", "Order totals"), Some(MatchKind::Substring));
    assert_eq!(kind_of("odr", "Order totals"), Some(MatchKind::Fuzzy));
    assert_eq!(kind_of("zzz", "Order totals"), None);
}

#[test]
fn an_exact_match_outranks_every_other_kind_whatever_the_list_order() {
    assert_eq!(
        ranked(
            "cart",
            &["cart/", "cart total", "the cart", "c-a-r-t", "cart"]
        ),
        ["cart", "cart/", "cart total", "the cart", "c-a-r-t"]
    );
}

#[test]
fn ties_keep_the_lists_own_order() {
    assert_eq!(
        ranked("ord", &["order b", "order a", "Order c"]),
        ["order b", "order a", "Order c"]
    );
    assert_eq!(
        ranked("ord", &["xx ord", "x ord", "ord"]),
        ["ord", "xx ord", "x ord"]
    );
}

#[test]
fn matching_ignores_case_on_both_sides() {
    assert_eq!(ranked("ORDER", &["order totals"]), ["order totals"]);
    assert_eq!(ranked("order", &["ORDER TOTALS"]), ["ORDER TOTALS"]);
}

#[test]
fn better_fuzzy_matches_come_first() {
    assert_eq!(
        ranked("abc", &["axxxxbxxxxc", "a_b_c", "ab_xxxxxxxc"]),
        ["a_b_c", "ab_xxxxxxxc", "axxxxbxxxxc"]
    );
}

#[test]
fn letters_out_of_order_do_not_match() {
    assert_eq!(ranked("tro", &["order"]), [] as [String; 0]);
}

#[test]
fn an_empty_query_keeps_everything_in_order() {
    assert_eq!(ranked("", &["b", "a"]), ["b", "a"]);
    assert_eq!(ranked("  ", &["b", "a"]), ["b", "a"]);
}

#[test]
fn every_word_of_the_query_must_match() {
    assert_eq!(
        ranked("blog 7", &["acme/blog#7", "acme/blog#8", "acme/shop#7"]),
        ["acme/blog#7"]
    );
}

#[test]
fn a_word_counts_by_the_field_it_matches_best() {
    let query = SearchQuery::new("alice");
    let found = query
        .find(&["acme/blog#7", "Fix the rates", "alice"])
        .unwrap();
    assert_eq!(found.rank().kind(), MatchKind::Exact);
    let found = query.find(&["Fix alice", "alice"]).unwrap();
    assert_eq!(found.rank().kind(), MatchKind::Exact);
}

#[test]
fn a_rank_is_the_worst_kind_among_the_words() {
    assert_eq!(
        kind_of("order total", "Order totals"),
        Some(MatchKind::Prefix)
    );
    assert_eq!(
        kind_of("order otal", "Order totals"),
        Some(MatchKind::Substring)
    );
    assert_eq!(kind_of("order otl", "Order totals"), Some(MatchKind::Fuzzy));
}

#[test]
fn the_matched_letters_are_given_by_position_in_each_field() {
    let found = SearchQuery::new("shp").find(&["acme/shop"]).unwrap();
    assert_eq!(found.highlights(), [vec![5, 6, 8]]);

    let found = SearchQuery::new("sho").find(&["acme/shop"]).unwrap();
    assert_eq!(found.highlights(), [vec![5, 6, 7]]);

    let found = SearchQuery::new("ALICE")
        .find(&["Fix rates", "alice"])
        .unwrap();
    assert_eq!(found.highlights(), [vec![], vec![0, 1, 2, 3, 4]]);

    let found = SearchQuery::new("fix ate").find(&["Fix rates"]).unwrap();
    assert_eq!(found.highlights(), [vec![0, 1, 2, 5, 6, 7]]);
}

#[test]
fn a_run_at_a_word_start_is_highlighted_before_an_earlier_run_inside_a_word() {
    let found = SearchQuery::new("or").find(&["fork or"]).unwrap();
    assert_eq!(found.highlights(), [vec![5, 6]]);
}
