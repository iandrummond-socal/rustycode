//! Where the Buddy sits (settings keys `buddyScreen`, `buddyX`, `buddyY`; legacy `petScreen`, `petX`, `petY`). Pure maths over plain rectangles, so the
//! rules for unplugged displays, odd saved values and screens left of or below the main one are tested
//! without AppKit. The panel code turns `NSScreen`s into `Screen`s and applies the `Point` it gets back.

/// The panel's side in points.
pub const PANEL_SIZE: f64 = 96.0;
/// The gap kept between the panel and the edge of the usable area.
pub const MARGIN: f64 = 24.0;

/// A rectangle in AppKit screen points: origin at the bottom left, y grows upwards, and a screen left of or
/// below the main one has negative coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// The remembered spot: the screen's `localizedName`, and x and y from 0 to 1 inside the usable area with the
/// margins taken off, so the spot survives a change of resolution.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedSpot {
    pub screen: Option<String>,
    pub x: f64,
    pub y: f64,
}

/// The panel's bottom-left corner in AppKit screen points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// One display as the placement maths needs it: its `localizedName`, its usable area (`visibleFrame`, so
/// the menu bar and Dock are left out) and whether it is the fallback screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub name: String,
    pub area: Rect,
    pub main: bool,
}

/// Where a 0-to-1 value travels along one axis: from the low margin to the far edge less the panel and its
/// margin. On an area too small for that, the range collapses to its middle.
fn travel(start: f64, length: f64) -> (f64, f64) {
    let low = start + MARGIN;
    let high = start + length - MARGIN - PANEL_SIZE;
    if high >= low {
        (low, high)
    } else {
        let mid = start + (length - PANEL_SIZE) / 2.0;
        (mid, mid)
    }
}

/// A saved fraction made safe: NaN and infinities take the fallback, everything else is held to 0..1.
fn fraction(value: f64, fallback: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        fallback
    }
}

/// Hold one axis of the whole panel inside `[start, start + length]`; centred when it cannot fit.
fn clamp_axis(value: f64, start: f64, length: f64) -> f64 {
    let high = start + length - PANEL_SIZE;
    if high < start {
        start + (length - PANEL_SIZE) / 2.0
    } else if value.is_finite() {
        value.clamp(start, high)
    } else {
        high
    }
}

/// The first-run spot: lower right of the usable area, `MARGIN` points in from both edges.
pub fn default_origin(area: Rect) -> Point {
    let (_, x) = travel(area.x, area.width);
    let (y, _) = travel(area.y, area.height);
    Point { x, y }
}

/// The saved fractions for a panel at `origin` on a screen with usable `area`. The result is always within
/// 0..1, so a Buddy dragged into the margin is saved at the margin's edge.
pub fn normalise(origin: Point, area: Rect) -> (f64, f64) {
    let axis = |value: f64, start: f64, length: f64, fallback: f64| {
        let (low, high) = travel(start, length);
        if high > low {
            fraction((value - low) / (high - low), fallback)
        } else {
            fallback
        }
    };
    (axis(origin.x, area.x, area.width, 1.0), axis(origin.y, area.y, area.height, 0.0))
}

/// The point for saved fractions on a screen with usable `area`. Bad values (outside 0..1, NaN) are made
/// safe here, so a hand-edited or corrupt setting can never put the Buddy off screen.
pub fn denormalise(x: f64, y: f64, area: Rect) -> Point {
    let (x_low, x_high) = travel(area.x, area.width);
    let (y_low, y_high) = travel(area.y, area.height);
    let point = Point {
        x: x_low + fraction(x, 1.0) * (x_high - x_low),
        y: y_low + fraction(y, 0.0) * (y_high - y_low),
    };
    clamp(point, area)
}

/// Move the panel so all of it is inside `area`. Used after a drag, a display change or a wake.
pub fn clamp(origin: Point, area: Rect) -> Point {
    Point { x: clamp_axis(origin.x, area.x, area.width), y: clamp_axis(origin.y, area.y, area.height) }
}

/// The screen called `name`, else the main screen, else the first. `None` only when there are no screens.
/// Two displays with the same name resolve to the first, which is the best a name can do.
pub fn choose_screen(screens: &[Screen], name: Option<&str>) -> Option<usize> {
    name.and_then(|name| screens.iter().position(|s| s.name == name))
        .or_else(|| screens.iter().position(|s| s.main))
        .or(if screens.is_empty() { None } else { Some(0) })
}

/// The screen the panel at `origin` is on: the one whose usable area it overlaps most, else (released off
/// every screen) the one whose area is nearest the panel's centre.
pub fn screen_for(origin: Point, screens: &[Screen]) -> Option<usize> {
    let overlap = |a: Rect| {
        let w = (origin.x + PANEL_SIZE).min(a.x + a.width) - origin.x.max(a.x);
        let h = (origin.y + PANEL_SIZE).min(a.y + a.height) - origin.y.max(a.y);
        if w > 0.0 && h > 0.0 {
            w * h
        } else {
            0.0
        }
    };
    let distance = |a: Rect| {
        let cx = origin.x + PANEL_SIZE / 2.0;
        let cy = origin.y + PANEL_SIZE / 2.0;
        let dx = (a.x - cx).max(0.0).max(cx - (a.x + a.width));
        let dy = (a.y - cy).max(0.0).max(cy - (a.y + a.height));
        dx * dx + dy * dy
    };
    if !origin.x.is_finite() || !origin.y.is_finite() {
        return choose_screen(screens, None);
    }
    let best = screens
        .iter()
        .enumerate()
        .map(|(i, s)| (i, overlap(s.area)))
        .filter(|(_, o)| *o > 0.0)
        .max_by(|a, b| a.1.total_cmp(&b.1).then_with(|| b.0.cmp(&a.0)));
    best.map(|(i, _)| i).or_else(|| {
        screens
            .iter()
            .enumerate()
            .min_by(|a, b| distance(a.1.area).total_cmp(&distance(b.1.area)).then_with(|| a.0.cmp(&b.0)))
            .map(|(i, _)| i)
    })
}

/// Where to put the Buddy at launch or after a display change: the saved screen if it is still connected,
/// else the main one. Returns the screen's index and the panel's origin; `None` only with no screens.
/// The caller must not save the result when the saved screen was missing, so replugging it returns the Buddy.
pub fn restore(saved: Option<&SavedSpot>, screens: &[Screen]) -> Option<(usize, Point)> {
    let index = choose_screen(screens, saved.and_then(|s| s.screen.as_deref()))?;
    let area = screens[index].area;
    let origin = match saved {
        Some(spot) => denormalise(spot.x, spot.y, area),
        None => clamp(default_origin(area), area),
    };
    Some((index, origin))
}

/// The spot to save after a drag ends at `origin`: the screen it landed on, and where on it.
pub fn save(origin: Point, screens: &[Screen]) -> Option<SavedSpot> {
    let index = screen_for(origin, screens)?;
    let screen = &screens[index];
    let (x, y) = normalise(clamp(origin, screen.area), screen.area);
    Some(SavedSpot { screen: Some(screen.name.clone()), x, y })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect { x, y, width, height }
    }

    fn screen(name: &str, area: Rect, main: bool) -> Screen {
        Screen { name: name.into(), area, main }
    }

    fn inside(p: Point, a: Rect) -> bool {
        p.x >= a.x && p.y >= a.y && p.x + PANEL_SIZE <= a.x + a.width && p.y + PANEL_SIZE <= a.y + a.height
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    const LAPTOP: Rect = Rect { x: 0.0, y: 0.0, width: 1512.0, height: 944.0 };
    /// A display left of and below the main one: both coordinates negative.
    const LEFT_LOW: Rect = Rect { x: -2560.0, y: -400.0, width: 2560.0, height: 1415.0 };

    #[test]
    fn default_is_lower_right_with_the_margin() {
        assert_eq!(default_origin(LAPTOP), Point { x: 1512.0 - 96.0 - 24.0, y: 24.0 });
        assert_eq!(default_origin(LEFT_LOW), Point { x: -96.0 - 24.0, y: -400.0 + 24.0 });
        assert_eq!(normalise(default_origin(LAPTOP), LAPTOP), (1.0, 0.0));
    }

    #[test]
    fn normalise_and_denormalise_round_trip() {
        for area in [LAPTOP, LEFT_LOW, rect(1512.0, 200.0, 1920.0, 1055.0)] {
            for (x, y) in [(0.0, 0.0), (1.0, 1.0), (0.25, 0.75), (0.5, 0.5)] {
                let p = denormalise(x, y, area);
                assert!(inside(p, area), "{p:?} in {area:?}");
                let (nx, ny) = normalise(p, area);
                assert!(close(nx, x) && close(ny, y), "{x},{y} -> {nx},{ny} on {area:?}");
            }
        }
        // 0 sits at the left and bottom margins.
        assert_eq!(denormalise(0.0, 0.0, LEFT_LOW), Point { x: -2560.0 + 24.0, y: -400.0 + 24.0 });
    }

    #[test]
    fn values_outside_zero_to_one_are_held_to_the_edges() {
        assert_eq!(denormalise(-3.0, 7.0, LAPTOP), denormalise(0.0, 1.0, LAPTOP));
        assert_eq!(denormalise(1.5, -0.1, LAPTOP), denormalise(1.0, 0.0, LAPTOP));
        // A panel dragged into the margin or partly off the edge saves within 0..1.
        let (x, y) = normalise(Point { x: -50.0, y: 2000.0 }, LAPTOP);
        assert_eq!((x, y), (0.0, 1.0));
    }

    #[test]
    fn nan_and_infinity_fall_back_to_the_default_corner() {
        let default = denormalise(1.0, 0.0, LAPTOP);
        assert_eq!(denormalise(f64::NAN, f64::NAN, LAPTOP), default);
        assert_eq!(denormalise(f64::INFINITY, f64::NEG_INFINITY, LAPTOP), default);
        assert_eq!(denormalise(0.0, f64::NAN, LAPTOP).y, default.y);
        let p = clamp(Point { x: f64::NAN, y: f64::NAN }, LAPTOP);
        assert!(inside(p, LAPTOP), "{p:?}");
        assert_eq!(normalise(Point { x: f64::NAN, y: f64::NAN }, LAPTOP), (1.0, 0.0));
        let spot = SavedSpot { screen: None, x: f64::NAN, y: 0.5 };
        let (_, p) = restore(Some(&spot), &[screen("Built-in", LAPTOP, true)]).unwrap();
        assert!(inside(p, LAPTOP));
    }

    #[test]
    fn clamp_keeps_the_whole_panel_inside() {
        assert_eq!(clamp(Point { x: 1500.0, y: 940.0 }, LAPTOP), Point { x: 1512.0 - 96.0, y: 944.0 - 96.0 });
        assert_eq!(clamp(Point { x: -10.0, y: -10.0 }, LAPTOP), Point { x: 0.0, y: 0.0 });
        assert_eq!(clamp(Point { x: 100.0, y: 100.0 }, LAPTOP), Point { x: 100.0, y: 100.0 });
        assert_eq!(clamp(Point { x: 0.0, y: 0.0 }, LEFT_LOW), Point { x: -96.0, y: 0.0 });
        assert_eq!(clamp(Point { x: -9000.0, y: -9000.0 }, LEFT_LOW), Point { x: -2560.0, y: -400.0 });
    }

    #[test]
    fn a_screen_smaller_than_the_panel_and_margins_centres_it() {
        let tiny = rect(10.0, 20.0, 80.0, 130.0);
        let p = denormalise(1.0, 0.0, tiny);
        assert_eq!(p, Point { x: 10.0 + (80.0 - 96.0) / 2.0, y: 20.0 + (130.0 - 96.0) / 2.0 });
        // Too narrow for the panel: centred. Tall enough for the panel but not its margins: held at the edge.
        assert_eq!(clamp(Point { x: 500.0, y: 500.0 }, tiny), Point { x: p.x, y: 20.0 + 130.0 - 96.0 });
        assert_eq!(default_origin(tiny), p);
        // Nothing to travel along: the fractions fall back rather than dividing by zero.
        assert_eq!(normalise(p, tiny), (1.0, 0.0));
    }

    #[test]
    fn a_smaller_screen_than_the_one_saved_on_keeps_the_buddy_inside() {
        let big = rect(0.0, 0.0, 3008.0, 1667.0);
        let small = rect(0.0, 0.0, 1280.0, 775.0);
        let spot = save(Point { x: 2800.0, y: 1500.0 }, &[screen("Studio Display", big, true)]).unwrap();
        assert_eq!(spot.screen.as_deref(), Some("Studio Display"));
        // Same name, lower resolution: the same relative spot, still inside.
        let (i, p) = restore(Some(&spot), &[screen("Studio Display", small, true)]).unwrap();
        assert_eq!(i, 0);
        assert!(inside(p, small), "{p:?}");
        let (nx, ny) = normalise(p, small);
        assert!(close(nx, spot.x) && close(ny, spot.y));
    }

    #[test]
    fn choose_screen_by_name_then_main_then_first() {
        let screens = [
            screen("DELL U2720Q", LEFT_LOW, false),
            screen("Built-in Retina Display", LAPTOP, true),
            screen("DELL U2720Q", rect(1512.0, 0.0, 2560.0, 1415.0), false),
        ];
        assert_eq!(choose_screen(&screens, Some("DELL U2720Q")), Some(0));
        assert_eq!(choose_screen(&screens, Some("Sidecar")), Some(1));
        assert_eq!(choose_screen(&screens, None), Some(1));
        let no_main = [screen("A", LAPTOP, false), screen("B", LEFT_LOW, false)];
        assert_eq!(choose_screen(&no_main, Some("Z")), Some(0));
        assert_eq!(choose_screen(&[], Some("A")), None);
        assert_eq!(restore(None, &[]), None);
        assert_eq!(save(Point { x: 0.0, y: 0.0 }, &[]), None);
    }

    #[test]
    fn a_missing_screen_falls_back_to_main_and_replugging_returns() {
        let external = screen("LG UltraFine", LEFT_LOW, false);
        let laptop = screen("Built-in", LAPTOP, true);
        let saved = save(Point { x: -1500.0, y: 0.0 }, &[external.clone(), laptop.clone()]).unwrap();
        assert_eq!(saved.screen.as_deref(), Some("LG UltraFine"));

        // Unplugged: the Buddy goes to the laptop, inside it.
        let (i, p) = restore(Some(&saved), std::slice::from_ref(&laptop)).unwrap();
        assert_eq!(i, 0);
        assert!(inside(p, LAPTOP), "{p:?}");

        // Replugged: the untouched saved spot brings it back where it was.
        let (i, p) = restore(Some(&saved), &[laptop, external]).unwrap();
        assert_eq!(i, 1);
        assert!(inside(p, LEFT_LOW));
        assert!(close(p.x, -1500.0) && close(p.y, 0.0), "{p:?}");
    }

    #[test]
    fn no_saved_spot_uses_the_default_on_the_main_screen() {
        let screens = [screen("Ext", LEFT_LOW, false), screen("Built-in", LAPTOP, true)];
        assert_eq!(restore(None, &screens), Some((1, default_origin(LAPTOP))));
        let no_name = SavedSpot { screen: None, x: 0.0, y: 1.0 };
        assert_eq!(restore(Some(&no_name), &screens), Some((1, denormalise(0.0, 1.0, LAPTOP))));
    }

    #[test]
    fn screen_for_picks_the_most_overlap_or_the_nearest() {
        let screens = [screen("Left", LEFT_LOW, false), screen("Main", LAPTOP, true)];
        assert_eq!(screen_for(Point { x: 100.0, y: 100.0 }, &screens), Some(1));
        assert_eq!(screen_for(Point { x: -1000.0, y: -300.0 }, &screens), Some(0));
        // Straddling the seam: more of it is on the left screen.
        assert_eq!(screen_for(Point { x: -60.0, y: 100.0 }, &screens), Some(0));
        assert_eq!(screen_for(Point { x: -30.0, y: 100.0 }, &screens), Some(1));
        // Released off every screen: the nearest one, and saving clamps it back on.
        assert_eq!(screen_for(Point { x: 5000.0, y: 300.0 }, &screens), Some(1));
        assert_eq!(screen_for(Point { x: -4000.0, y: -2000.0 }, &screens), Some(0));
        let spot = save(Point { x: 5000.0, y: 300.0 }, &screens).unwrap();
        assert_eq!((spot.screen.as_deref(), spot.x), (Some("Main"), 1.0));
        assert_eq!(screen_for(Point { x: f64::NAN, y: 0.0 }, &screens), Some(1));
    }
}
