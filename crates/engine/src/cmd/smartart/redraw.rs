//! Lays out again the SmartArt kept as it came, when its size changes. A graphic whose file has no
//! drawing of it is shown by the one its layout gives (`Shape::drawing`), which is for one size: in
//! another it would be stretched until the file is opened again.

use std::collections::HashMap;
use std::sync::Arc;

use super::{Presentation, Shape, ShapeId, ShapeKind, Xfrm};

/// The graphics of the slides of `new`, with the index of the slide, whose size is not the one they
/// have in `old` nor the one of their drawing.
pub(crate) fn stale(old: &Presentation, new: &Presentation) -> Vec<(usize, Shape)> {
    let before: HashMap<_, _> = old.slides.iter().map(|s| (s.id, s)).collect();
    let mut todo = vec![];
    for (i, slide) in new.slides.iter().enumerate() {
        let Some(was) = before.get(&slide.id).filter(|was| !Arc::ptr_eq(was, slide)) else { continue };
        deckcraft_model::walk(&slide.shapes, &mut |s, _| {
            if stretched(s) && deckcraft_model::find_shape(&was.shapes, s.id).is_some_and(|w| !same_size(w.xfrm, s.xfrm)) {
                todo.push((i, s.clone()));
            }
        });
    }
    todo
}

/// Lays out what [`stale`] gives.
pub(crate) fn redraw(new: &mut Presentation, stale: Vec<(usize, Shape)>) {
    for (i, s) in stale {
        if let Some(drawing) = drawing_of(new, &s)
            && let Some(slide) = new.slides.get_mut(i)
            && let Some(s) = find(&mut Arc::make_mut(slide).shapes, s.id)
        {
            s.drawing = Some(Box::new(drawing));
        }
    }
}

fn same_size(a: Option<Xfrm>, b: Option<Xfrm>) -> bool {
    a.zip(b).is_some_and(|(a, b)| (a.w - b.w).abs() < 0.5 && (a.h - b.h).abs() < 0.5)
}

/// Is it a graphic shown by a drawing for another size?
fn stretched(s: &Shape) -> bool {
    let smart = matches!(&s.kind, ShapeKind::Opaque { label, .. } if label == "SmartArt");
    let drawn_for = s.drawing.as_ref().and_then(|d| match d.kind {
        ShapeKind::Group { child, .. } => Some(child),
        _ => None,
    });
    smart && drawn_for.is_some() && s.xfrm.is_some() && !same_size(drawn_for, s.xfrm)
}

fn find(shapes: &mut [Shape], id: ShapeId) -> Option<&mut Shape> {
    shapes.iter_mut().find_map(|s| if s.id == id { Some(s) } else { s.children_mut().and_then(|c| find(c, id)) })
}

/// The drawing of `s` at the size it has, as opening a file with it gives.
fn drawing_of(doc: &mut Presentation, s: &Shape) -> Option<Shape> {
    let mut one = deckcraft_model::defaults::new_presentation(None);
    let alone = Shape { id: s.id, xfrm: s.xfrm, kind: s.kind.clone(), ..Default::default() };
    one.media = crate::media_refs::shapes_media(std::slice::from_ref(&alone)).iter().filter_map(|id| doc.media(*id).cloned()).collect();
    Arc::make_mut(one.slides.first_mut()?).shapes = vec![alone];
    let read = deckcraft_pptx::import(&deckcraft_pptx::export(&one).ok()?).ok()?;
    let mut drawing = *read.slides.first()?.shapes.iter().find_map(|s| s.drawing.clone())?;
    let mut ids = HashMap::new();
    for id in crate::media_refs::shapes_media(std::slice::from_ref(&drawing)) {
        let m = read.media(id)?;
        ids.insert(id, doc.add_media(&m.name, &m.content_type, m.data.to_vec())?);
    }
    crate::media_refs::visit_mut::shapes(std::slice::from_mut(&mut drawing), &mut |id| *id = ids.get(id).copied().unwrap_or(*id));
    Some(drawing)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::tools::{PointerEvent, PointerKind};
    use crate::{Session, cmd::file};

    const DGM: &str = "http://schemas.openxmlformats.org/drawingml/2006/diagram";
    const OFF: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

    /// A slide with a row of two square steps, in a frame of 200 by 100 and without a drawing.
    fn opened() -> (Session, ShapeId) {
        let ns = format!(r#"xmlns:dgm="{DGM}" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#);
        let data = format!(
            r#"<dgm:dataModel {ns}><dgm:ptLst><dgm:pt modelId="1" type="doc"/><dgm:pt modelId="2"/><dgm:pt modelId="3"/><dgm:pt modelId="4" type="pres"><dgm:prSet presAssocID="1" presName="row"/></dgm:pt><dgm:pt modelId="5" type="pres"><dgm:prSet presAssocID="2" presName="step"/></dgm:pt><dgm:pt modelId="6" type="pres"><dgm:prSet presAssocID="3" presName="step"/></dgm:pt></dgm:ptLst><dgm:cxnLst><dgm:cxn modelId="a" srcId="1" destId="2" srcOrd="0"/><dgm:cxn modelId="b" srcId="1" destId="3" srcOrd="1"/><dgm:cxn modelId="c" type="presParOf" srcId="4" destId="5" srcOrd="0"/><dgm:cxn modelId="d" type="presParOf" srcId="4" destId="6" srcOrd="1"/><dgm:cxn modelId="e" type="presOf" srcId="2" destId="5" srcOrd="0"/><dgm:cxn modelId="f" type="presOf" srcId="3" destId="6" srcOrd="0"/></dgm:cxnLst></dgm:dataModel>"#
        );
        let layout = format!(
            r#"<dgm:layoutDef {ns}><dgm:layoutNode name="row"><dgm:alg type="lin"/><dgm:shape/><dgm:constrLst><dgm:constr type="w" for="ch" forName="step" refType="w" fact="0.5"/></dgm:constrLst><dgm:forEach axis="ch" ptType="node"><dgm:layoutNode name="step"><dgm:alg type="tx"/><dgm:shape type="roundRect"/><dgm:presOf axis="self"/><dgm:constrLst><dgm:constr type="h" refType="w"/></dgm:constrLst></dgm:layoutNode></dgm:forEach></dgm:layoutNode></dgm:layoutDef>"#
        );
        let mut p = deckcraft_model::defaults::new_presentation(None);
        let parts = [
            ("dm", "Data", data),
            ("lo", "Layout", layout),
            ("qs", "QuickStyle", format!("<dgm:styleDef {ns}/>")),
            ("cs", "Colors", format!("<dgm:colorsDef {ns}/>")),
        ]
        .map(|(id, kind, xml)| {
            let kind = format!("diagram{kind}");
            let ct = format!("application/vnd.openxmlformats-officedocument.drawingml.{kind}+xml");
            (id.to_string(), format!("{OFF}/{kind}"), p.add_media(&format!("{id}.xml"), &ct, xml.into_bytes()).unwrap())
        });
        let xml = format!(
            r#"<p:graphicFrame xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="{OFF}"><p:nvGraphicFramePr><p:cNvPr id="9" name="Steps"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="1" cy="1"/></p:xfrm><a:graphic><a:graphicData uri="{DGM}"><dgm:relIds xmlns:dgm="{DGM}" r:dm="dm" r:lo="lo" r:qs="qs" r:cs="cs"/></a:graphicData></a:graphic></p:graphicFrame>"#
        );
        let kind = ShapeKind::Opaque { xml, preview: None, label: "SmartArt".into(), parts: parts.to_vec() };
        let id = ShapeId(p.alloc_id().unwrap());
        let steps = Shape { id, name: "Steps".into(), xfrm: Some(Xfrm::new(100.0, 100.0, 200.0, 100.0)), kind, ..Default::default() };
        Arc::make_mut(&mut p.slides[0]).shapes = vec![steps];
        let doc = reopened(&p);
        let id = doc.slides[0].shapes[0].id;
        let mut s = Session::default();
        s.execute("file.new", &json!({})).unwrap();
        s.doc_mut().unwrap().doc = Arc::new(doc);
        s.select(|_, sel| sel.shapes = vec![id]).unwrap();
        (s, id)
    }

    fn reopened(p: &Presentation) -> Presentation {
        file::loaded_file("a.pptx", &file::save_bytes(p, "pptx").unwrap()).unwrap().doc
    }

    fn boxes(p: &Presentation) -> Vec<Xfrm> {
        let Some(ShapeKind::Group { children, .. }) = p.slides[0].shapes[0].drawing.as_ref().map(|d| &d.kind) else { panic!("a drawing") };
        children.iter().map(|c| c.xfrm.unwrap()).collect()
    }

    #[test]
    fn a_graphic_without_a_drawing_is_laid_out_again_for_its_new_size() {
        let (mut s, _) = opened();
        assert_eq!(boxes(&s.doc().unwrap().doc), [Xfrm::new(0.0, 0.0, 100.0, 100.0), Xfrm::new(100.0, 0.0, 100.0, 100.0)]);
        s.execute("shape.resize", &json!({"w": 200, "h": 300})).unwrap();
        let doc = s.doc().unwrap().doc.clone();
        assert_eq!(boxes(&doc), [Xfrm::new(0.0, 100.0, 100.0, 100.0), Xfrm::new(100.0, 100.0, 100.0, 100.0)]);
        assert_eq!(boxes(&doc), boxes(&reopened(&doc)));
        s.execute("edit.undo", &json!({})).unwrap();
        assert_eq!(boxes(&s.doc().unwrap().doc)[0].y, 0.0);
    }

    #[test]
    fn a_drag_lays_it_out_at_its_end() {
        let (mut s, _) = opened();
        let ev = |kind, x: f64, y: f64| PointerEvent { kind, x, y, mods: Default::default(), tol: 4.0, pressure: None };
        s.pointer(ev(PointerKind::Down, 200.0, 200.0)).unwrap();
        s.pointer(ev(PointerKind::Drag, 200.0, 250.0)).unwrap();
        s.pointer(ev(PointerKind::Drag, 200.0, 300.0)).unwrap();
        assert_eq!(boxes(&s.doc().unwrap().doc)[0].y, 0.0);
        s.pointer(ev(PointerKind::Up, 200.0, 300.0)).unwrap();
        let doc = s.doc().unwrap().doc.clone();
        assert!((doc.slides[0].shapes[0].xfrm.unwrap().h - 200.0).abs() < 8.0, "it was dragged");
        assert!(boxes(&doc)[0].y > 40.0);
        assert_eq!(boxes(&doc), boxes(&reopened(&doc)));
        s.execute("edit.undo", &json!({})).unwrap();
        assert_eq!(boxes(&s.doc().unwrap().doc)[0].y, 0.0);
    }
}
