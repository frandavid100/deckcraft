//! SmartArt from a file with no drawing of it is drawn by the one its layout gives.

use super::{Fill, RenderOpts, Rgba, render_slide};
use deckcraft_model::style::ColorRef;
use deckcraft_model::text::TextBody;
use deckcraft_model::{Presentation, Shape, ShapeId, ShapeKind, Xfrm};

/// A graphic of 100 × 50 points at (100, 100), kept as it came, with the drawing of a box in its
/// left half.
fn graphic() -> Shape {
    let red = Rgba::rgb(255, 0, 0);
    let half = Shape { xfrm: Some(Xfrm::new(0.0, 0.0, 50.0, 50.0)), fill: Some(Fill::solid(ColorRef::rgb(red))), ..Default::default() };
    let frame = Some(Xfrm::new(100.0, 100.0, 100.0, 50.0));
    let drawing =
        Shape { xfrm: frame, kind: ShapeKind::Group { children: vec![half], child: Xfrm::new(0.0, 0.0, 100.0, 50.0) }, ..Default::default() };
    let kind = ShapeKind::Opaque { xml: String::new(), preview: None, label: "SmartArt".into(), parts: vec![] };
    Shape { id: ShapeId(700), xfrm: frame, kind, drawing: Some(Box::new(drawing)), ..Default::default() }
}

fn red_at(shape: Shape, points: [(u32, u32); 4]) -> [bool; 4] {
    let mut p = Presentation::default();
    std::sync::Arc::make_mut(&mut p.slides[0]).shapes = vec![shape];
    let img = render_slide(&p, 0, &RenderOpts { scale: 1.0, ..Default::default() });
    points.map(|(x, y)| img.pixel(x, y) == [255, 0, 0, 255])
}

#[test]
fn a_graphic_without_a_drawing_is_drawn_by_its_layout() {
    assert_eq!(red_at(graphic(), [(105, 105), (145, 145), (155, 125), (95, 125)]), [true, true, false, false]);
}

#[test]
fn the_drawing_follows_the_graphic() {
    // Moved and made twice as wide.
    let moved = Shape { xfrm: Some(Xfrm::new(300.0, 200.0, 200.0, 50.0)), ..graphic() };
    assert_eq!(red_at(moved, [(305, 205), (395, 245), (405, 225), (105, 105)]), [true, true, false, false]);
}

#[test]
fn an_equation_is_drawn_by_its_picture_until_it_changes() {
    // A red fill stands in for the picture.
    let text = Some(TextBody::from_text("a/b"));
    let drawing = Shape {
        fill: graphic().drawing.and_then(|d| if let ShapeKind::Group { children, .. } = d.kind { children[0].fill.clone() } else { None }),
        ..Default::default()
    };
    let at = Some(Xfrm::new(100.0, 100.0, 100.0, 50.0));
    let drawing = Shape { xfrm: at, text: text.clone(), ..drawing };
    let shape = Shape { id: ShapeId(700), xfrm: at, text, drawing: Some(Box::new(drawing)), ..Default::default() };
    let corners = [(105, 105), (195, 145), (95, 125), (205, 125)];
    assert_eq!(red_at(shape.clone(), corners), [true, true, false, false]);
    let moved = Shape { xfrm: Some(Xfrm::new(110.0, 100.0, 100.0, 50.0)), ..shape.clone() };
    assert_eq!(red_at(moved, corners), [false, true, false, true]);
    let edited = Shape { text: Some(TextBody::from_text("a/c")), ..shape.clone() };
    assert_eq!(red_at(edited, corners), [false; 4]);
    let wider = Shape { xfrm: Some(Xfrm::new(100.0, 100.0, 120.0, 50.0)), ..shape };
    assert_eq!(red_at(wider, corners), [false; 4]);
}
