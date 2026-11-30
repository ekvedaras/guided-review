use std::fmt::Write;

use guided_review::app::components::diagram::{DiagramDrawer, Strip, Svg, rasterize, write_png};
use guided_review::app::components::palette::{Appearance, Colors, Theme};
use guided_review::platform::{OmarchyPalette, ThemeColor};

const FLOWCHART: &str = "flowchart TD\n  A[Open the tour] --> B{Has diagram?}\n  B -->|yes| C[Draw it]\n  B -->|no| D[Skip]\n";

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a colour channel is 0.0..=1.0, so the byte is 0..=255"
)]
fn channels(color: gpui::Rgba) -> [u8; 3] {
    [color.r, color.g, color.b].map(|channel| (channel * 255.0).round() as u8)
}

fn hex(color: gpui::Rgba) -> String {
    let [r, g, b] = channels(color);
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn svg(appearance: Appearance, source: &str) -> Svg {
    DiagramDrawer::for_theme(Theme::Own(appearance))
        .svg(source)
        .expect("diagram draws")
}

#[test]
fn a_diagram_has_no_ground_of_its_own_so_the_page_shows_through_and_is_in_the_app_font() {
    for appearance in [Appearance::Light, Appearance::Dark] {
        let svg = svg(appearance, FLOWCHART);
        let bitmap = rasterize(&svg, 1.0, &Strip::cut(svg.height(), 1.0)[0]).unwrap();

        assert_eq!(
            bitmap.as_bytes(0).unwrap()[..4],
            [0, 0, 0, 0],
            "{appearance:?} diagram covers the page at its corner"
        );
        assert!(
            svg.text().contains(Colors::of(appearance).fonts.drawn_text),
            "{appearance:?} diagram is not in the app font"
        );
        assert!(svg.width() > 0.0 && svg.height() > 0.0);
    }
}

#[test]
fn nodes_take_the_colours_of_the_appearance() {
    let light = svg(Appearance::Light, FLOWCHART);
    let dark = svg(Appearance::Dark, FLOWCHART);

    assert!(
        light
            .text()
            .contains(&hex(Colors::of(Appearance::Light).text))
    );
    assert!(
        dark.text()
            .contains(&hex(Colors::of(Appearance::Dark).text))
    );
    assert!(
        !dark
            .text()
            .contains(&hex(Colors::of(Appearance::Light).background))
    );
}

#[test]
fn text_that_is_not_mermaid_is_an_error() {
    assert!(
        DiagramDrawer::for_theme(Theme::Own(Appearance::Dark))
            .svg("this is not a diagram")
            .is_err()
    );
}

fn tall_flowchart(nodes: usize) -> String {
    let mut source = String::from("flowchart TD\n");
    for node in 1..nodes {
        writeln!(source, "  N{} --> N{node}", node - 1).ok();
    }
    source
}

#[test]
fn a_diagram_is_cut_into_strips_of_at_most_4096_device_pixels() {
    let strips = Strip::cut(5000.0, 2.0);

    let rows: Vec<_> = strips.iter().map(Strip::rows).collect();
    assert_eq!(rows, [0..4096, 4096..8192, 8192..10000]);
    assert_eq!(strips[2].height(), 904.0);
}

#[test]
fn a_short_diagram_is_one_strip() {
    let strips = Strip::cut(300.0, 2.0);

    assert_eq!(strips.len(), 1);
    assert_eq!(strips[0].rows(), 0..600);
    assert_eq!(strips[0].height(), 300.0);
}

#[test]
fn a_strip_is_drawn_at_screen_scale_with_blue_and_red_swapped_for_gpui() {
    let svg = svg(Appearance::Dark, &tall_flowchart(80));
    let strips = Strip::cut(svg.height(), 2.0);
    assert!(
        strips.len() > 1,
        "the test diagram must be taller than one strip"
    );

    let last = strips.last().unwrap();
    let bitmap = rasterize(&svg, 2.0, last).unwrap();

    let size = bitmap.size(0);
    assert_eq!(size.width.0 as f32, (svg.width() * 2.0).ceil());
    assert_eq!(size.height.0, i32::try_from(last.rows().len()).unwrap());
    let [r, g, b] = channels(Colors::of(Appearance::Dark).text);
    let drawn = bitmap.as_bytes(0).unwrap();
    assert!(
        drawn.as_chunks::<4>().0.contains(&[b, g, r, 0xff]),
        "no solid pixel in the text colour, in blue-green-red order"
    );
}

mod memory {
    use super::*;
    use guided_review::app::components::diagram::{DiagramMemory, Showing};

    /// Bitmaps are opaque to the memory; a name is enough to tell them apart.
    type Bitmap = &'static str;

    const OTHER: &str = "flowchart LR\n  X --> Y\n";

    #[allow(
        clippy::unnecessary_wraps,
        reason = "DiagramMemory::show takes an Option, where None is the step without a diagram"
    )]
    fn showing(source: &str, appearance: Appearance, scale: f32) -> Option<Showing<'_>> {
        Some(Showing {
            source,
            theme: Theme::Own(appearance),
            scale,
        })
    }

    /// Draws every SVG the memory asks for, as the app does in the background.
    fn draw_svgs(memory: &mut DiagramMemory<Bitmap>) {
        for job in memory.svgs_to_draw() {
            let svg = DiagramDrawer::for_theme(job.theme).svg(&job.source);
            memory.put_svg(&job, svg);
        }
    }

    fn put_bitmaps(memory: &mut DiagramMemory<Bitmap>, bitmap: Bitmap) -> usize {
        let jobs = memory.strips_to_draw();
        let count = jobs.len();
        for job in jobs {
            assert!(memory.put_bitmap(&job, bitmap).is_none());
        }
        count
    }

    fn on_screen(source: &str, appearance: Appearance) -> DiagramMemory<Bitmap> {
        let mut memory = DiagramMemory::default();
        memory.show(showing(source, appearance, 2.0));
        draw_svgs(&mut memory);
        memory.set_on_screen(0, true);
        put_bitmaps(&mut memory, "first");
        memory
    }

    #[test]
    fn showing_a_diagram_draws_its_svg_for_both_appearances_current_first() {
        let mut memory = DiagramMemory::<Bitmap>::default();
        memory.show(showing(FLOWCHART, Appearance::Dark, 2.0));

        let jobs = memory.svgs_to_draw();

        let themes: Vec<_> = jobs.iter().map(|job| job.theme).collect();
        assert_eq!(
            themes,
            [Theme::Own(Appearance::Dark), Theme::Own(Appearance::Light)]
        );
        assert!(memory.svgs_to_draw().is_empty(), "drawing twice");
    }

    #[test]
    fn an_omarchy_theme_is_drawn_alone_and_its_next_theme_anew() {
        let dark = ThemeColor::new(0x101112);
        let grey = ThemeColor::new(0x808284);
        let first = OmarchyPalette {
            background: dark,
            foreground: grey,
            accent: grey,
            red: grey,
            orange: grey,
            yellow: grey,
            green: grey,
            cyan: grey,
            blue: grey,
            magenta: grey,
        };
        let next = OmarchyPalette {
            background: ThemeColor::new(0x18191a),
            ..first
        };
        let mut memory = DiagramMemory::<Bitmap>::default();
        for palette in [first, next] {
            let theme = Theme::Omarchy(palette);
            memory.show(Some(Showing {
                source: FLOWCHART,
                theme,
                scale: 2.0,
            }));

            let jobs = memory.svgs_to_draw();

            assert_eq!(
                jobs.iter().map(|job| job.theme).collect::<Vec<_>>(),
                [theme]
            );
            let svg = DiagramDrawer::for_theme(theme).svg(FLOWCHART).unwrap();
            assert!(svg.text().contains(&hex(theme.colors().surface)));
        }
    }

    #[test]
    fn svgs_are_kept_across_theme_switches_and_steps() {
        let mut memory = DiagramMemory::<Bitmap>::default();
        memory.show(showing(FLOWCHART, Appearance::Dark, 2.0));
        draw_svgs(&mut memory);
        memory.show(showing(OTHER, Appearance::Dark, 2.0));
        draw_svgs(&mut memory);

        memory.show(showing(FLOWCHART, Appearance::Light, 2.0));

        assert!(memory.svgs_to_draw().is_empty());
        assert_ne!(memory.strips(), [] as [Strip; 0]);
    }

    #[test]
    fn a_strip_on_screen_is_drawn_once_in_the_current_appearance_at_screen_scale() {
        let mut memory = DiagramMemory::<Bitmap>::default();
        memory.show(showing(FLOWCHART, Appearance::Light, 2.0));
        draw_svgs(&mut memory);

        memory.set_on_screen(0, true);
        let jobs = memory.strips_to_draw();

        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].scale, 2.0);
        assert!(
            jobs[0]
                .svg
                .text()
                .contains(&hex(Colors::of(Appearance::Light).background))
        );
        assert!(memory.strips_to_draw().is_empty(), "drawing twice");
        memory.put_bitmap(&jobs[0].clone(), "light");
        memory.set_on_screen(0, true);
        assert!(memory.strips_to_draw().is_empty(), "drawing what is drawn");
        assert_eq!(memory.bitmap(0), Some(&"light"));
    }

    #[test]
    fn a_strip_that_leaves_the_screen_gives_up_its_bitmap() {
        let mut memory = on_screen(FLOWCHART, Appearance::Dark);

        let dropped = memory.set_on_screen(0, false);

        assert_eq!(dropped, Some("first"));
        assert_eq!(memory.bitmap(0), None);
    }

    #[test]
    fn no_strip_is_drawn_while_off_screen() {
        let mut memory = DiagramMemory::<Bitmap>::default();
        memory.show(showing(FLOWCHART, Appearance::Dark, 2.0));
        draw_svgs(&mut memory);

        memory.set_on_screen(0, false);

        assert!(memory.strips_to_draw().is_empty());
    }

    #[test]
    fn a_strip_counts_as_new_on_screen_again_after_a_theme_or_scale_change() {
        let mut memory = on_screen(FLOWCHART, Appearance::Dark);
        assert!(memory.is_on_screen(0));

        memory.show(showing(FLOWCHART, Appearance::Light, 2.0));
        assert!(
            !memory.is_on_screen(0),
            "the new theme's strip must be drawn"
        );

        memory.set_on_screen(0, true);
        memory.show(showing(FLOWCHART, Appearance::Light, 1.0));
        assert!(
            !memory.is_on_screen(0),
            "the new scale's strip must be drawn"
        );
    }

    #[test]
    fn a_theme_switch_drops_the_bitmaps_of_the_old_theme() {
        let mut memory = on_screen(FLOWCHART, Appearance::Dark);

        let dropped = memory.show(showing(FLOWCHART, Appearance::Light, 2.0));
        memory.set_on_screen(0, true);
        let jobs = memory.strips_to_draw();

        assert_eq!(dropped, ["first"]);
        assert_eq!(memory.bitmap(0), None);
        assert!(
            jobs[0]
                .svg
                .text()
                .contains(&hex(Colors::of(Appearance::Light).background))
        );
    }

    #[test]
    fn another_step_drops_the_bitmaps_of_the_last_one() {
        let mut memory = on_screen(FLOWCHART, Appearance::Dark);

        assert_eq!(
            memory.show(showing(OTHER, Appearance::Dark, 2.0)),
            ["first"]
        );
        assert_eq!(memory.bitmap(0), None);
    }

    #[test]
    fn a_step_with_no_diagram_drops_every_bitmap() {
        let mut memory = on_screen(FLOWCHART, Appearance::Dark);

        assert_eq!(memory.show(None), ["first"]);
    }

    #[test]
    fn a_new_screen_scale_drops_the_bitmaps_and_draws_again() {
        let mut memory = on_screen(FLOWCHART, Appearance::Dark);

        let dropped = memory.show(showing(FLOWCHART, Appearance::Dark, 1.0));
        memory.set_on_screen(0, true);

        assert_eq!(dropped, ["first"]);
        assert_eq!(memory.strips_to_draw()[0].scale, 1.0);
    }

    #[test]
    fn showing_the_same_thing_again_keeps_the_bitmaps() {
        let mut memory = on_screen(FLOWCHART, Appearance::Dark);

        assert_eq!(
            memory.show(showing(FLOWCHART, Appearance::Dark, 2.0)),
            [] as [&str; 0]
        );
        assert_eq!(memory.bitmap(0), Some(&"first"));
    }

    #[test]
    fn a_bitmap_drawn_for_an_old_theme_is_turned_away() {
        let mut memory = DiagramMemory::<Bitmap>::default();
        memory.show(showing(FLOWCHART, Appearance::Dark, 2.0));
        draw_svgs(&mut memory);
        memory.set_on_screen(0, true);
        let job = memory.strips_to_draw().remove(0);

        memory.show(showing(FLOWCHART, Appearance::Light, 2.0));

        assert_eq!(memory.put_bitmap(&job, "late dark"), Some("late dark"));
        assert_eq!(memory.bitmap(0), None);
    }

    #[test]
    fn a_strip_that_could_not_be_drawn_says_why_and_is_not_drawn_again_until_the_diagram_changes() {
        let mut memory = DiagramMemory::<Bitmap>::default();
        memory.show(showing(FLOWCHART, Appearance::Dark, 2.0));
        draw_svgs(&mut memory);
        memory.set_on_screen(0, true);
        let job = memory.strips_to_draw().remove(0);

        memory.strip_failed(&job, "the strip has no pixels".into());
        memory.set_on_screen(0, true);

        assert_eq!(
            memory.strip_failure(0).map(AsRef::as_ref),
            Some("the strip has no pixels")
        );
        assert!(
            memory.strips_to_draw().is_empty(),
            "drawing what cannot be drawn"
        );
        memory.show(showing(FLOWCHART, Appearance::Light, 2.0));
        assert!(memory.strip_failure(0).is_none());
    }

    #[test]
    fn a_bitmap_for_a_strip_that_left_the_screen_is_turned_away() {
        let mut memory = DiagramMemory::<Bitmap>::default();
        memory.show(showing(FLOWCHART, Appearance::Dark, 2.0));
        draw_svgs(&mut memory);
        memory.set_on_screen(0, true);
        let job = memory.strips_to_draw().remove(0);

        memory.set_on_screen(0, false);

        assert_eq!(memory.put_bitmap(&job, "late"), Some("late"));
    }

    #[test]
    fn only_strips_on_screen_hold_bitmaps() {
        let mut memory = DiagramMemory::<Bitmap>::default();
        memory.show(showing(&tall_flowchart(80), Appearance::Dark, 2.0));
        draw_svgs(&mut memory);
        let strips = memory.strips().len();
        assert!(strips > 1);

        memory.set_on_screen(strips - 1, true);
        put_bitmaps(&mut memory, "bottom");

        let held: Vec<_> = (0..strips)
            .filter(|&i| memory.bitmap(i).is_some())
            .collect();
        assert_eq!(held, [strips - 1]);
    }

    #[test]
    fn a_broken_diagram_has_no_strips_and_says_why() {
        let mut memory = DiagramMemory::<Bitmap>::default();
        memory.show(showing("not a diagram", Appearance::Dark, 2.0));
        draw_svgs(&mut memory);

        assert_eq!(memory.strips(), [] as [Strip; 0]);
        assert!(memory.error().is_some());
    }
}

#[test]
fn a_zoomed_diagram_lies_on_the_page_ground_so_its_lines_show_on_the_dark_backdrop() {
    let svg = svg(Appearance::Dark, FLOWCHART);
    let ground = Colors::of(Appearance::Dark).background;
    let folder = tempfile::TempDir::new().unwrap();
    let path = folder.path().join("zoomed.png");

    write_png(&svg, 2.0, ground, &path).unwrap();

    let picture = image::open(&path).unwrap().to_rgba8();
    let [r, g, b] = channels(ground);
    assert_eq!(picture.get_pixel(0, 0).0, [r, g, b, 255]);
}

#[test]
fn a_zoomed_diagram_too_big_for_one_texture_is_drawn_smaller() {
    let svg = svg(Appearance::Dark, FLOWCHART);
    let folder = tempfile::TempDir::new().unwrap();
    let path = folder.path().join("zoomed.png");

    let scale = write_png(
        &svg,
        10_000.0,
        Colors::of(Appearance::Dark).background,
        &path,
    )
    .unwrap();

    let picture = image::open(&path).unwrap();
    assert!(scale < 10_000.0);
    assert!(picture.width().max(picture.height()) <= 4096);
}

#[test]
fn a_diagram_is_as_tall_as_what_it_draws_not_a_dot_merman_leaves_below_it() {
    let svg = svg(
        Appearance::Dark,
        "stateDiagram-v2\n  [*] --> Idle\n  Idle --> Reopening: saved\n  Idle --> Waiting: busy\n  Waiting --> Waiting: still busy\n  Waiting --> Reopening: work ends\n",
    );
    let tree = usvg::Tree::from_data(svg.text().as_bytes(), &usvg::Options::default()).unwrap();
    let lowest_shape = lowest_visible_shape(tree.root());

    assert!(
        svg.height() - lowest_shape < 10.,
        "{} tall, its lowest shape ends at {lowest_shape}",
        svg.height()
    );
}

fn lowest_visible_shape(group: &usvg::Group) -> f32 {
    group
        .children()
        .iter()
        .map(|node| {
            if let usvg::Node::Group(group) = node {
                return lowest_visible_shape(group);
            }
            let bounds = node.abs_stroke_bounding_box();
            if bounds.width().max(bounds.height()) < 1. {
                0.
            } else {
                bounds.bottom()
            }
        })
        .fold(0., f32::max)
}
