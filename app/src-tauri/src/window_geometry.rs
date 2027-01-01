//! Size and position of the windows. Only arithmetic: nothing here asks the system or
//! moves a window.
//!
//! All values are logical pixels. An outer size includes the frame that the system
//! draws, an inner size does not. The page measures its parts in whole pixels
//! (`geometry.ts`). Do not correct a layout after the windows moved.

use crate::app_state::{Edge, WindowLayoutRequest};

/// Between the tray icon and the window.
const ICON_MARGIN: f64 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Area {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) width: f64,
    pub(crate) height: f64,
}

impl Area {
    pub(crate) fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    fn between(left: f64, top: f64, right: f64, bottom: f64) -> Self {
        Self::new(left, top, right - left, bottom - top)
    }

    fn right(self) -> f64 {
        self.x + self.width
    }

    fn bottom(self) -> f64 {
        self.y + self.height
    }

    /// The part that both share, or `None` if they do not overlap.
    pub(crate) fn intersect(self, other: Self) -> Option<Self> {
        let shared = Self::between(
            self.x.max(other.x),
            self.y.max(other.y),
            self.right().min(other.right()),
            self.bottom().min(other.bottom()),
        );
        (shared.width > 0.0 && shared.height > 0.0).then_some(shared)
    }

    pub(crate) fn contains(self, (x, y): (f64, f64)) -> bool {
        self.x <= x && x < self.right() && self.y <= y && y < self.bottom()
    }
}

/// The tray icon, and the edge of the screen that holds it.
#[derive(Clone, Copy)]
pub(crate) struct Tray {
    pub(crate) center: (f64, f64),
    pub(crate) size: (f64, f64),
    pub(crate) edge: Edge,
}

/// What the system says about the screen and the windows.
pub(crate) struct Surroundings {
    /// The screen without the panels that the system reports.
    pub(crate) area: Area,
    pub(crate) tray: Option<Tray>,
    /// Where the person moved the window. It stays there as far as the size allows.
    pub(crate) kept_position: Option<(f64, f64)>,
    /// Which corner to use while the place of the tray icon is unknown.
    pub(crate) tray_is_at_top: bool,
    pub(crate) main_frame: (f64, f64),
    /// `None` if there is no browser window.
    pub(crate) browser_frame: Option<(f64, f64)>,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Placement {
    pub(crate) position: (f64, f64),
    /// These three are inner sizes.
    pub(crate) size: (f64, f64),
    pub(crate) smallest: (f64, f64),
    pub(crate) largest: (f64, f64),
}

#[derive(Debug, PartialEq)]
pub(crate) struct WindowLayout {
    pub(crate) main: Placement,
    pub(crate) browser: Option<Placement>,
    /// The side of the main window where the browser is: `left` or `right`.
    pub(crate) browser_side: &'static str,
}

pub(crate) fn window_layout(
    request: &WindowLayoutRequest,
    surroundings: &Surroundings,
) -> WindowLayout {
    let tray = surroundings.tray;
    let area = tray.map_or(surroundings.area, |tray| {
        exclude_tray_panel(surroundings.area, tray)
    });
    let single = request.mode == "single";
    let width = if single {
        request.single_window_width
    } else {
        request.remote_pane_width
    };
    let mut height = remote_content_height(
        request.remote_chrome_height,
        request.remote_row_height,
        request.remote_count,
        request.remote_list_min_height,
        request.global_search_height,
    )
    .max(f64::from(request.dialog_min_height));
    if single {
        // Single-window height follows the remote list. The file viewport
        // fills leftover space and scrolls; file count must not grow the frame.
        height = height.max(f64::from(request.browser_min_height));
    }
    let frame = surroundings.main_frame;
    let main_size = outer_size((f64::from(width), height), frame, area);
    let main_position = match (surroundings.kept_position, tray) {
        (Some(position), _) => position,
        (None, Some(tray)) => position_beside(tray, main_size),
        (None, None) => corner_position(area, main_size, surroundings.tray_is_at_top),
    };
    let main_position = moved_inside(main_position, main_size, area);
    let main = placement(main_position, main_size, frame, (360.0, height), area);

    let browser_frame = surroundings
        .browser_frame
        .filter(|_| request.mode == "multiple");
    let Some(frame) = browser_frame else {
        return WindowLayout {
            main,
            browser: None,
            browser_side: "right",
        };
    };
    let height = f64::from(request.browser_chrome_height)
        + f64::from(request.browser_row_height) * request.browser_items.max(1) as f64
        + f64::from(request.browser_search_height);
    let height = height.max(f64::from(request.browser_min_height));
    let size = outer_size((f64::from(request.browser_width), height), frame, area);
    let main_right = main_position.0 + main_size.0;
    let space_right = area.right() - main_right;
    let space_left = main_position.0 - area.x;
    let x = if space_right >= size.0 || space_right >= space_left {
        main_right
    } else {
        main_position.0 - size.0
    };
    // The top of the selected card.
    let y = main_position.1
        + f64::from(request.remote_card_top)
        + f64::from(request.remote_row_height) * request.selected_index as f64;
    let position = moved_inside((x, y), size, area);
    WindowLayout {
        main,
        browser: Some(placement(position, size, frame, (200.0, 120.0), area)),
        // Compared by its middle, because on a narrow screen the windows overlap.
        browser_side: if position.0 + size.0 / 2.0 < main_position.0 {
            "left"
        } else {
            "right"
        },
    }
}

fn outer_size(inner: (f64, f64), frame: (f64, f64), area: Area) -> (f64, f64) {
    (
        (inner.0 + frame.0).min(area.width),
        (inner.1 + frame.1).min(area.height),
    )
}

fn placement(
    position: (f64, f64),
    outer: (f64, f64),
    frame: (f64, f64),
    smallest: (f64, f64),
    area: Area,
) -> Placement {
    let inner = |outer: (f64, f64)| ((outer.0 - frame.0).max(1.0), (outer.1 - frame.1).max(1.0));
    let largest = inner((area.width, area.height));
    Placement {
        position,
        size: inner(outer),
        smallest: (smallest.0.min(largest.0), smallest.1.min(largest.1)),
        largest,
    }
}

fn remote_content_height(
    chrome: u32,
    row: u32,
    count: usize,
    list_minimum: u32,
    search: u32,
) -> f64 {
    let list_height = (f64::from(row) * count as f64).max(f64::from(list_minimum));
    f64::from(chrome) + list_height + f64::from(search)
}

/// The edge of the screen that holds the tray icon. An icon outside the work area is
/// in a panel, so its side is certain. Otherwise the edge that was `remembered` wins,
/// so that the window does not jump, and then the nearest one.
pub(crate) fn tray_edge(icon: (f64, f64), area: Area, remembered: Option<Edge>) -> Edge {
    if icon.0 <= area.x {
        return Edge::Left;
    }
    if icon.0 >= area.right() {
        return Edge::Right;
    }
    if icon.1 <= area.y {
        return Edge::Top;
    }
    if icon.1 >= area.bottom() {
        return Edge::Bottom;
    }
    if let Some(edge) = remembered {
        return edge;
    }
    let mut nearest = (Edge::Left, icon.0 - area.x);
    for (edge, distance) in [
        (Edge::Right, area.right() - icon.0),
        (Edge::Top, icon.1 - area.y),
        (Edge::Bottom, area.bottom() - icon.1),
    ] {
        if distance < nearest.1 {
            nearest = (edge, distance);
        }
    }
    nearest.0
}

/// The part of `area` that a window can use without covering the panel with the tray
/// icon. Some systems do not report that panel.
fn exclude_tray_panel(area: Area, tray: Tray) -> Area {
    let (width, height) = tray.size;
    let left = tray.center.0 - width / 2.0;
    let top = tray.center.1 - height / 2.0;
    let icon = Area::new(left, top, width, height);
    if !area.contains((left + width / 2.0, top + height / 2.0)) {
        return area;
    }
    // A corner tray icon is often nearer the side than the panel edge. Still
    // carve out every strip the icon occupies so the window cannot sit under
    // the panel when the work area still includes it (common on Wayland).
    let mut free = (area.x, area.y, area.right(), area.bottom());
    if tray.edge == Edge::Left || icon.x < area.x + width {
        free.0 = free.0.max(icon.right() + ICON_MARGIN);
    }
    if tray.edge == Edge::Top || icon.y < area.y + height {
        free.1 = free.1.max(icon.bottom() + ICON_MARGIN);
    }
    if tray.edge == Edge::Right || icon.right() > area.right() - width {
        free.2 = free.2.min(icon.x - ICON_MARGIN);
    }
    if tray.edge == Edge::Bottom || icon.bottom() > area.bottom() - height {
        free.3 = free.3.min(icon.y - ICON_MARGIN);
    }
    let free = Area::between(free.0, free.1, free.2, free.3);
    Area::new(free.x, free.y, free.width.max(1.0), free.height.max(1.0))
}

fn position_beside(tray: Tray, (width, height): (f64, f64)) -> (f64, f64) {
    let (x, y) = tray.center;
    match tray.edge {
        Edge::Left => (x + ICON_MARGIN, y - height / 2.0),
        Edge::Right => (x - width - ICON_MARGIN, y - height / 2.0),
        Edge::Top => (x - width / 2.0, y + ICON_MARGIN),
        Edge::Bottom => (x - width / 2.0, y - height - ICON_MARGIN),
    }
}

fn corner_position(area: Area, (width, height): (f64, f64), top: bool) -> (f64, f64) {
    let y = if top {
        area.y + ICON_MARGIN
    } else {
        area.bottom() - height - ICON_MARGIN
    };
    (area.right() - width - ICON_MARGIN, y)
}

/// Moves a window as little as possible to fit into `area`. One that is too large
/// starts at the top left.
fn moved_inside((x, y): (f64, f64), (width, height): (f64, f64), area: Area) -> (f64, f64) {
    (
        x.min(area.right() - width).max(area.x),
        y.min(area.bottom() - height).max(area.y),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use Edge::{Bottom, Left, Right, Top};

    /// A 1920 x 1080 screen with a 32 pixel panel at the top.
    const SCREEN: Area = Area {
        x: 0.0,
        y: 32.0,
        width: 1920.0,
        height: 1048.0,
    };

    fn tray(edge: Edge, center: (f64, f64)) -> Tray {
        Tray {
            center,
            size: (24.0, 24.0),
            edge,
        }
    }

    #[test]
    fn window_is_placed_beside_the_tray_icon() {
        let place = |edge, icon, size, area| {
            moved_inside(position_beside(tray(edge, icon), size), size, area)
        };
        #[rustfmt::skip]
        let table = [
            // Centered on the icon, 8 pixels away from it.
            (Top, (960.0, 16.0), (760.0, 32.0)),
            (Top, (960.0, 200.0), (760.0, 208.0)),
            (Bottom, (960.0, 1060.0), (760.0, 452.0)),
            (Left, (20.0, 500.0), (28.0, 200.0)),
            (Right, (1900.0, 500.0), (1492.0, 200.0)),
            // Kept inside the work area near a corner.
            (Top, (1900.0, 16.0), (1520.0, 32.0)),
            (Top, (10.0, 16.0), (0.0, 32.0)),
            (Bottom, (1900.0, 1100.0), (1520.0, 480.0)),
            (Right, (1900.0, 1070.0), (1492.0, 480.0)),
            (Left, (20.0, 40.0), (28.0, 32.0)),
        ];
        for (edge, icon, expected) in table {
            let position = place(edge, icon, (400.0, 600.0), SCREEN);
            assert_eq!(position, expected, "{edge:?} {icon:?}");
        }
        // Larger than the screen: the top left corner stays visible.
        assert_eq!(
            place(Top, (1900.0, 16.0), (2400.0, 1400.0), SCREEN),
            (0.0, 32.0)
        );
        // A second monitor to the left has negative coordinates.
        let second = Area::new(-1280.0, 0.0, 1280.0, 1024.0);
        assert_eq!(
            place(Top, (-100.0, 10.0), (400.0, 300.0), second),
            (-400.0, 18.0)
        );
    }

    #[test]
    fn work_area_excludes_the_strip_that_holds_the_tray_icon() {
        let full = Area::new(0.0, 0.0, 1920.0, 1080.0);
        #[rustfmt::skip]
        let table = [
            (Top, (912.0, 16.0), Area::new(0.0, 36.0, 1920.0, 1044.0)),
            (Bottom, (912.0, 1064.0), Area::new(0.0, 0.0, 1920.0, 1044.0)),
            (Left, (16.0, 512.0), Area::new(36.0, 0.0, 1884.0, 1080.0)),
            (Right, (1904.0, 512.0), Area::new(0.0, 0.0, 1884.0, 1080.0)),
            // A corner icon removes both strips.
            (Top, (1904.0, 16.0), Area::new(0.0, 36.0, 1884.0, 1044.0)),
            (Right, (1904.0, 22.0), Area::new(0.0, 42.0, 1884.0, 1038.0)),
            // An icon outside the work area removes nothing.
            (Top, (912.0, -28.0), full),
        ];
        for (edge, icon, expected) in table {
            let free = exclude_tray_panel(full, tray(edge, icon));
            assert_eq!(free, expected, "{edge:?} {icon:?}");
        }
    }

    #[test]
    fn tray_edge_does_not_jump() {
        #[rustfmt::skip]
        let table = [
            // Outside the work area the side is certain.
            ((960.0, 10.0), None, Top), ((960.0, 1080.0), None, Bottom),
            ((0.0, 500.0), None, Left), ((1920.0, 500.0), Some(Top), Right),
            // Inside it the remembered edge wins, then the nearest one.
            ((960.0, 540.0), Some(Left), Left), ((100.0, 540.0), None, Left),
            ((1900.0, 900.0), None, Right), ((960.0, 1079.0), None, Bottom),
            ((1900.0, 40.0), None, Top),
        ];
        for (icon, remembered, expected) in table {
            assert_eq!(tray_edge(icon, SCREEN, remembered), expected, "{icon:?}");
        }
    }

    #[test]
    fn window_goes_to_a_corner_while_the_icon_is_unknown() {
        let size = (400.0, 300.0);
        assert_eq!(corner_position(SCREEN, size, true), (1512.0, 40.0));
        assert_eq!(corner_position(SCREEN, size, false), (1512.0, 772.0));
    }

    #[test]
    fn empty_remote_list_keeps_its_usable_minimum_height() {
        assert_eq!(remote_content_height(142, 40, 0, 180, 0), 322.0);
        assert_eq!(remote_content_height(142, 40, 2, 180, 0), 322.0);
        assert_eq!(remote_content_height(142, 40, 5, 180, 0), 342.0);
    }

    fn request(mode: &str) -> WindowLayoutRequest {
        serde_json::from_value(serde_json::json!({
            "mode": mode, "selectedIndex": 1, "remoteCount": 5, "browserItems": 10,
            "remoteCardTop": 60, "globalSearchHeight": 0, "browserSearchHeight": 0,
            "remoteChromeHeight": 142, "remoteRowHeight": 40, "remoteListMinHeight": 180,
            "remotePaneWidth": 380, "singleWindowWidth": 900, "browserChromeHeight": 90,
            "browserRowHeight": 30, "browserWidth": 620, "browserMinHeight": 360,
            "dialogMinHeight": 300, "availableX": 0.0, "availableY": 32.0,
            "availableWidth": 1920.0, "availableHeight": 1048.0
        }))
        .unwrap()
    }

    fn surroundings(icon: (f64, f64)) -> Surroundings {
        Surroundings {
            area: SCREEN,
            tray: Some(tray(Top, icon)),
            kept_position: None,
            tray_is_at_top: false,
            main_frame: (0.0, 0.0),
            browser_frame: Some((0.0, 0.0)),
        }
    }

    #[test]
    fn browser_opens_beside_the_selected_card() {
        let layout = window_layout(&request("multiple"), &surroundings((960.0, 16.0)));
        assert_eq!(layout.main.position, (770.0, 32.0));
        assert_eq!(layout.main.size, (380.0, 342.0));
        let browser = layout.browser.unwrap();
        assert_eq!(browser.position, (1150.0, 132.0));
        assert_eq!(browser.size, (620.0, 390.0));
        assert_eq!(layout.browser_side, "right");

        // Without room on the right it goes to the left.
        let layout = window_layout(&request("multiple"), &surroundings((1800.0, 16.0)));
        assert_eq!(layout.main.position.0, 1540.0);
        assert_eq!(layout.browser.unwrap().position.0, 920.0);
        assert_eq!(layout.browser_side, "left");
    }

    #[test]
    fn number_of_files_does_not_change_a_single_window() {
        let mut request = request("single");
        let before = window_layout(&request, &surroundings((960.0, 16.0)));
        assert_eq!(before.main.size, (900.0, 360.0));
        assert_eq!(before.browser, None);
        request.browser_items = 5000;
        assert_eq!(
            window_layout(&request, &surroundings((960.0, 16.0))),
            before
        );
    }

    #[test]
    fn window_stays_where_the_person_moved_it() {
        let mut moved = surroundings((960.0, 16.0));
        moved.kept_position = Some((50.0, 400.0));
        let position =
            |moved: &Surroundings| window_layout(&request("single"), moved).main.position;
        assert_eq!(position(&moved), (50.0, 400.0));
        // Only as far as the screen allows.
        moved.kept_position = Some((1500.0, 2000.0));
        assert_eq!(position(&moved), (1020.0, 720.0));
    }

    #[test]
    fn window_is_never_larger_than_the_screen() {
        let mut request = request("single");
        request.remote_count = 200;
        let mut framed = surroundings((960.0, 16.0));
        framed.main_frame = (10.0, 30.0);
        let main = window_layout(&request, &framed).main;
        assert_eq!(main.position.1, 32.0);
        assert_eq!(main.size, (900.0, 1018.0));
        assert_eq!(main.largest, (1910.0, 1018.0));
        assert_eq!(main.smallest, (360.0, 1018.0));
    }
}
