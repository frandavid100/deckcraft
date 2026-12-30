//! Pies and doughnuts: slices, pulled out or tilted as the file asks, and their labels.

use deckcraft_color::{ColorTransform, Rgba};
use deckcraft_model::chart::{Chart, ChartType, Series};
use deckcraft_model::resolve::Ctx;
use deckcraft_model::style::Fill;
use kurbo::{Affine, BezPath, Point, Rect, Shape as _, Size, Vec2};
use vello_cpu::RenderContext;

use crate::chart::{Paint, fill_shape, pie_slice_paint};
use crate::chart_text::{PointLabel, Style, centred, measure, point_label};
use crate::color;

/// Where a pie goes: its room, whether the file fixes it, and the whole chart.
pub(crate) struct Room {
    pub(crate) area: Rect,
    pub(crate) fixed: bool,
    pub(crate) frame: Size,
}

/// The ellipse the slices are cut from.
#[derive(Clone, Copy)]
struct Disc {
    centre: Point,
    radius: f64,
    /// How much a tilted pie is flattened (1: seen from above).
    flat: f64,
    /// Height of its rim.
    rim: f64,
}

impl Disc {
    /// Direction `a` at `k` radii from the centre.
    fn at(&self, a: f64, k: f64) -> Point {
        self.centre + self.arm(a, k)
    }
    fn arm(&self, a: f64, k: f64) -> Vec2 {
        Vec2::new(a.cos() * k * self.radius, a.sin() * k * self.radius * self.flat)
    }
}

struct Slice {
    index: usize,
    start: f64,
    sweep: f64,
    /// How far it is pulled out, in radii.
    out: f64,
    paint: Paint,
    /// The one colour its sides are shaded from; `None` for a slice without a fill.
    color: Option<Rgba>,
}

impl Slice {
    fn mid(&self) -> f64 {
        self.start + self.sweep / 2.0
    }
}

/// The slices of series `s`; `None` when it has nothing to show.
fn slices(rctx: &Ctx, c: &Chart, (si, s): (usize, &Series)) -> Option<(Vec<Slice>, f64)> {
    let total: f64 = s.values.iter().map(|v| v.unwrap_or(0.0).max(0.0)).sum();
    if total <= 0.0 || !total.is_finite() {
        return None;
    }
    let look = c.look();
    let own = look.and_then(|l| l.series.get(si));
    let mut start = look.map_or(0.0, |l| l.first_slice).to_radians() - std::f64::consts::FRAC_PI_2;
    let mut out = vec![];
    for (index, v) in s.values.iter().enumerate() {
        let sweep = v.unwrap_or(0.0).max(0.0) / total * std::f64::consts::TAU;
        let paint = pie_slice_paint(rctx, c, Some(s), index);
        out.push(Slice { index, start, sweep, out: own.map_or(0.0, |l| l.exploded(index)), color: paint.one_color(), paint });
        start += sweep;
    }
    Some((out, total))
}

pub(crate) fn draw(ctx: &mut RenderContext, rctx: &Ctx, c: &Chart, m: Affine, room: &Room, text: Style<'_>) {
    let doughnut = c.kind == ChartType::Doughnut;
    // A pie shows one series; a doughnut gives each a ring, the first one innermost.
    let rings = if doughnut { c.series.len().clamp(1, 100) } else { 1 };
    let hole = if doughnut { c.hole_size.clamp(0.1, 0.9) } else { 0.0 };
    let view = c.look().and_then(|l| l.view.as_ref()).filter(|_| !doughnut);
    let flat = view.map_or(1.0, |v| v.rot_x.clamp(5.0, 90.0).to_radians().sin());
    let all: Vec<(usize, &Series, Vec<Slice>, f64)> =
        c.series.iter().enumerate().take(rings).filter_map(|(i, s)| slices(rctx, c, (i, s)).map(|(v, t)| (i, s, v, t))).collect();
    if all.is_empty() {
        return;
    }
    let pulled = all.iter().flat_map(|r| &r.2).map(|s| s.out).fold(0.0, f64::max);
    let said: Vec<(&Slice, (f64, f64), PointLabel)> = all
        .iter()
        .enumerate()
        .flat_map(|(k, (si, s, list, total))| {
            let ring = ring_of(hole, rings, k);
            list.iter().filter_map(move |sl| point_label(c, (*si, s), sl.index, *total).map(|l| (sl, ring, l)))
        })
        .collect();
    let labels: Vec<Label> = said.iter().map(|(sl, ring, l)| Label::new(rctx, c, room, text, (sl, *ring, l, doughnut))).collect();
    let disc = fit(room, (flat, view.is_some(), pulled), &labels);
    for (k, (_, s, list, _)) in all.iter().enumerate() {
        if disc.rim > 0.0 {
            draw_walls(ctx, m, disc, list);
        }
        draw_faces(ctx, rctx, m, disc, (c, s, list), ring_of(hole, rings, k));
    }
    let mut taken: Vec<Rect> = vec![];
    for l in &labels {
        let r = l.at(disc, room, &taken);
        l.draw(ctx, rctx, m, disc, r, text.col);
        taken.push(r);
    }
}

/// Inner and outer radius of ring `k`, in radii.
fn ring_of(hole: f64, rings: usize, k: usize) -> (f64, f64) {
    let wide = (1.0 - hole) / rings as f64;
    (hole + wide * k as f64, hole + wide * (k + 1) as f64)
}

/// The largest disc that leaves room for the slices pulled out and the labels outside.
fn fit(room: &Room, (flat, solid, pulled): (f64, bool, f64), labels: &[Label<'_>]) -> Disc {
    let area = room.area;
    // The rim of a tilted pie: a quarter of its radius, less the more it is seen from above.
    let rim = if solid { 0.25 * (1.0 - flat * flat).max(0.0).sqrt() } else { 0.0 };
    let reach = 1.0 + pulled;
    let full = (area.width() / 2.0 / reach).min(area.height() / (2.0 * flat * reach + rim)).max(0.0);
    let disc = |k: f64| {
        let radius = full * k;
        let rim = radius * rim;
        Disc { centre: Point::new(area.center().x, area.center().y - rim / 2.0), radius, flat, rim }
    };
    if room.fixed {
        return disc(1.0);
    }
    let inside = area.inflate(0.5, 0.5);
    let fits = |d: Disc| labels.iter().filter(|l| l.outside(d)).all(|l| inside.union(l.place(d)).area() <= inside.area() + 1.0);
    let mut k = 0.95;
    while k > 0.4 && !fits(disc(k)) {
        k -= 0.05;
    }
    disc(k)
}

/// The sides of the slices of a tilted pie that face the viewer, from the back to the front. They
/// hang from the edges of the faces, which are drawn over them.
fn draw_walls(ctx: &mut RenderContext, m: Affine, disc: Disc, list: &[Slice]) {
    use std::f64::consts::{PI, TAU};
    let down = Vec2::new(0.0, disc.rim);
    let mut walls: Vec<(f64, BezPath, Rgba)> = vec![];
    for s in list.iter().filter(|s| s.sweep > 0.0) {
        let Some(color) = s.color else { continue };
        let shift = disc.arm(s.mid(), s.out);
        let end = s.start + s.sweep;
        let centre = disc.centre + shift;
        let mut wall = |edge: &[Point], col: Rgba| {
            let depth = edge.iter().map(|p| p.y).fold(f64::MIN, f64::max);
            let low: Vec<Point> = edge.iter().rev().map(|p| *p + down).collect();
            let mut p = crate::chart::polyline(&[edge, &low].concat());
            p.close_path();
            walls.push((depth, p, col));
        };
        // Its cut sides, darker than the rim.
        let cut = deckcraft_color::apply(color, &[ColorTransform::Shade(50000)]);
        for a in [s.start, end] {
            wall(&[centre, disc.at(a, 1.0) + shift], cut);
        }
        // The part of its edge on the near half of the ellipse, which it may cross twice.
        let rim = deckcraft_color::apply(color, &[ColorTransform::Shade(65000)]);
        for turn in -1..=1 {
            let near = f64::from(turn) * TAU;
            let (a, b) = (s.start.rem_euclid(TAU).max(near), (s.start.rem_euclid(TAU) + s.sweep).min(near + PI));
            if b > a {
                let steps = ((b - a) / 0.05).ceil().clamp(1.0, 100.0);
                let edge: Vec<Point> = (0..=steps as usize).map(|k| disc.at(a + (b - a) * k as f64 / steps, 1.0) + shift).collect();
                wall(&edge, rim);
            }
        }
    }
    walls.sort_by(|a, b| a.0.total_cmp(&b.0));
    ctx.set_transform(m);
    for (_, p, col) in walls {
        ctx.set_paint(color(col, 1.0));
        ctx.fill_path(&p);
    }
}

fn face(disc: Disc, s: &Slice, (inner, outer): (f64, f64)) -> BezPath {
    let shift = disc.arm(s.mid(), s.out);
    let radii = |k: f64| (disc.radius * k, disc.radius * k * disc.flat);
    let mut p = BezPath::new();
    p.move_to(disc.at(s.start, outer) + shift);
    p.extend(kurbo::Arc::new(disc.centre + shift, radii(outer), s.start, s.sweep, 0.0).append_iter(0.1));
    if inner > 0.0 {
        p.line_to(disc.at(s.start + s.sweep, inner) + shift);
        p.extend(kurbo::Arc::new(disc.centre + shift, radii(inner), s.start + s.sweep, -s.sweep, 0.0).append_iter(0.1));
    } else {
        p.line_to(disc.centre + shift);
    }
    p.close_path();
    p
}

fn draw_faces(ctx: &mut RenderContext, rctx: &Ctx, m: Affine, disc: Disc, (c, s, list): (&Chart, &Series, &[Slice]), ring: (f64, f64)) {
    // The border the file gives its slices; a new chart's are white, as PowerPoint makes them.
    let border = match s.line.as_ref().and_then(|l| l.fill.as_ref().map(|f| (f, l.width))) {
        Some((Fill::Solid { color: cc }, w)) => Some((rctx.color(cc, None), w.unwrap_or(0.75).clamp(0.0, 20.0))),
        Some(_) => None,
        None if c.look().is_some() => None,
        None => Some((Rgba::WHITE, 1.0)),
    };
    ctx.set_transform(m);
    for sl in list.iter().filter(|s| s.sweep > 0.0) {
        let p = face(disc, sl, ring);
        fill_shape(ctx, rctx, &sl.paint, &p, 1.0, m);
        if let Some((col, w)) = border.filter(|b| b.1 > 0.0) {
            ctx.set_paint(color(col, 1.0));
            ctx.set_stroke(kurbo::Stroke::new(w));
            ctx.stroke_path(&p);
        }
    }
}

struct Label<'a> {
    label: &'a PointLabel,
    style: Style<'a>,
    size: Size,
    width: f64,
    mid: f64,
    sweep: f64,
    out: f64,
    ring: (f64, f64),
    leader: bool,
    doughnut: bool,
}

impl<'a> Label<'a> {
    fn new(
        rctx: &Ctx,
        c: &Chart,
        room: &Room,
        text: Style<'a>,
        (sl, ring, label, doughnut): (&Slice, (f64, f64), &'a PointLabel, bool),
    ) -> Label<'a> {
        // On the slices of a new chart: white, unless the chart's text was given a colour.
        let plain = if c.look().is_none() && c.text_color.is_none() { Style { col: Rgba::WHITE, ..text } } else { text };
        let style = plain.with(rctx, &label.look.text);
        let width = (room.frame.width * 0.2).max(style.size * 4.0);
        let size = measure(rctx, &label.text, style, width);
        let leader = c.look().and_then(|l| l.series.first()).is_some_and(|s| s.leader_lines);
        Label { size, style, width, mid: sl.mid(), sweep: sl.sweep, out: sl.out, ring, leader, doughnut, label }
    }

    /// How far the label's box reaches from its centre towards the pie's.
    fn reach(&self, d: Disc) -> f64 {
        let (x, y) = (self.mid.cos().abs(), self.mid.sin().abs());
        (x * self.size.width / 2.0 + y * self.size.height / 2.0) / (d.radius * (x * x + (y * d.flat).powi(2)).sqrt()).max(1e-6)
    }

    fn boxed(&self, at: Point) -> Rect {
        Rect::from_center_size(at, self.size)
    }

    /// Does the label, against the rim, stay within its slice?
    fn holds(&self, d: Disc) -> bool {
        let r = self.boxed(d.at(self.mid, self.ring.1 - self.reach(d) - 0.04));
        [(r.x0, r.y0), (r.x1, r.y0), (r.x0, r.y1), (r.x1, r.y1)].iter().all(|(x, y)| {
            let v = Vec2::new((x - d.centre.x) / d.radius, (y - d.centre.y) / (d.radius * d.flat));
            let turn = (v.atan2() - self.mid + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
            v.hypot() <= self.ring.1 && v.hypot() >= self.ring.0 && turn.abs() <= self.sweep / 2.0
        })
    }

    fn outside(&self, d: Disc) -> bool {
        if self.doughnut {
            return false;
        }
        match self.label.look.position.as_deref() {
            Some("outEnd") => true,
            Some("ctr" | "inEnd" | "inBase") => false,
            // A new chart's labels are on its slices.
            None if self.label.plain => false,
            // The best fit: inside when there is room. One moved by hand starts from outside.
            _ => self.label.look.moved.is_some() || !self.holds(d),
        }
    }

    fn place(&self, d: Disc) -> Rect {
        let k = if self.outside(d) {
            self.ring.1 + self.reach(d) + 0.05
        } else if self.doughnut || self.label.look.position.as_deref() == Some("ctr") {
            (self.ring.0 + self.ring.1) / 2.0
        } else if self.label.look.position.is_none() && !self.holds(d) {
            0.65
        } else {
            (self.ring.1 - self.reach(d) - 0.04).max(0.0)
        };
        let mut at = d.at(self.mid, k + self.out);
        if self.outside(d) && self.mid.sin() > 0.0 {
            at.y += d.rim;
        }
        self.boxed(at)
    }

    /// Where the label ends up: where it was moved to, clear of the ones already `taken` and
    /// whole on the chart.
    fn at(&self, d: Disc, room: &Room, taken: &[Rect]) -> Rect {
        let mut r = self.place(d);
        if let Some((x, y)) = self.label.look.moved {
            r = r + Vec2::new(x * room.frame.width, y * room.frame.height);
        } else if self.outside(d) {
            // Thin slices next to each other: on round the pie, sideways.
            let way = if self.mid.sin() < 0.0 { 1.0 } else { -1.0 };
            for t in taken {
                let over = r.intersect(*t);
                if over.width() > 1.0 && over.height() > 1.0 {
                    r = r + Vec2::new(if way > 0.0 { t.x1 - r.x0 + 2.0 } else { t.x0 - r.x1 - 2.0 }, 0.0);
                }
            }
        }
        let into = |lo: f64, hi: f64, max: f64| if hi > max { max - hi } else { 0.0 }.max(-lo);
        r + Vec2::new(into(r.x0, r.x1, room.frame.width), into(r.y0, r.y1, room.frame.height))
    }

    fn draw(&self, ctx: &mut RenderContext, rctx: &Ctx, m: Affine, d: Disc, r: Rect, line: Rgba) {
        let mut rim = d.at(self.mid, self.ring.1 + self.out);
        if self.mid.sin() > 0.0 {
            rim.y += d.rim / 2.0;
        }
        let near = Point::new(rim.x.clamp(r.x0, r.x1), rim.y.clamp(r.y0, r.y1));
        // One moved onto the pie needs no line to it.
        let v = near - d.centre;
        let off = Vec2::new(v.x / d.radius, v.y / (d.radius * d.flat)).hypot() > self.ring.1;
        if self.leader && off && self.label.look.moved.is_some() && self.outside(d) && near.distance(rim) > self.style.size {
            ctx.set_transform(m);
            ctx.set_paint(color(line, 1.0));
            ctx.set_stroke(kurbo::Stroke::new(0.75));
            ctx.stroke_path(&kurbo::Line::new(rim, near).to_path(0.1));
        }
        centred(ctx, rctx, m, &self.label.text, self.style, (r.center(), self.width, 0.0));
    }
}
