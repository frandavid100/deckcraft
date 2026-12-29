//! Charts are drawn the way their file says: its own colours, places, depth, order and marks.

use super::{Fill, Image, RenderOpts, Rgba, render_slide};
use deckcraft_model::chart::{Chart, ChartType, Series};
use deckcraft_model::chart_look::{ChartLook, LabelLook, Placed, SeriesLook, TextLook, View3D, Word};
use deckcraft_model::style::{ColorRef, Dash, Line};
use deckcraft_model::{Presentation, Shape, ShapeId, ShapeKind, Xfrm};

const RED: Rgba = Rgba::rgb(255, 0, 0);
const BLUE: Rgba = Rgba::rgb(0, 0, 255);

fn solid(c: Rgba) -> Fill {
    Fill::solid(ColorRef::rgb(c))
}

/// A chart of one red and one blue series, without title, legend, axes or gridlines.
fn chart(kind: ChartType, values: [&[f64]; 2], look: ChartLook) -> Chart {
    let series = |v: &[f64], c: Rgba| Series {
        name: "s".into(),
        values: v.iter().copied().map(Some).collect(),
        fill: Some(solid(c)),
        line: Some(Line::solid(ColorRef::rgb(c), 3.0)),
        ..Default::default()
    };
    Chart {
        kind,
        title: None,
        legend: None,
        gridlines: false,
        categories: vec![String::new(); values[0].len()],
        series: values.iter().zip([RED, BLUE]).filter(|(v, _)| !v.is_empty()).map(|(v, c)| series(v, c)).collect(),
        raw: Some(String::new()),
        drawn_as: Some(Box::new(look)),
        ..Default::default()
    }
}

fn frame(c: Chart, w: f64, h: f64) -> Shape {
    Shape { id: ShapeId(700), xfrm: Some(Xfrm::new(0.0, 0.0, w, h)), kind: ShapeKind::Chart(Box::new(c)), ..Default::default() }
}

fn render(s: Shape) -> Image {
    let mut p = Presentation::default();
    std::sync::Arc::make_mut(&mut p.slides[0]).shapes = vec![s];
    render_slide(&p, 0, &RenderOpts { scale: 1.0, ..Default::default() })
}

fn draw(c: Chart) -> Image {
    render(frame(c, 400.0, 300.0))
}

/// The pixels of a colour, near enough.
fn of(img: &Image, c: Rgba) -> Vec<(f64, f64)> {
    let near = |p: [u8; 4]| p[0].abs_diff(c.r) < 40 && p[1].abs_diff(c.g) < 40 && p[2].abs_diff(c.b) < 40;
    (0..400u32)
        .flat_map(|x| (0..300u32).map(move |y| (x, y)))
        .filter(|(x, y)| near(img.pixel(*x, *y)))
        .map(|(x, y)| (f64::from(x), f64::from(y)))
        .collect()
}

fn middle(p: &[(f64, f64)]) -> (f64, f64) {
    assert!(!p.is_empty(), "nothing of that colour");
    let n = p.len() as f64;
    (p.iter().map(|p| p.0).sum::<f64>() / n, p.iter().map(|p| p.1).sum::<f64>() / n)
}

const HALF: Placed = Placed { x: Some(0.5), y: Some(0.1), w: Some(0.4), h: Some(0.6), inner: true };

#[test]
fn a_chart_takes_the_colours_of_its_own_theme() {
    let mut colors = deckcraft_model::theme::Theme::default().colors;
    colors.set(deckcraft_color::SchemeSlot::Accent1, RED);
    let mut c = chart(ChartType::Column, [&[1.0, 2.0], &[]], ChartLook { style: 2, colors: Some(colors), ..Default::default() });
    c.series[0].fill = None;
    c.series[0].line = None;
    assert!(of(&draw(c.clone()), RED).len() > 1000);
    // One written again from the model has the slide's.
    c.raw = None;
    assert!(of(&draw(c), RED).is_empty());
}

#[test]
fn the_plot_goes_where_the_file_puts_it() {
    let mut c = chart(ChartType::Column, [&[1.0], &[]], ChartLook { plot_at: Some(HALF), ..Default::default() });
    c.plot_fill = Some(solid(BLUE));
    let blue = of(&draw(c), BLUE);
    let edge = |f: fn(f64, f64) -> f64, k: fn(&(f64, f64)) -> f64| blue.iter().map(k).reduce(f).unwrap();
    let near = |a: f64, b: f64| assert!((a - b).abs() <= 2.0, "{a} {b}");
    near(edge(f64::min, |p| p.0), 200.0);
    near(edge(f64::max, |p| p.0), 360.0);
    near(edge(f64::min, |p| p.1), 30.0);
    near(edge(f64::max, |p| p.1), 210.0);
}

#[test]
fn a_title_is_seen_over_the_plot() {
    let look = ChartLook { plot_at: Some(Placed { x: Some(0.0), y: Some(0.0), w: Some(1.0), h: Some(1.0), inner: true }), ..Default::default() };
    let mut c =
        chart(ChartType::Column, [&[1.0], &[]], ChartLook { title: TextLook { color: Some(ColorRef::rgb(BLUE)), ..Default::default() }, ..look });
    c.series[0].fill = Some(Fill::None);
    c.series[0].line = None;
    c.title = Some("Sales by quarter".into());
    c.plot_fill = Some(solid(Rgba::WHITE));
    assert!(of(&draw(c), BLUE).len() > 100);
}

#[test]
fn series_and_legend_go_the_way_of_the_axis() {
    // From the bottom up on horizontal bars, unless the axis is reversed.
    let mut c = chart(ChartType::Bar, [&[1.0], &[1.0]], ChartLook::default());
    let (red, blue) = (middle(&of(&draw(c.clone()), RED)).1, middle(&of(&draw(c.clone()), BLUE)).1);
    assert!(red > blue + 20.0, "{red} {blue}");
    c.cat_reversed = true;
    assert!(middle(&of(&draw(c.clone()), RED)).1 < middle(&of(&draw(c), BLUE)).1);
    // A legend beside stacked columns lists them as they are piled up.
    let look = ChartLook { plot_at: Some(Placed { x: Some(0.0), w: Some(0.3), ..HALF }), ..Default::default() };
    let mut c = chart(ChartType::StackedColumn, [&[1.0], &[1.0]], look);
    c.legend = Some("r".into());
    let img = draw(c);
    let key = |col: Rgba| middle(&of(&img, col).into_iter().filter(|p| p.0 > 200.0).collect::<Vec<_>>()).1;
    assert!(key(RED) > key(BLUE));
}

#[test]
fn a_pie_leans_back_and_comes_apart() {
    let pie = |look: ChartLook| {
        let mut c = chart(ChartType::Pie, [&[1.0, 1.0], &[]], look);
        c.series[0].line = None;
        c.series[0].point_fills = vec![(0, solid(RED)), (1, solid(BLUE))];
        draw(c)
    };
    // Half a pie is twice as tall as it is wide when seen from above.
    let shape = |img: &Image| {
        let red = of(img, RED);
        let span = |k: fn(&(f64, f64)) -> f64| red.iter().map(k).fold(0.0, f64::max) - red.iter().map(k).fold(1e9, f64::min);
        span(|p| p.1) / span(|p| p.0)
    };
    let flat = pie(ChartLook::default());
    let deep = pie(ChartLook { view: Some(View3D { rot_x: 30.0, rot_y: 0.0, shape: "box".into() }), ..Default::default() });
    assert!(shape(&flat) > 1.9 && shape(&deep) < 1.4, "{} {}", shape(&flat), shape(&deep));
    let apart = pie(ChartLook { series: vec![SeriesLook { explosion: 40.0, ..Default::default() }], ..Default::default() });
    // Half a pie each: the first on the right.
    let gap = |img: &Image| of(img, RED).iter().map(|p| p.0).fold(1e9, f64::min) - of(img, BLUE).iter().map(|p| p.0).fold(0.0, f64::max);
    assert!(gap(&flat) < 5.0 && gap(&apart) > 20.0, "{} {}", gap(&flat), gap(&apart));
}

#[test]
fn a_label_outside_a_negative_bar_is_below_it() {
    let label = LabelLook {
        value: true,
        position: Some("outEnd".into()),
        text: TextLook { color: Some(ColorRef::rgb(BLUE)), ..Default::default() },
        ..Default::default()
    };
    let look = ChartLook { plot_at: Some(HALF), series: vec![SeriesLook { labels: label, ..Default::default() }], ..Default::default() };
    let mut c = chart(ChartType::Column, [&[-8.0], &[]], look);
    c.y_min = Some(-10.0);
    let img = draw(c);
    let bottom = of(&img, RED).iter().map(|p| p.1).fold(0.0, f64::max);
    assert!(middle(&of(&img, BLUE)).1 > bottom);
}

#[test]
fn a_label_typed_by_hand_shows_the_value_it_stands_for() {
    let words = vec![Word::Text("Up to ".into()), Word::Value];
    let labels = LabelLook { value: true, words, ..Default::default() };
    let look = ChartLook { series: vec![SeriesLook { labels, ..Default::default() }], ..Default::default() };
    let c = chart(ChartType::Column, [&[12.0], &[]], look);
    assert_eq!(crate::chart_text::point_label(&c, (0, &c.series[0]), 0, 0.0).unwrap().text, "Up to 12");
}

#[test]
fn a_dashed_series_is_dashed() {
    let line = |dash: Option<Dash>| {
        let own = Line { dash, ..Line::solid(ColorRef::rgb(RED), 3.0) };
        let look = ChartLook { series: vec![SeriesLook { line: Some(own), ..Default::default() }], ..Default::default() };
        of(&draw(chart(ChartType::Line, [&[1.0, 2.0, 1.5], &[]], look)), RED).len()
    };
    let (whole, dashed) = (line(None), line(Some(Dash::Preset { name: "dash".into() })));
    assert!(dashed > 50 && dashed * 10 < whole * 9, "{dashed} {whole}");
}

#[test]
fn what_is_drawn_over_a_chart_follows_its_size() {
    let c = chart(ChartType::Column, [&[], &[]], ChartLook::default());
    let note = Shape { xfrm: Some(Xfrm::new(100.0, 50.0, 100.0, 50.0)), fill: Some(solid(RED)), ..Default::default() };
    let group = ShapeKind::Group { children: vec![note], child: Xfrm::new(0.0, 0.0, 200.0, 150.0) };
    let over = |w: f64, h: f64| {
        let f = frame(c.clone(), w, h);
        middle(&of(&render(Shape { drawing: Some(Box::new(Shape { xfrm: f.xfrm, kind: group.clone(), ..Default::default() })), ..f }), RED))
    };
    let near = |a: (f64, f64), b: (f64, f64)| assert!((a.0 - b.0).abs() < 1.5 && (a.1 - b.1).abs() < 1.5, "{a:?} {b:?}");
    near(over(200.0, 150.0), (150.0, 75.0));
    near(over(400.0, 300.0), (300.0, 150.0));
}
