use crate::metrics::Num;
use eframe::egui::*;
use std::collections::VecDeque;
pub const BG: Color32 = Color32::from_rgb(14, 17, 23);
pub const CARD: Color32 = Color32::from_rgb(24, 29, 38);
pub const LINE: Color32 = Color32::from_rgb(43, 50, 63);
pub const TEXT: Color32 = Color32::from_rgb(234, 239, 247);
pub const DIM: Color32 = Color32::from_rgb(161, 174, 193);
pub const MINT: Color32 = Color32::from_rgb(104, 223, 197);
pub const PAL: [Color32; 5] = [
    MINT,
    Color32::from_rgb(176, 151, 250),
    Color32::from_rgb(111, 177, 255),
    Color32::from_rgb(247, 184, 110),
    Color32::from_rgb(104, 204, 244),
];
pub fn fonts(ctx: &Context) {
    let mut f = FontDefinitions::default();
    for (key, name) in [
        ("base", "segoeui"),
        ("bold", "seguisb"),
        ("icon", "SegoeIcons"),
    ] {
        let family = if key == "base" {
            FontFamily::Proportional
        } else {
            FontFamily::Name(key.into())
        };
        let mut list = f.families[&FontFamily::Proportional].clone();
        if let Ok(bytes) = std::fs::read(
            std::path::PathBuf::from(
                std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into()),
            )
            .join("Fonts")
            .join(format!("{name}.ttf")),
        ) {
            f.font_data
                .insert(key.into(), FontData::from_owned(bytes).into());
            list.insert(0, key.into());
        }
        f.families.insert(family, list);
    }
    ctx.set_fonts(f);
}
pub fn font(sz: f32) -> FontId {
    FontId::new(sz, FontFamily::Name("bold".into()))
}
pub fn label(p: &Painter, x: f32, y: f32, s: &str, sz: f32, c: Color32) {
    p.text(pos2(x, y), Align2::LEFT_CENTER, s, font(sz), c);
}
pub fn icon(p: &Painter, x: f32, y: f32, s: &str, sz: f32, c: Color32) {
    p.text(
        pos2(x, y),
        Align2::CENTER_CENTER,
        s,
        FontId::new(sz, FontFamily::Name("icon".into())),
        c,
    );
}
pub fn field(ui: &Ui, x: f32, y: f32, w: f32, s: &str, c: Color32, right: bool) {
    let p = ui.painter();
    let f = FontId::proportional(14.);
    let r = Rect::from_min_size(pos2(x, y - 11.), vec2(w.max(1.), 22.));
    let mut job = epaint::text::LayoutJob::simple_singleline(s.to_owned(), f, c);
    job.wrap.max_width = r.width();
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let g = p.layout_job(job);
    if g.elided {
        ui.interact(r, ui.id().with((s, x as i32, y as i32)), Sense::hover())
            .on_hover_text(s);
    }
    p.galley(
        pos2(
            if right { r.right() - g.size().x } else { x },
            y - g.size().y / 2.,
        ),
        g,
        c,
    );
}
pub fn panel(colors: Colors, p: &Painter, r: Rect, title: &str, glyph: &str, c: Color32) {
    p.rect(
        r,
        14.,
        colors.card,
        Stroke::new(1_f32, colors.line),
        StrokeKind::Inside,
    );
    let a = r.min;
    icon(p, a.x + 28., a.y + 26., glyph, 19., c);
    label(p, a.x + 48., a.y + 25., title, 17., colors.text);
}
pub fn button(ui: &Ui, r: Rect, id: &str, title: &str, glyph: &str, c: Color32) -> Response {
    let res = ui
        .interact(r, ui.id().with(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let t = ui.ctx().animate_bool_with_time(res.id, res.hovered(), 0.14);
    let p = ui.painter();
    p.rect(
        r,
        8.,
        c.gamma_multiply(0.085 + 0.09 * t),
        Stroke::new(1_f32, c.gamma_multiply(0.24 + 0.22 * t)),
        StrokeKind::Inside,
    );
    let g = p.layout_no_wrap(title.into(), font(13.), c);
    let x = r.center().x - g.size().x / 2.;
    icon(
        p,
        x - if title.is_empty() { 0. } else { 10. },
        r.center().y,
        glyph,
        15.,
        c,
    );
    p.galley(pos2(x + 11., r.center().y - g.size().y / 2.), g, c);
    res
}
pub type History = VecDeque<[Num; 5]>;
pub fn chart(colors: Colors, ms: u64, ui: &Ui, r: Rect, i: usize, h: &History, t: f32) {
    let p = ui
        .painter()
        .with_clip_rect(ui.clip_rect().intersect(r.expand(2.)));
    for n in 0..=3 {
        let y = r.bottom() - r.height() * n as f32 / 3.;
        p.hline(
            r.x_range(),
            y,
            Stroke::new(1_f32, colors.line.gamma_multiply(0.66)),
        );
    }
    let max = if i == 3 {
        h.iter()
            .flat_map(|a| [a[3], a[4]])
            .flatten()
            .fold(1000f64, f64::max)
            * 1.1
    } else {
        100.
    };
    let dx = r.width() * ms as f32 / 30000.;
    for k in i..=if i == 3 { 4 } else { i } {
        let c = colors.pal[k];
        let mut mesh = Mesh::default();
        let mut points = vec![];
        let mut prev: Option<Pos2> = None;
        for (j, row) in h
            .iter()
            .enumerate()
            .skip(h.len().saturating_sub((30000 / ms + 3) as usize))
        {
            let x = r.right() - (h.len() - 1 - j) as f32 * dx + (1. - t) * dx;
            let Some(v) = row[k] else {
                prev = None;
                continue;
            };
            let b = pos2(x, r.bottom() - r.height() * (v / max).clamp(0., 1.) as f32);
            if let Some(a) = prev {
                let mut start = a;
                for step in 1..=6 {
                    let u = step as f32 / 6.;
                    let end = pos2(
                        a.x + (b.x - a.x) * u,
                        a.y + (b.y - a.y) * u * u * (3. - 2. * u),
                    );
                    let idx = mesh.vertices.len() as u32;
                    for pt in [start, end] {
                        mesh.colored_vertex(pt, c.gamma_multiply(0.24));
                        mesh.colored_vertex(pos2(pt.x, r.bottom()), c.gamma_multiply(0.015));
                    }
                    mesh.add_triangle(idx, idx + 1, idx + 2);
                    mesh.add_triangle(idx + 1, idx + 2, idx + 3);
                    points.push([start, end]);
                    start = end;
                }
            }
            prev = Some(b);
        }
        p.add(Shape::mesh(mesh));
        let mut path = vec![];
        let mut dot = None;
        for [a, b] in points {
            if path.last() != Some(&a) {
                if path.len() > 1 {
                    p.add(Shape::line(
                        std::mem::take(&mut path),
                        Stroke::new(2_f32, c),
                    ));
                }
                path.push(a)
            }
            path.push(b);
            if a.x <= r.right() && b.x >= r.right() {
                dot = Some(pos2(
                    r.right(),
                    a.y + (b.y - a.y) * (r.right() - a.x) / (b.x - a.x),
                ))
            }
        }
        if path.len() > 1 {
            p.add(Shape::line(path, Stroke::new(2_f32, c)));
        }
        if let Some(d) = dot {
            p.circle_filled(d, 2.4, c);
        }
    }
    let tip = if i == 3 {
        "Приём и отправка за 30 с · шкала меняется автоматически"
    } else {
        "Последние 30 с · шкала 0–100 %"
    };
    ui.interact(r, ui.id().with(("chart", i)), Sense::hover())
        .on_hover_text(tip);
}

#[derive(Clone, Copy)]
pub struct Colors {
    pub bg: Color32,
    pub card: Color32,
    pub line: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub mint: Color32,
    pub pal: [Color32; 5],
    pub light: bool,
    pub mist: bool,
}
impl Colors {
    pub fn new(light: bool, mist: bool) -> Self {
        let rgb = |v: u32| Color32::from_rgb((v >> 16) as _, (v >> 8) as _, v as _);
        let mut a = Self {
            bg: BG,
            card: CARD,
            line: LINE,
            text: TEXT,
            dim: DIM,
            mint: MINT,
            pal: PAL,
            light,
            mist,
        };
        if light {
            a.bg = rgb(0xeff3f7);
            a.card = Color32::WHITE;
            a.line = rgb(0xd9e1ea);
            a.text = rgb(0x172436);
            a.dim = rgb(0x51637b);
            a.pal = [0x007968, 0x7243ba, 0x1766bd, 0xa24a06, 0x006e94].map(rgb)
        }
        if mist {
            let [bg, card, line, text, dim] = if light {
                [0xf6eee6, 0xfffaf4, 0xdecdbd, 0x352920, 0x6d594c]
            } else {
                [0x211c1a, 0x302924, 0x5a4d44, 0xfff7ed, 0xd6c4b6]
            }
            .map(rgb);
            a.bg = bg;
            a.card = card;
            a.line = line;
            a.text = text;
            a.dim = dim;
            a.pal = if light {
                [0x944715, 0x9b4053, 0x276858, 0x844d18, 0x365b8b]
            } else {
                [0xffc994, 0xffadb2, 0xb2d8be, 0xffcf91, 0x9ed9e6]
            }
            .map(rgb);
        }
        a.mint = a.pal[0];
        a
    }
    pub fn glass(self) -> Color32 {
        self.card
            .gamma_multiply(if self.light { 0.91 } else { 0.86 })
    }
}
pub fn copy_icon(ui: &Ui, c: Colors, i: usize, x: f32, y: f32) -> bool {
    let r = Rect::from_center_size(pos2(x, y), vec2(27., 27.));
    let res = ui
        .interact(r, ui.id().with(("copy-card", i)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("Копировать карточку");
    if res.hovered() {
        ui.painter().rect_filled(r, 7., c.mint.gamma_multiply(0.12));
    }
    icon(
        ui.painter(),
        x,
        y,
        "\u{e8c8}",
        14.,
        if res.hovered() { c.mint } else { c.dim },
    );
    res.clicked()
}
pub fn segmented(ui: &mut Ui, c: Colors, id: &str, items: &[&str], current: &mut usize) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 39.), Sense::hover());
    ui.painter().rect_filled(r, 11., c.bg);
    let w = (r.width() - 8.) / items.len() as f32;
    for (i, title) in items.iter().enumerate() {
        let boxr = Rect::from_min_size(r.min + vec2(4. + i as f32 * w, 4.), vec2(w, 31.));
        let res = ui
            .interact(boxr, ui.id().with((id, i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if res.clicked() {
            *current = i;
        }
        let on = *current == i;
        if on || res.hovered() {
            ui.painter().rect_filled(
                boxr,
                8.,
                if on {
                    c.mint
                } else {
                    c.dim.gamma_multiply(0.12)
                },
            );
        }
        ui.painter().text(
            boxr.center(),
            Align2::CENTER_CENTER,
            *title,
            font(14.),
            if on { c.bg } else { c.text },
        );
    }
}
