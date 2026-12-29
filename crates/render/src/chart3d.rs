//! The depth of 3-D bar charts: solid bars and the walls behind them, seen square-on with their
//! depth running up and to the right, the way PowerPoint draws right-angle axes.

use deckcraft_color::{ColorTransform, Rgba};
use deckcraft_model::chart::Chart;
use deckcraft_model::chart_look::View3D;
use kurbo::{Affine, BezPath, Ellipse, Point, Rect, Shape as _, Vec2};
use vello_cpu::RenderContext;

use crate::color;

/// The view of a chart whose bars are solid.
pub(crate) fn view(c: &Chart) -> Option<&View3D> {
    c.look()?.view.as_ref().filter(|_| c.kind.is_bar_like())
}

/// Where a point goes when it moves back by `depth`.
pub(crate) fn back(v: &View3D, depth: f64) -> Vec2 {
    let part = |deg: f64| if deg.is_finite() { deg.to_radians().sin().abs() } else { 0.0 };
    Vec2::new(depth * part(v.rot_y).clamp(0.1, 0.6), -depth * part(v.rot_x).clamp(0.1, 0.6))
}

/// How deep the floor is: one bar and the gap around it, in a plot of `size`.
pub(crate) fn floor(c: &Chart, v: &View3D, band: f64, size: (f64, f64)) -> Vec2 {
    let bars = if c.kind.stacked() { 1.0 } else { c.series.len().max(1) as f64 };
    let bar = band / (bars + c.gap_width.clamp(0.0, 5.0));
    let d = back(v, bar * 2.5);
    // Never so deep that the plot gets lost.
    let k = (size.0 * 0.12 / d.x.abs().max(1e-6)).min(size.1 * 0.12 / d.y.abs().max(1e-6)).min(1.0);
    d * k
}

pub(crate) struct Solid {
    /// The front face.
    pub(crate) face: Rect,
    pub(crate) color: Rgba,
    pub(crate) horiz: bool,
}

fn polygon(points: &[Point]) -> BezPath {
    let mut p = crate::chart::polyline(points);
    p.close_path();
    p
}

/// Draw the bars, the ones behind first.
pub(crate) fn draw(ctx: &mut RenderContext, m: Affine, shape: &str, depth: Vec2, mut bars: Vec<Solid>) {
    // The top and right faces of a bar are covered by the bars above it and to its right.
    bars.sort_by(|a, b| b.face.y1.total_cmp(&a.face.y1).then(a.face.x0.total_cmp(&b.face.x0)));
    if bars.iter().any(|b| !b.horiz) {
        bars.sort_by(|a, b| a.face.x0.total_cmp(&b.face.x0).then(b.face.y1.total_cmp(&a.face.y1)));
    }
    ctx.set_transform(m);
    for b in &bars {
        let light = deckcraft_color::apply(b.color, &[ColorTransform::Tint(80000)]);
        let dark = deckcraft_color::apply(b.color, &[ColorTransform::Shade(70000)]);
        let mut fill = |p: &BezPath, c: Rgba| {
            ctx.set_paint(color(c, 1.0));
            ctx.fill_path(p);
        };
        let r = b.face;
        match shape {
            "cylinder" => cylinder(&mut fill, r, depth, (b, light, dark)),
            "cone" | "coneToMax" | "pyramid" | "pyramidToMax" => spike(&mut fill, r, depth, (b, dark)),
            _ => {
                let (a, c, d) = (Point::new(r.x0, r.y0), Point::new(r.x1, r.y0), Point::new(r.x1, r.y1));
                fill(&polygon(&[a, a + depth, c + depth, c]), light);
                fill(&polygon(&[c, c + depth, d + depth, d]), dark);
                fill(&r.to_path(0.1), b.color);
            }
        }
    }
}

fn cylinder(fill: &mut impl FnMut(&BezPath, Rgba), r: Rect, depth: Vec2, (b, light, dark): (&Solid, Rgba, Rgba)) {
    // In the middle of its depth, with an end as round as the view lets it be.
    let r = r + depth / 2.0;
    let round = |at: Point| {
        let radii = if b.horiz { Vec2::new(depth.x.abs() / 2.0, r.height() / 2.0) } else { Vec2::new(r.width() / 2.0, depth.y.abs() / 2.0) };
        Ellipse::new(at, radii, 0.0).to_path(0.1)
    };
    let c = r.center();
    let (near, far) = if b.horiz { (Point::new(r.x0, c.y), Point::new(r.x1, c.y)) } else { (Point::new(c.x, r.y1), Point::new(c.x, r.y0)) };
    fill(&round(near), b.color);
    fill(&r.to_path(0.1), b.color);
    // The side away from the light.
    let shade = if b.horiz { Rect::new(r.x0, r.y1 - r.height() * 0.25, r.x1, r.y1) } else { Rect::new(r.x1 - r.width() * 0.25, r.y0, r.x1, r.y1) };
    let mid = deckcraft_color::apply(dark, &[ColorTransform::Tint(85000)]);
    fill(&shade.to_path(0.1), mid);
    fill(&round(far), light);
}

fn spike(fill: &mut impl FnMut(&BezPath, Rgba), r: Rect, depth: Vec2, (b, dark): (&Solid, Rgba)) {
    let c = r.center() + depth / 2.0;
    let (tip, p, q) = if b.horiz {
        (Point::new(r.x1, c.y), Point::new(r.x0, r.y0), Point::new(r.x0, r.y1))
    } else {
        (Point::new(c.x, r.y0 + depth.y / 2.0), Point::new(r.x0, r.y1), Point::new(r.x1, r.y1))
    };
    if !b.horiz {
        fill(&polygon(&[tip, q, q + depth]), dark);
    }
    fill(&polygon(&[tip, p, q]), b.color);
}

/// A gridline that starts on the axis and runs along the side wall and the back one.
pub(crate) fn gridline(from: Point, to: Point, floor: Vec2) -> BezPath {
    crate::chart::polyline(&[from, from + floor, to + floor])
}
