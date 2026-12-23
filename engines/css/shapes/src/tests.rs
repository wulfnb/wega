//! Unit tests; `wega-engine`'s `native_values_serialize_as_stylo_does` checks the same
//! values against Stylo itself.
use super::*;

fn ok(f: fn(&str) -> Specified, value: &str, expected: &str) {
    assert_eq!(
        f(value),
        Specified::Parsed(Some(expected.to_owned())),
        "{value:?}"
    );
}

fn bad(f: fn(&str) -> Specified, value: &str) {
    assert_eq!(f(value), Specified::Parsed(None), "{value:?}");
}

fn unported(f: fn(&str) -> Specified, value: &str) {
    assert_eq!(f(value), Specified::Unported, "{value:?}");
}

#[test]
fn clip_path_keywords_urls_and_boxes() {
    ok(clip_path, "NONE", "none");
    ok(clip_path, "url(#a)", "url(\"#a\")");
    ok(clip_path, "url('a b.svg#c')", "url(\"a b.svg#c\")");
    ok(clip_path, "Margin-Box", "margin-box");
    ok(clip_path, "border-box", "border-box");
    ok(clip_path, "view-box", "view-box");
    bad(clip_path, "none none");
    bad(clip_path, "border-box padding-box");
    bad(clip_path, "url(#a) border-box");
    bad(clip_path, "auto");
    bad(clip_path, "");
}

#[test]
fn clip_path_inset() {
    ok(clip_path, "inset(10px)", "inset(10px)");
    ok(clip_path, "inset(10px 10px 10px 10px)", "inset(10px)");
    ok(clip_path, "inset(1px 2px 1px 2px)", "inset(1px 2px)");
    ok(clip_path, "inset(1px 2px 3px 2px)", "inset(1px 2px 3px)");
    ok(
        clip_path,
        "inset(1px 2px 3px 4px)",
        "inset(1px 2px 3px 4px)",
    );
    ok(clip_path, "inset(0 -5%)", "inset(0px -5%)");
    ok(clip_path, "inset(1px round 0)", "inset(1px)");
    ok(clip_path, "inset(1px round 0px 0%)", "inset(1px)");
    ok(clip_path, "inset(1px round 5px)", "inset(1px round 5px)");
    ok(
        clip_path,
        "inset(1px round 1px 2px / 1px 2px)",
        "inset(1px round 1px 2px)",
    );
    ok(
        clip_path,
        "inset(1px round 1px / 2px)",
        "inset(1px round 1px / 2px)",
    );
    ok(
        clip_path,
        "inset(1px) content-box",
        "inset(1px) content-box",
    );
    ok(clip_path, "border-box inset(1px)", "inset(1px)");
    ok(clip_path, "fill-box inset(1px)", "inset(1px) fill-box");
    ok(clip_path, "inset(calc(1px + 1px))", "inset(calc(2px))");
    bad(clip_path, "inset()");
    bad(clip_path, "inset(1px 2px 3px 4px 5px)");
    bad(clip_path, "inset(1px round)");
    bad(clip_path, "inset(1px round -1px)");
    bad(clip_path, "inset(1px, 2px)");
    bad(clip_path, "inset(1)");
}

#[test]
fn clip_path_rect_and_xywh() {
    ok(
        clip_path,
        "rect(1px auto 3px AUTO)",
        "rect(1px auto 3px auto)",
    );
    ok(
        clip_path,
        "rect(1px 1px 1px 1px round 2px)",
        "rect(1px 1px 1px 1px round 2px)",
    );
    ok(clip_path, "xywh(1px -2px 3% 4px)", "xywh(1px -2px 3% 4px)");
    ok(
        clip_path,
        "xywh(0 0 1px 1px round 1px 2px 3px 4px)",
        "xywh(0px 0px 1px 1px round 1px 2px 3px 4px)",
    );
    bad(clip_path, "rect(1px 2px 3px)");
    bad(clip_path, "xywh(1px 2px -3px 4px)");
}

#[test]
fn clip_path_circle_and_ellipse() {
    ok(clip_path, "circle()", "circle()");
    ok(clip_path, "circle(closest-side)", "circle()");
    ok(
        clip_path,
        "circle(farthest-corner)",
        "circle(farthest-corner)",
    );
    ok(
        clip_path,
        "circle(10px at center)",
        "circle(10px at center center)",
    );
    ok(clip_path, "circle(at 10% 20%)", "circle(at 10% 20%)");
    ok(
        clip_path,
        "circle(at right 5px bottom 10px)",
        "circle(at right 5px bottom 10px)",
    );
    ok(clip_path, "circle(at left 5px)", "circle(at left 5px)");
    bad(clip_path, "circle(at left 5px 10px)");
    ok(clip_path, "circle(at top)", "circle(at center top)");
    ok(clip_path, "ellipse()", "ellipse()");
    ok(clip_path, "ellipse(closest-side closest-side)", "ellipse()");
    ok(
        clip_path,
        "ellipse(1px farthest-side)",
        "ellipse(1px farthest-side)",
    );
    ok(clip_path, "ellipse(at 1px 2px)", "ellipse(at 1px 2px)");
    bad(clip_path, "circle(-1px)");
    bad(clip_path, "circle(1px 2px)");
    bad(clip_path, "ellipse(1px)");
    bad(clip_path, "ellipse(closest-corner 1px)");
    bad(clip_path, "circle(at left 10px top)");
    bad(clip_path, "circle(at)");
}

#[test]
fn clip_path_polygon_and_path() {
    ok(clip_path, "polygon(1px 2px)", "polygon(1px 2px)");
    ok(
        clip_path,
        "polygon(nonzero, 1px 2px, 3% 4%)",
        "polygon(1px 2px, 3% 4%)",
    );
    ok(
        clip_path,
        "polygon(EVENODD, 1px 2px)",
        "polygon(evenodd, 1px 2px)",
    );
    ok(
        clip_path,
        "path('M 0 0 L 10 10 z')",
        "path(\"M 0 0 L 10 10 Z\")",
    );
    ok(
        clip_path,
        "path(evenodd, \"M0,0l1.5.5h2v3C1 2 3 4 5 6s1 2 3 4Q1 2 3 4t5 6a1 2 3 0 1 4 5\")",
        "path(evenodd, \"M 0 0 l 1.5 0.5 h 2 v 3 C 1 2 3 4 5 6 s 1 2 3 4 Q 1 2 3 4 t 5 6 a 1 2 3 0 1 4 5\")",
    );
    ok(
        clip_path,
        "path('M 1 2 3 4 m 5 6 7 8')",
        "path(\"M 1 2 L 3 4 m 5 6 l 7 8\")",
    );
    ok(clip_path, "path('M 1e2 -.5E-1')", "path(\"M 100 -0.05\")");
    bad(clip_path, "polygon()");
    bad(clip_path, "polygon(evenodd 1px 2px)");
    bad(clip_path, "polygon(1px)");
    bad(clip_path, "path('')");
    bad(clip_path, "path('L 0 0')");
    bad(clip_path, "path('M 0 0 X')");
    bad(clip_path, "path('M 0 0 L 1')");
    bad(clip_path, "path('M 0 0 A 1 1 0 2 0 1 1')");
}

#[test]
fn clip_path_shape() {
    ok(
        clip_path,
        "shape(from 0 0, line to 10px 10px)",
        "shape(from 0px 0px, line to 10px 10px)",
    );
    ok(
        clip_path,
        "shape(evenodd from left top, hline by 5px, vline to bottom, close)",
        "shape(evenodd from left top, hline by 5px, vline to bottom, close)",
    );
    ok(
        clip_path,
        "shape(from 0 0, curve to 1px 2px with 3px 4px from origin / 5px 6px from end)",
        "shape(from 0px 0px, curve to 1px 2px with 3px 4px / 5px 6px from end)",
    );
    ok(
        clip_path,
        "shape(from 0 0, curve by 1px 2px with 3px 4px from start, smooth by 1px 1px)",
        "shape(from 0px 0px, curve by 1px 2px with 3px 4px, smooth by 1px 1px)",
    );
    ok(
        clip_path,
        "shape(from 0 0, smooth to right bottom with left top)",
        "shape(from 0px 0px, smooth to right bottom with left top)",
    );
    ok(
        clip_path,
        "shape(from 0 0, arc to 1px 1px of 5px large rotate 0deg cw)",
        "shape(from 0px 0px, arc to 1px 1px of 5px cw large)",
    );
    ok(
        clip_path,
        "shape(from 0 0, arc by 1px 1px of 5px 6px ccw small rotate 10deg)",
        "shape(from 0px 0px, arc by 1px 1px of 5px 6px rotate 10deg)",
    );
    bad(clip_path, "shape(from 0 0)");
    bad(clip_path, "shape(from 0 0, hline to top)");
    bad(clip_path, "shape(from 0 0, vline to left)");
    bad(clip_path, "shape(from 0 0, arc to 1px 1px of 5px cw cw)");
    bad(clip_path, "shape(from 0 0, curve by 1px 1px with left top)");
    bad(clip_path, "shape(0 0, line to 1px 1px)");
}

#[test]
fn offset_path() {
    use super::offset_path as f;
    ok(f, "none", "none");
    ok(f, "ray(45deg)", "ray(45deg)");
    ok(f, "ray(closest-side 45deg)", "ray(45deg)");
    ok(
        f,
        "ray(contain sides at left top 1turn)",
        "ray(1turn sides contain at left top)",
    );
    ok(f, "ray(10deg) border-box", "ray(10deg)");
    ok(f, "content-box ray(10deg)", "ray(10deg) content-box");
    ok(f, "border-box", "border-box");
    ok(f, "path('M 0 0 H 10')", "path(\"M 0 0 H 10\")");
    ok(f, "polygon(1px 2px)", "polygon(1px 2px)");
    ok(f, "circle(5px)", "circle(5px)");
    bad(f, "ray()");
    bad(f, "ray(farthest-side)");
    bad(f, "ray(0)");
    bad(f, "ray(1deg 2deg)");
    bad(f, "margin-box");
    bad(f, "url(#a)");
    bad(f, "polygon(evenodd, 1px 2px)");
    bad(f, "path(evenodd, 'M 0 0')");
}

#[test]
fn d_property() {
    ok(d, "none", "none");
    ok(d, "path('')", "path(\"\")");
    ok(d, "PATH('M0 0L1 1')", "path(\"M 0 0 L 1 1\")");
    bad(d, "path('M 0')");
    bad(d, "'M 0 0'");
    bad(d, "path(evenodd, 'M 0 0')");
}

#[test]
fn unported_parts_fall_back() {
    unported(clip_path, "inset(var(--x))");
    unported(clip_path, "inset(10cqw)");
    unported(clip_path, "inset(-0)");
}
