use std::cell::Cell;
use std::rc::Rc;

use gpui::{App, Bounds, Canvas, Pixels, Styled, Window, canvas};

/// Laid over its parent: keeps in `seen` what `see` reads from the parent's bounds as last drawn,
/// and when that changed calls `changed` once the frame is done, so a view drawn from it draws again.
pub fn bounds_watch<T: Copy + PartialEq + 'static>(
    seen: &Rc<Cell<T>>,
    see: impl Fn(Bounds<Pixels>, &Window) -> T + 'static,
    changed: impl Fn(&mut App) + 'static,
) -> Canvas<()> {
    let seen = Rc::clone(seen);
    let changed = Rc::new(changed);
    canvas(
        move |bounds, window, cx| {
            let now = see(bounds, window);
            if seen.replace(now) != now {
                let changed = Rc::clone(&changed);
                cx.defer(move |cx| changed(cx));
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_full()
}
