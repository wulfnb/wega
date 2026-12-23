//! Shadows, `filter` and `background-clip: text`, checked on painted pixels.
use std::sync::Arc;
use wega_engine::{Engine, Limits, NetworkPolicy, Url, View};

const SIZE: u32 = 100;

fn page(body: &str) -> View {
    let mut view = Engine::new(
        Limits::default(),
        NetworkPolicy {
            offline: true,
            ..Default::default()
        },
        Arc::new(|| {}),
    )
    .unwrap()
    .create_view(Url::parse("about:blank").unwrap())
    .unwrap();
    view.set_html(&format!(
        "<!doctype html><style>body{{margin:0;background:white}}</style>{body}"
    ))
    .unwrap();
    view.poll();
    view
}

struct Pixels(Vec<u8>);

impl Pixels {
    fn paint(body: &str) -> Self {
        Self(page(body).paint(SIZE, SIZE, 1.0, 1.0, false).unwrap().rgba)
    }
    fn at(&self, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * SIZE + x) * 4) as usize;
        self.0[i..i + 3].try_into().unwrap()
    }
    fn count(&self, matches: impl Fn([u8; 3]) -> bool) -> usize {
        (0..SIZE * SIZE)
            .filter(|i| matches(self.at(i % SIZE, i / SIZE)))
            .count()
    }
}

const WHITE: [u8; 3] = [255, 255, 255];
const RED: [u8; 3] = [255, 0, 0];
const LIME: [u8; 3] = [0, 255, 0];
const BLUE: [u8; 3] = [0, 0, 255];
/// A 60px box at (20, 20).
const BOX: &str = "position:absolute;left:20px;top:20px;width:60px;height:60px;";

#[test]
fn inset_shadows_cover_the_padding_box_edges_only() {
    let p = Pixels::paint(&format!(
        "<div style='{BOX}background:lime;border:5px solid blue;box-sizing:border-box;box-shadow:inset 10px 0 red'></div>"
    ));
    assert_eq!(p.at(22, 50), BLUE, "the border is above the shadow");
    assert_eq!(p.at(30, 50), RED);
    assert_eq!(p.at(40, 50), LIME);
    assert_eq!(p.at(70, 50), LIME);
    assert_eq!(p.at(10, 50), WHITE);
    // A spread narrows the hole on every side.
    let p = Pixels::paint(&format!(
        "<div style='{BOX}background:lime;box-shadow:inset 0 0 0 8px red'></div>"
    ));
    assert_eq!((p.at(24, 50), p.at(50, 76)), (RED, RED));
    assert_eq!((p.at(50, 50), p.at(18, 50)), (LIME, WHITE));
}

#[test]
fn a_blurred_inset_shadow_fades_inwards_and_stays_inside() {
    let p = Pixels::paint(&format!(
        "<div style='{BOX}box-shadow:inset 0 0 20px black'></div>"
    ));
    let (edge, inner, center) = (p.at(21, 50)[0], p.at(28, 50)[0], p.at(50, 50)[0]);
    assert!(edge < inner && inner < center, "{edge} {inner} {center}");
    assert!((90..170).contains(&edge), "about half at the edge: {edge}");
    assert_eq!(p.at(18, 50), WHITE);
}

#[test]
fn every_shadow_layer_is_painted_with_the_first_on_top() {
    let p = Pixels::paint(&format!(
        "<div style='{BOX}color:blue;box-shadow:0 0 0 5px red,0 0 0 10px,inset 0 0 0 5px lime'></div>"
    ));
    assert_eq!(p.at(17, 50), RED);
    assert_eq!(p.at(12, 50), BLUE, "without a color a shadow uses `color`");
    assert_eq!(p.at(22, 50), LIME);
    assert_eq!(p.at(50, 50), WHITE);
}

#[test]
fn blur_spreads_a_box_and_color_filters_apply_in_order() {
    let p = Pixels::paint(&format!(
        "<div style='{BOX}background:black;filter:blur(5px)'></div>"
    ));
    assert!((90..170).contains(&p.at(20, 50)[0]), "{:?}", p.at(20, 50));
    assert!(p.at(14, 50)[0] < 250 && p.at(14, 50)[0] > 180);
    assert_eq!(p.at(50, 50), [0, 0, 0]);
    let p = Pixels::paint(&format!(
        "<div style='{BOX}background:magenta;filter:invert(1)'></div>"
    ));
    assert_eq!(p.at(50, 50), LIME);
    // The shadow follows the content, here a child that sticks out.
    let p = Pixels::paint(
        "<div style='width:20px;height:20px;filter:drop-shadow(0 40px 0 blue)'><div style='width:50px;height:20px;background:red'></div></div>",
    );
    assert_eq!((p.at(40, 10), p.at(40, 50)), (RED, BLUE));
}

#[test]
fn a_filter_makes_a_stacking_context() {
    let p = Pixels::paint(&format!(
        "<div style='filter:blur(0)'><div style='{BOX}z-index:5;background:red'></div></div><div style='{BOX}z-index:1;background:lime'></div>"
    ));
    assert_eq!(p.at(50, 50), LIME);
}

#[test]
fn an_inline_box_has_one_background_per_line() {
    let p = Pixels::paint(
        "<div style='font:20px/1 sans-serif;color:transparent'><span style='background-image:linear-gradient(90deg,red 50%,blue 50%)'>MM<b>MM</b></span></div>",
    );
    let row: Vec<_> = (0..SIZE).map(|x| p.at(x, 10)).collect();
    let changes = row
        .windows(2)
        .filter(|w| w[0] == BLUE && w[1] == RED)
        .count();
    assert!(row.contains(&RED) && row.contains(&BLUE));
    assert_eq!(changes, 0, "the gradient does not start again at `<b>`");
}

const TEXT: &str = "font:bold 60px sans-serif;line-height:1;width:100px;height:100px;";

/// Red and blue glyph pixels, on an otherwise white page.
#[track_caller]
fn gradient(p: &Pixels) {
    let red = |c: [u8; 3]| c[0] > 200 && c[2] < 60 && c[1] < 60;
    let blue = |c: [u8; 3]| c[2] > 200 && c[0] < 60 && c[1] < 60;
    assert!(p.count(red) > 100, "red: {}", p.count(red));
    assert!(p.count(blue) > 100, "blue: {}", p.count(blue));
    let white = p.count(|c| c == WHITE);
    assert!(white > 4000, "the box itself is not painted: {white}");
}

#[test]
fn gradient_text_shows_the_gradient_through_the_glyphs() {
    let image = "background-image:linear-gradient(90deg,red 45%,blue 45%)";
    for transparent in ["color:transparent", "-webkit-text-fill-color:transparent"] {
        for clip in ["background-clip:text", "-webkit-background-clip:text"] {
            gradient(&Pixels::paint(&format!(
                "<div style='{TEXT}{image};{clip};{transparent}'>MM</div>"
            )));
        }
    }
    // Text of descendants counts, in inline boxes and in nested blocks.
    gradient(&Pixels::paint(&format!(
        "<div style='{TEXT}'><span style='{image};background-clip:text;color:transparent'>M<b>M</b></span></div>"
    )));
    gradient(&Pixels::paint(&format!(
        "<div style='{TEXT}{image};background-clip:text;color:transparent'><p style='margin:0'>MM</p></div>"
    )));
}

#[test]
fn clipped_backgrounds_leave_the_page_below_and_other_text_alone() {
    let p = Pixels::paint(&format!(
        "<div style='background:lime;height:100px'><div style='{TEXT}background:red;background-clip:text;color:transparent'>M</div></div>"
    ));
    assert_eq!(p.at(95, 95), LIME);
    assert!(p.count(|c| c == RED) > 100);
    // The `background` shorthand resets the clip.
    let p = Pixels::paint(&format!(
        "<div style='{TEXT}background-clip:text;background:red;color:transparent'>M</div>"
    ));
    assert_eq!(p.count(|c| c == RED), (SIZE * SIZE) as usize);
}

#[test]
fn text_fill_color_is_inherited_and_defaults_to_color() {
    let p = Pixels::paint(&format!(
        "<div style='{TEXT}color:red;-webkit-text-fill-color:blue'><p style='margin:0'>M</p></div>"
    ));
    assert!(p.count(|c| c == BLUE) > 100);
    assert_eq!(p.count(|c| c == RED), 0);
    let p = Pixels::paint(&format!(
        "<div style='{TEXT}-webkit-text-fill-color:blue'><p style='margin:0;color:red;-webkit-text-fill-color:currentcolor'>M</p></div>"
    ));
    assert!(p.count(|c| c == RED) > 100);
}

#[test]
fn computed_values_are_resolved() {
    let mut view = page(
        "<div id=a style='font-size:10px;color:red;box-shadow:1em 0,inset 0 1px 2px 3px blue;filter:blur(1em) drop-shadow(1px 2px 3px)'></div>",
    );
    view.paint(SIZE, SIZE, 1.0, 1.0, false).unwrap();
    let mut value = |name: &str| {
        view.evaluate_json(&format!(
            "getComputedStyle(document.getElementById('a')).getPropertyValue('{name}')"
        ))
        .unwrap()
    };
    assert_eq!(
        value("box-shadow"),
        "\"rgb(255, 0, 0) 10px 0px 0px 0px, rgb(0, 0, 255) 0px 1px 2px 3px inset\""
    );
    assert_eq!(
        value("filter"),
        "\"blur(10px) drop-shadow(rgb(255, 0, 0) 1px 2px 3px)\""
    );
}
