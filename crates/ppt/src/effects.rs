//! What plays on a slide, as PowerPoint 97 and 2000 keep it: one effect on each shape
//! (`AnimationInfoAtom`). It is written as the tree of time nodes that the later formats have for
//! the same effects, where each one lasts half a second unless it is one of the slow ones.

use std::collections::HashMap;
use std::fmt::Write;

use deckcraft_model::{KeptTiming, ShapeId};

use crate::record::Rec;
use crate::sound::Added;
use crate::timing::{Drawn, Sounds, attr, tree_xml};

/// The effect of a shape, as its file has it.
#[derive(Clone, Copy, Debug)]
pub struct Effect {
    /// The colour the shape takes afterwards: red, green, blue and the place in the scheme.
    dim: [u8; 4],
    flags: u32,
    sound: u32,
    delay: u32,
    order: i16,
    build: u8,
    kind: u8,
    direction: u8,
    after: u8,
    by: u8,
}

impl Effect {
    pub fn read(atom: &Rec) -> Option<Effect> {
        let byte = |at| atom.u8(at);
        let e = Effect {
            dim: [byte(0)?, byte(1)?, byte(2)?, byte(3)?],
            flags: atom.u32(4)?,
            sound: atom.u32(8)?,
            delay: atom.u32(12)?,
            order: atom.i16(16)?,
            build: byte(20)?,
            kind: byte(21)?,
            direction: byte(22)?,
            after: byte(23)?,
            by: byte(24)?,
        };
        Some(e)
    }

    fn flag(&self, at: u32) -> bool {
        self.flags >> (2 * at) & 3 == 1
    }

    fn reversed(&self) -> bool {
        self.flag(0)
    }

    fn automatic(&self) -> bool {
        self.flag(1)
    }

    /// Does it do anything? A shape can keep the settings of an effect that was taken away.
    pub fn plays(&self) -> bool {
        self.build != 0
    }

    /// Does the clip that the shape is play by itself?
    pub fn starts_clip(&self) -> bool {
        self.automatic() && self.flag(4)
    }

    fn background(&self) -> bool {
        self.flag(7)
    }

    /// The deepest level whose paragraphs come in one by one, for a text that does.
    fn level(&self) -> Option<u8> {
        (2..=6).contains(&self.build).then(|| self.build - 1)
    }

    /// The preset that later versions have for it, its variant, its time and what it does.
    fn preset(&self) -> (u32, u32, u32, Does) {
        // Where something comes from, as the presets number it: left, top, right, bottom.
        let side = |d: u8| [8, 1, 2, 4].get(usize::from(d)).copied().unwrap_or(8);
        let filter = |id, variant, name: &'static str| (id, variant, 500, Does::Filter(name));
        match (self.kind, self.direction) {
            (1, _) => (24, 0, 500, Does::Appear),
            (2, 0) => filter(3, 5, "blinds(vertical)"),
            (2, _) => filter(3, 10, "blinds(horizontal)"),
            (3, 0) => filter(5, 10, "checkerboard(across)"),
            (3, _) => filter(5, 5, "checkerboard(down)"),
            (5, _) => filter(9, 0, "dissolve"),
            (6, _) => filter(10, 0, "fade"),
            (8, 0) => filter(14, 10, "randombar(horizontal)"),
            (8, _) => filter(14, 5, "randombar(vertical)"),
            (9, 4) => filter(18, 9, "strips(upLeft)"),
            (9, 5) => filter(18, 3, "strips(upRight)"),
            (9, 6) => filter(18, 12, "strips(downLeft)"),
            (9, _) => filter(18, 6, "strips(downRight)"),
            (4 | 7 | 10, 0) => filter(22, 2, "wipe(right)"),
            (4 | 7 | 10, 1) => filter(22, 4, "wipe(down)"),
            (4 | 7 | 10, 3) => filter(22, 1, "wipe(up)"),
            (4 | 7 | 10, _) => filter(22, 8, "wipe(left)"),
            (11, 0) => filter(4, 32, "box(out)"),
            (11, _) => filter(4, 16, "box(in)"),
            (12, d @ 0..=3) => (2, side(d), 500, Does::Move(from_side(d, 4))),
            (12, 4) => (2, 9, 500, Does::Move(from_side(0, 1))),
            (12, 5) => (2, 3, 500, Does::Move(from_side(2, 1))),
            (12, 6) => (2, 12, 500, Does::Move(from_side(0, 3))),
            (12, 7) => (2, 6, 500, Does::Move(from_side(2, 3))),
            (12, 8) => filter(12, 8, "slide(fromLeft)"),
            (12, 9) => filter(12, 4, "slide(fromBottom)"),
            (12, 10) => filter(12, 2, "slide(fromRight)"),
            (12, 11) => filter(12, 1, "slide(fromTop)"),
            (12, d @ 12..=15) => (7, side(d - 12), 5000, Does::Move(from_side(d - 12, 4))),
            (12, 16) => (23, 16, 500, Does::Grow(["0", "0"], None)),
            (12, 17) => (23, 272, 500, Does::Grow(["2/3*#ppt_w", "2/3*#ppt_h"], None)),
            (12, 18) => (23, 32, 500, Does::Grow(["4*#ppt_w", "4*#ppt_h"], None)),
            (12, 19) => (23, 288, 500, Does::Grow(["4/3*#ppt_w", "4/3*#ppt_h"], None)),
            (12, 20) => (23, 528, 500, Does::Grow(["0", "0"], Some(["0.5", "0.5"]))),
            (12, 21) => (23, 36, 500, Does::Grow(["4*#ppt_w", "4*#ppt_h"], Some(["#ppt_x", "1+#ppt_h/2"]))),
            (12, 22) => (17, 10, 500, Does::Grow(["0", "#ppt_h"], None)),
            (12, 23) => (17, 8, 500, Does::Grow(["0", "#ppt_h"], Some(["#ppt_x-#ppt_w/2", "#ppt_y"]))),
            (12, 24) => (17, 1, 500, Does::Grow(["#ppt_w", "0"], Some(["#ppt_x", "#ppt_y-#ppt_h/2"]))),
            (12, 25) => (17, 2, 500, Does::Grow(["0", "#ppt_h"], Some(["#ppt_x+#ppt_w/2", "#ppt_y"]))),
            (12, 26) => (17, 4, 500, Does::Grow(["#ppt_w", "0"], Some(["#ppt_x", "#ppt_y+#ppt_h/2"]))),
            (12, 27) => (19, 10, 500, Does::Swivel),
            (12, 28) => (15, 0, 1000, Does::Spiral),
            (13, 0) => filter(16, 42, "barn(outHorizontal)"),
            (13, 1) => filter(16, 26, "barn(inHorizontal)"),
            (13, 2) => filter(16, 37, "barn(outVertical)"),
            (13, _) => filter(16, 21, "barn(inVertical)"),
            (14, d) => (11, 0, [500, 1000, 2000].get(usize::from(d)).copied().unwrap_or(500), Does::Flash),
            (17, _) => filter(8, 32, "diamond(out)"),
            (18, _) => filter(13, 32, "plus(out)"),
            (19, _) => filter(20, 0, "wedge"),
            (26, 1) => filter(21, 1, "wheel(1)"),
            (26, 2) => filter(21, 2, "wheel(2)"),
            (26, 3) => filter(21, 3, "wheel(3)"),
            (26, 8) => filter(21, 8, "wheel(8)"),
            (26, _) => filter(21, 4, "wheel(4)"),
            (27, _) => filter(6, 32, "circle(out)"),
            // It is there at once. (An effect that no version has is shown like that too.)
            _ => (1, 0, 0, Does::Appear),
        }
    }
}

/// How a preset brings a shape in.
enum Does {
    Appear,
    /// It is there for its time only.
    Flash,
    /// It is uncovered.
    Filter(&'static str),
    /// It comes from a place outside the slide.
    Move([&'static str; 2]),
    /// It comes from another size and perhaps another place.
    Grow([&'static str; 2], Option<[&'static str; 2]>),
    Swivel,
    Spiral,
}

/// The place outside the slide that is to the left (0), above (1), to the right (2) or below (3).
fn from_side(x: u8, y: u8) -> [&'static str; 2] {
    let (x, y) = if x % 2 == 1 { (4, x) } else { (x, y) };
    let across = match x {
        0 => "0-#ppt_w/2",
        2 => "1+#ppt_w/2",
        _ => "#ppt_x",
    };
    let down = match y {
        1 => "0-#ppt_h/2",
        3 => "1+#ppt_h/2",
        _ => "#ppt_y",
    };
    [across, down]
}

/// The tree of time nodes for `effects`, each on the shape that `drawn` has by the same id.
pub fn timing(effects: &[(u32, Effect, Drawn)], sounds: &HashMap<u32, Added>) -> Option<KeptTiming> {
    let mut list: Vec<&(u32, Effect, Drawn)> = effects.iter().collect();
    list.sort_by_key(|(_, e, _)| e.order);
    let mut t = Writer { next: 3, clicks: vec![], builds: String::new(), sounds: Sounds::new(sounds) };
    list.iter().for_each(|(spid, e, drawn)| t.shape(*spid, e, drawn));
    if t.clicks.is_empty() {
        return None;
    }
    let mut steps = String::new();
    for click in t.clicks {
        let id = t.next;
        t.next += 1;
        // What starts by itself when the slide comes up doesn't wait for a click.
        let begin = if click.waits { "" } else { r#"<p:cond evt="onBegin" delay="0"><p:tn val="2"/></p:cond>"# };
        let _ = write!(
            steps,
            r#"<p:par><p:cTn id="{id}" fill="hold"><p:stCondLst><p:cond delay="indefinite"/>{begin}</p:stCondLst><p:childTnLst>{}</p:childTnLst></p:cTn></p:par>"#,
            click.steps
        );
    }
    let page = |event: &str| format!(r#"<p:cond evt="{event}" delay="0"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond>"#);
    let tree = format!(
        r#"<p:par><p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot"><p:childTnLst><p:seq concurrent="1" nextAc="seek"><p:cTn id="2" dur="indefinite" nodeType="mainSeq"><p:childTnLst>{steps}</p:childTnLst></p:cTn><p:prevCondLst>{}</p:prevCondLst><p:nextCondLst>{}</p:nextCondLst></p:seq></p:childTnLst></p:cTn></p:par>"#,
        page("onPrev"),
        page("onNext")
    );
    let mut shapes: Vec<(u32, ShapeId)> = list.iter().map(|(spid, _, d)| (*spid, d.id)).collect();
    shapes.sort_unstable_by_key(|s| s.0);
    Some(KeptTiming { xml: tree_xml(&tree, &t.builds), shapes, media: t.sounds.used })
}

/// What one click starts.
struct Click {
    /// It waits for the click. Only the first may not.
    waits: bool,
    steps: String,
    /// When the last of its steps ends.
    end: u32,
}

struct Writer<'d> {
    sounds: Sounds<'d>,
    /// The id of the next time node; the first two are the whole slide and its main sequence.
    next: u32,
    clicks: Vec<Click>,
    builds: String,
}

/// Most steps that one slide's effects are taken apart into.
const MAX_STEPS: u32 = 100_000;

impl Writer<'_> {
    fn shape(&mut self, spid: u32, e: &Effect, drawn: &Drawn) {
        let whole = || vec![vec![String::new()]];
        let steps = match e.level() {
            Some(level) if drawn.has_text() => {
                let mut steps = drawn.steps(level);
                if e.reversed() {
                    steps.reverse();
                }
                if e.background() {
                    steps.insert(0, vec!["<p:bg/>".into()]);
                }
                let mut s = String::new();
                attr(&mut s, "bldLvl", (level > 1).then(|| level.to_string()).as_deref());
                attr(&mut s, "animBg", e.background().then_some("1"));
                attr(&mut s, "rev", e.reversed().then_some("1"));
                let _ = write!(self.builds, r#"<p:bldP spid="{spid}" grpId="0" build="p"{s}/>"#);
                steps
            }
            _ => {
                if drawn.has_text() {
                    let _ = write!(self.builds, r#"<p:bldP spid="{spid}" grpId="0" animBg="1"/>"#);
                }
                whole()
            }
        };
        for step in steps {
            if self.next > MAX_STEPS {
                return;
            }
            self.step(spid, e, drawn, &step);
        }
    }

    /// Plays `e` on `parts` of a shape at once: on a click, or when what was there has ended.
    fn step(&mut self, spid: u32, e: &Effect, drawn: &Drawn, parts: &[String]) {
        let automatic = e.automatic();
        if !automatic || self.clicks.is_empty() {
            self.clicks.push(Click { waits: !automatic, steps: String::new(), end: 0 });
        }
        let start = self.clicks.last().map_or(0, |c| c.end);
        let id = self.id();
        let delay = if automatic { e.delay.min(86_400_000) } else { 0 };
        let mut all = String::new();
        let (preset, variant, time, does) = e.preset();
        for (n, part) in parts.iter().enumerate() {
            let role = match n {
                0 if automatic => "afterEffect",
                0 => "clickEffect",
                _ => "withEffect",
            };
            let effect = self.id();
            let target = match part.as_str() {
                "" => format!(r#"<p:spTgt spid="{spid}"/>"#),
                part => format!(r#"<p:spTgt spid="{spid}">{part}</p:spTgt>"#),
            };
            let iterate = match e.by {
                1 | 2 if drawn.has_text() => {
                    format!(r#"<p:iterate type="{}"><p:tmPct val="10000"/></p:iterate>"#, if e.by == 1 { "wd" } else { "lt" })
                }
                _ => String::new(),
            };
            let children = self.does(&does, time, &target);
            let (sound, after) = (if n == 0 { self.sound(e, effect) } else { String::new() }, self.after(e, effect, &target));
            let after = if sound.is_empty() && after.is_empty() { after } else { format!("<p:subTnLst>{sound}{after}</p:subTnLst>") };
            let group = if drawn.has_text() { r#" grpId="0""# } else { "" };
            let _ = write!(
                all,
                r#"<p:par><p:cTn id="{effect}" presetID="{preset}" presetClass="entr" presetSubtype="{variant}" fill="hold"{group} nodeType="{role}"><p:stCondLst><p:cond delay="{}"/></p:stCondLst>{iterate}<p:childTnLst>{children}</p:childTnLst>{after}</p:cTn></p:par>"#,
                delay
            );
        }
        if let Some(click) = self.clicks.last_mut() {
            let _ = write!(
                click.steps,
                r#"<p:par><p:cTn id="{id}" fill="hold"><p:stCondLst><p:cond delay="{start}"/></p:stCondLst><p:childTnLst>{all}</p:childTnLst></p:cTn></p:par>"#
            );
            click.end = start.saturating_add(delay).saturating_add(time);
        }
    }

    fn id(&mut self) -> u32 {
        let id = self.next;
        self.next += 1;
        id
    }

    fn does(&mut self, does: &Does, time: u32, target: &str) -> String {
        let shown = if matches!(does, Does::Flash) { time } else { 1 };
        let mut s = format!(
            r#"<p:set><p:cBhvr><p:cTn id="{}" dur="{shown}" fill="hold"><p:stCondLst><p:cond delay="0"/></p:stCondLst></p:cTn><p:tgtEl>{target}</p:tgtEl><p:attrNameLst><p:attrName>style.visibility</p:attrName></p:attrNameLst></p:cBhvr><p:to><p:strVal val="visible"/></p:to></p:set>"#,
            self.id()
        );
        let mut change = |name: &str, from: &str, to: &str, formula: Option<&str>| {
            let mut f = String::new();
            attr(&mut f, "fmla", formula);
            let value = |v: &str| match v.parse::<f64>() {
                Ok(v) => format!(r#"<p:val><p:fltVal val="{v}"/></p:val>"#),
                Err(_) => format!(r#"<p:val><p:strVal val="{v}"/></p:val>"#),
            };
            let _ = write!(
                s,
                r#"<p:anim calcmode="lin" valueType="num"><p:cBhvr><p:cTn id="{}" dur="{time}" fill="hold"/><p:tgtEl>{target}</p:tgtEl><p:attrNameLst><p:attrName>{name}</p:attrName></p:attrNameLst></p:cBhvr><p:tavLst><p:tav tm="0"{f}>{}</p:tav><p:tav tm="100000">{}</p:tav></p:tavLst></p:anim>"#,
                self.id(),
                value(from),
                value(to)
            );
        };
        match does {
            Does::Appear | Does::Flash => {}
            Does::Filter(filter) => {
                let _ = write!(
                    s,
                    r#"<p:animEffect transition="in" filter="{filter}"><p:cBhvr><p:cTn id="{}" dur="{time}"/><p:tgtEl>{target}</p:tgtEl></p:cBhvr></p:animEffect>"#,
                    self.id()
                );
            }
            Does::Move([x, y]) => {
                change("ppt_x", x, "#ppt_x", None);
                change("ppt_y", y, "#ppt_y", None);
            }
            Does::Grow([w, h], place) => {
                change("ppt_w", w, "#ppt_w", None);
                change("ppt_h", h, "#ppt_h", None);
                if let Some([x, y]) = place {
                    change("ppt_x", x, "#ppt_x", None);
                    change("ppt_y", y, "#ppt_y", None);
                }
            }
            Does::Swivel => {
                change("ppt_w", "0", "1", Some("#ppt_w*sin(2.5*pi*$)"));
                change("ppt_h", "#ppt_h", "#ppt_h", None);
            }
            Does::Spiral => {
                change("ppt_w", "0", "#ppt_w", None);
                change("ppt_h", "0", "#ppt_h", None);
                let x = "#ppt_x+(cos(-2*pi*(1-$))*-#ppt_x-sin(-2*pi*(1-$))*(1-#ppt_y))*(1-$)";
                change("ppt_x", "0", "1", Some(x));
                let y = "#ppt_y+(sin(-2*pi*(1-$))*-#ppt_x+cos(-2*pi*(1-$))*(1-#ppt_y))*(1-$)";
                change("ppt_y", "0", "1", Some(y));
            }
        }
        s
    }

    /// What becomes of a shape when its effect has ended: nothing, or it takes another colour on
    /// the next click, or goes then, or goes at once.
    fn after(&mut self, e: &Effect, effect: u32, target: &str) -> String {
        let id = self.next;
        let node = |relation: &str, begin: &str| {
            format!(
                r#"<p:cTn id="{id}" dur="1" fill="hold" display="0" masterRel="{relation}" afterEffect="1">{begin}</p:cTn><p:tgtEl>{target}</p:tgtEl>"#
            )
        };
        let hide = |node: String| {
            format!(
                r#"<p:set><p:cBhvr override="childStyle">{node}<p:attrNameLst><p:attrName>style.visibility</p:attrName></p:attrNameLst></p:cBhvr><p:to><p:strVal val="hidden"/></p:to></p:set>"#
            )
        };
        let what = match e.after {
            1 => {
                let color = match e.dim {
                    [r, g, b, 0xFE] => format!(r#"<a:srgbClr val="{r:02X}{g:02X}{b:02X}"/>"#),
                    [.., i] => match crate::timing::scheme(u32::from(i)) {
                        Some(color) => color,
                        None => return String::new(),
                    },
                };
                format!(
                    r#"<p:animClr clrSpc="rgb" dir="cw"><p:cBhvr override="childStyle">{}<p:attrNameLst><p:attrName>ppt_c</p:attrName></p:attrNameLst></p:cBhvr><p:to>{color}</p:to></p:animClr>"#,
                    node("nextClick", "")
                )
            }
            2 => hide(node("nextClick", "")),
            3 => {
                let end = format!(r#"<p:stCondLst><p:cond evt="end" delay="0"><p:tn val="{effect}"/></p:cond></p:stCondLst>"#);
                hide(node("sameClick", &end))
            }
            _ => return String::new(),
        };
        self.next += 1;
        what
    }

    /// The sound that starts with the effect `effect`.
    fn sound(&mut self, e: &Effect, effect: u32) -> String {
        let Some(target) = e.flag(2).then(|| self.sounds.target(e.sound)).flatten() else { return String::new() };
        format!(
            r#"<p:audio><p:cMediaNode><p:cTn id="{}" display="0" masterRel="sameClick"><p:stCondLst><p:cond evt="begin" delay="0"><p:tn val="{effect}"/></p:cond></p:stCondLst><p:endCondLst><p:cond evt="onStopAudio" delay="0"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:endCondLst></p:cTn><p:tgtEl>{target}</p:tgtEl></p:cMediaNode></p:audio>"#,
            self.id()
        )
    }
}
