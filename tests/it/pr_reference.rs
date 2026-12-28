use guided_review::pr_reference::PrReference;
use guided_review::pull_request::RepoName;

#[test]
fn a_number_a_short_form_and_a_link_name_a_pr_and_other_words_do_not() {
    let in_shop = || PrReference::InRepo {
        repo: RepoName::new("acme", "shop"),
        number: 12,
    };
    for (typed, named) in [
        ("12", Some(PrReference::Number(12))),
        (" #12 ", Some(PrReference::Number(12))),
        ("acme/shop#12", Some(in_shop())),
        ("https://github.com/acme/shop/pull/12", Some(in_shop())),
        (
            "https://github.com/acme/shop/pull/12/files",
            Some(in_shop()),
        ),
        ("shop#12", None),
        ("fix is:open/x#12", None),
        ("cart 12", None),
        ("", None),
    ] {
        assert_eq!(PrReference::parse(typed), named, "{typed:?}");
    }
}
