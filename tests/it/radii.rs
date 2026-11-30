use guided_review::app::components::palette::{Radii, inside_edge};
use guided_review::platform::WindowRounding;

fn radii(rounding: u16) -> Radii {
    Radii::of_windows(WindowRounding::new(rounding))
}

#[test]
fn square_windows_make_every_corner_square() {
    assert_eq!(
        radii(0),
        Radii {
            panel: 0.,
            card: 0.,
            control: 0.,
            inner: 0.,
            mark: 0.,
            pill: 0.,
        }
    );
}

#[test]
fn slightly_round_windows_give_their_radius_to_cards_and_controls() {
    assert_eq!(
        radii(6),
        Radii {
            panel: 6.,
            card: 6.,
            control: 6.,
            inner: 6.,
            mark: 4.,
            pill: 6.,
        }
    );
}

#[test]
fn very_round_windows_do_not_round_a_control_past_the_app_s_own_look() {
    let round = radii(40);

    assert_eq!(round.card, 16.);
    assert_eq!(
        (round.control, round.inner, round.mark),
        (Radii::OWN.control, Radii::OWN.inner, Radii::OWN.mark)
    );
}

#[test]
fn the_inside_of_a_square_edge_is_square() {
    assert_eq!(inside_edge(0.), 0.);
    assert_eq!(inside_edge(12.), 11.);
}
