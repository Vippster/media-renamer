// Vector icons drawn in the spirit of FileBot's glossy set (own drawings, nothing copied).
use crate::theme::{self, Palette};
use eframe::egui::{self, pos2, vec2, Color32, Painter, Pos2, Rect, Sense, Shape, Stroke};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Icon {
    Rename,
    Episodes,
    Preferences,
    Match,
    Arrow,
    Folder,
    Clear,
    Up,
    Down,
    Fetch,
    Find,
    Gear,
    Exclude,
    History,
    Presets,
    Video,
    Subtitle,
    Auto,
    Pencil,
    Copy,
    Link,
    Check,
    Tv,
    Movie,
    Undo,
    Save,
}

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

fn darker(c: Color32, t: f32) -> Color32 {
    let m = |v: u8| (v as f32 * (1.0 - t)) as u8;
    Color32::from_rgb(m(c.r()), m(c.g()), m(c.b()))
}

struct Pen<'a> {
    p: &'a Painter,
    r: Rect,
}

impl Pen<'_> {
    fn at(&self, x: f32, y: f32) -> Pos2 {
        pos2(self.r.left() + x * self.r.width(), self.r.top() + y * self.r.height())
    }
    fn s(&self, v: f32) -> f32 {
        v * self.r.width()
    }
    /// Filled polygon with a darker outline and a light gloss copy on its upper part.
    fn poly(&self, pts: &[(f32, f32)], c: Color32) {
        let v: Vec<Pos2> = pts.iter().map(|&(x, y)| self.at(x, y)).collect();
        self.p.add(Shape::convex_polygon(v, c, Stroke::new(self.s(0.03).max(0.8), darker(c, 0.45))));
    }
    fn gloss(&self, pts: &[(f32, f32)]) {
        let v: Vec<Pos2> = pts.iter().map(|&(x, y)| self.at(x, y)).collect();
        self.p.add(Shape::convex_polygon(v, Color32::from_white_alpha(70), Stroke::NONE));
    }
    fn ellipse(&self, cx: f32, cy: f32, rx: f32, ry: f32, c: Color32, outline: bool) {
        let v: Vec<Pos2> = (0..28)
            .map(|i| {
                let a = i as f32 / 28.0 * std::f32::consts::TAU;
                self.at(cx + rx * a.cos(), cy + ry * a.sin())
            })
            .collect();
        let st = if outline { Stroke::new(self.s(0.025).max(0.7), darker(c, 0.4)) } else { Stroke::NONE };
        self.p.add(Shape::convex_polygon(v, c, st));
    }
    fn circle(&self, cx: f32, cy: f32, r: f32, c: Color32) {
        self.p.circle(self.at(cx, cy), self.s(r), c, Stroke::new(self.s(0.03).max(0.8), darker(c, 0.45)));
        self.p.circle_filled(self.at(cx - r * 0.25, cy - r * 0.35), self.s(r * 0.45), Color32::from_white_alpha(60));
    }
    fn line(&self, pts: &[(f32, f32)], w: f32, c: Color32) {
        let v: Vec<Pos2> = pts.iter().map(|&(x, y)| self.at(x, y)).collect();
        self.p.add(Shape::line(v, Stroke::new(self.s(w), c)));
    }
    fn page(&self, x: f32, y: f32, w: f32, h: f32) {
        let paper = rgb(0xf7f8fa);
        self.poly(&[(x, y), (x + w * 0.72, y), (x + w, y + h * 0.2), (x + w, y + h), (x, y + h)], paper);
        self.poly(&[(x + w * 0.72, y), (x + w, y + h * 0.2), (x + w * 0.72, y + h * 0.2)], rgb(0xd5d9e0));
    }
}

/// Draw `icon` filling `rect` (square works best).
pub fn draw(painter: &Painter, icon: Icon, rect: Rect) {
    let pen = Pen { p: painter, r: rect };
    let blue = rgb(0x3d8ee6);
    let green = rgb(0x4cc23a);
    let orange = rgb(0xf39a2b);
    let yellow = rgb(0xf2c14e);
    match icon {
        Icon::Folder | Icon::Rename => {
            let (back, front) = if icon == Icon::Rename { (rgb(0xe8822a), rgb(0xf7a640)) } else { (rgb(0xd9a62c), yellow) };
            pen.poly(&[(0.06, 0.22), (0.38, 0.22), (0.46, 0.32), (0.94, 0.32), (0.94, 0.86), (0.06, 0.86)], back);
            pen.poly(&[(0.12, 0.42), (0.98, 0.42), (0.9, 0.86), (0.04, 0.86)], front);
            pen.gloss(&[(0.12, 0.44), (0.96, 0.44), (0.94, 0.56), (0.1, 0.56)]);
            if icon == Icon::Rename {
                pen.page(0.42, 0.36, 0.42, 0.52);
                for (i, y) in [0.5, 0.62, 0.74].iter().enumerate() {
                    pen.line(&[(0.48, *y), (0.52, y + 0.04), (0.58, y - 0.04)], 0.035, if i == 1 { rgb(0xd63b3b) } else { rgb(0x2e7d32) });
                    pen.line(&[(0.62, *y), (0.78, *y)], 0.025, rgb(0x9aa1ae));
                }
                pen.line(&[(0.18, 0.95), (0.5, 0.62)], 0.06, rgb(0x30343c));
                pen.line(&[(0.18, 0.95), (0.24, 0.89)], 0.06, rgb(0xd7dbe2));
            }
        }
        Icon::Episodes => {
            let bands = [rgb(0x2b78c2), rgb(0x2f86d1), rgb(0x2b78c2), orange, rgb(0x3592dc)];
            for (i, c) in bands.iter().enumerate().rev() {
                let y = 0.3 + i as f32 * 0.12;
                pen.p.rect_filled(Rect::from_min_max(pen.at(0.14, y), pen.at(0.86, y + 0.12)), 0.0, *c);
                pen.ellipse(0.5, y + 0.12, 0.36, 0.08, *c, true);
            }
            pen.p.rect_filled(Rect::from_min_max(pen.at(0.14, 0.2), pen.at(0.86, 0.3)), 0.0, rgb(0xb8bec8));
            pen.ellipse(0.5, 0.2, 0.36, 0.09, rgb(0xdfe3e9), true);
            pen.ellipse(0.42, 0.18, 0.18, 0.04, Color32::from_white_alpha(120), false);
        }
        Icon::Preferences => {
            pen.line(&[(0.24, 0.8), (0.74, 0.3)], 0.12, rgb(0x9aa3b2));
            pen.circle(0.78, 0.24, 0.13, rgb(0xb7bec9));
            pen.circle(0.83, 0.19, 0.06, rgb(0x1b2330));
            pen.line(&[(0.74, 0.78), (0.42, 0.46)], 0.06, rgb(0xc9ced6));
            pen.line(&[(0.86, 0.9), (0.68, 0.72)], 0.15, rgb(0x2f6fd0));
            pen.line(&[(0.82, 0.86), (0.72, 0.76)], 0.05, Color32::from_white_alpha(90));
        }
        Icon::Match => {
            pen.poly(&[(0.04, 0.5), (0.44, 0.14), (0.44, 0.86)], green);
            pen.poly(&[(0.96, 0.5), (0.56, 0.14), (0.56, 0.86)], green);
            pen.gloss(&[(0.12, 0.46), (0.42, 0.2), (0.42, 0.46)]);
            pen.gloss(&[(0.88, 0.46), (0.58, 0.2), (0.58, 0.46)]);
        }
        Icon::Arrow => {
            pen.poly(&[(0.06, 0.36), (0.52, 0.36), (0.52, 0.64), (0.06, 0.64)], blue);
            pen.poly(&[(0.5, 0.14), (0.96, 0.5), (0.5, 0.86)], blue);
            pen.gloss(&[(0.08, 0.38), (0.52, 0.38), (0.52, 0.5), (0.08, 0.5)]);
            pen.gloss(&[(0.52, 0.2), (0.86, 0.48), (0.52, 0.48)]);
        }
        Icon::Clear | Icon::Undo => {
            let c = blue;
            let n = 22;
            let (a0, a1) = if icon == Icon::Clear { (-0.6f32, 4.4f32) } else { (3.6f32, -1.2f32) };
            let pts: Vec<(f32, f32)> = (0..=n)
                .map(|i| {
                    let a = a0 + (a1 - a0) * i as f32 / n as f32;
                    (0.5 + 0.32 * a.cos(), 0.52 + 0.32 * a.sin())
                })
                .collect();
            pen.line(&pts, 0.14, darker(c, 0.3));
            pen.line(&pts, 0.09, c);
            let (ex, ey) = (0.5 + 0.32 * a0.cos(), 0.52 + 0.32 * a0.sin());
            let d = if icon == Icon::Clear { -1.0 } else { 1.0 };
            pen.poly(&[(ex + 0.18, ey + 0.02 * d), (ex - 0.14, ey - 0.02), (ex + 0.06, ey - 0.22 * d)], c);
        }
        Icon::Up | Icon::Down | Icon::Fetch => {
            let c = if icon == Icon::Fetch { blue } else { orange };
            let f = |y: f32| if icon == Icon::Up { y } else { 1.0 - y };
            pen.poly(&[(0.5, f(0.08)), (0.9, f(0.52)), (0.1, f(0.52))], c);
            pen.poly(&[(0.32, f(0.5)), (0.68, f(0.5)), (0.68, f(0.92)), (0.32, f(0.92))], c);
            pen.gloss(&[(0.5, f(0.14)), (0.78, f(0.46)), (0.5, f(0.46))]);
        }
        Icon::Find => {
            pen.line(&[(0.36, 0.38), (0.64, 0.38)], 0.12, rgb(0x2a2e35));
            for x in [0.28, 0.72] {
                pen.circle(x, 0.6, 0.22, rgb(0x2a2e35));
                pen.circle(x, 0.62, 0.13, rgb(0xf05a28));
                pen.p.rect_filled(Rect::from_min_max(pen.at(x - 0.12, 0.2), pen.at(x + 0.12, 0.42)), 2.0, rgb(0x3a3f48));
            }
        }
        Icon::Gear => {
            let c = rgb(0xa5adba);
            for i in 0..8 {
                let a = i as f32 / 8.0 * std::f32::consts::TAU;
                pen.line(&[(0.5 + 0.2 * a.cos(), 0.5 + 0.2 * a.sin()), (0.5 + 0.42 * a.cos(), 0.5 + 0.42 * a.sin())], 0.16, darker(c, 0.2));
            }
            pen.circle(0.5, 0.5, 0.3, c);
            pen.p.circle_filled(pen.at(0.5, 0.5), pen.s(0.11), rgb(0x1b2330));
        }
        Icon::Exclude => {
            pen.circle(0.5, 0.5, 0.42, rgb(0xd9433b));
            pen.line(&[(0.33, 0.33), (0.67, 0.67)], 0.11, Color32::WHITE);
            pen.line(&[(0.67, 0.33), (0.33, 0.67)], 0.11, Color32::WHITE);
        }
        Icon::History | Icon::Subtitle | Icon::Presets | Icon::Save => {
            pen.page(0.16, 0.06, 0.66, 0.88);
            for i in 0..5 {
                let y = 0.36 + i as f32 * 0.11;
                let w = if i % 2 == 0 { 0.7 } else { 0.58 };
                pen.line(&[(0.26, y), (w, y)], 0.035, rgb(0x8a93a3));
            }
            match icon {
                Icon::History => pen.circle(0.74, 0.76, 0.17, rgb(0x6a9ae6)),
                Icon::Subtitle => pen.poly(&[(0.56, 0.62), (0.98, 0.5), (0.98, 0.8), (0.56, 0.92)], rgb(0xe08a1e)),
                Icon::Presets => pen.poly(&[(0.74, 0.56), (0.8, 0.7), (0.95, 0.72), (0.84, 0.82), (0.88, 0.96), (0.74, 0.88), (0.6, 0.96), (0.64, 0.82), (0.53, 0.72), (0.68, 0.7)], yellow),
                _ => pen.poly(&[(0.6, 0.6), (0.94, 0.6), (0.94, 0.94), (0.6, 0.94)], rgb(0x3d6fd0)),
            }
        }
        Icon::Video | Icon::Movie => {
            pen.circle(0.5, 0.5, 0.42, rgb(0x8f98a6));
            for i in 0..5 {
                let a = i as f32 / 5.0 * std::f32::consts::TAU - 1.57;
                pen.p.circle_filled(pen.at(0.5 + 0.22 * a.cos(), 0.5 + 0.22 * a.sin()), pen.s(0.09), rgb(0x2b313b));
            }
            pen.p.circle_filled(pen.at(0.5, 0.5), pen.s(0.05), rgb(0x2b313b));
            if icon == Icon::Movie {
                pen.line(&[(0.5, 0.92), (0.98, 0.92)], 0.08, rgb(0x8f98a6));
            }
        }
        Icon::Auto => {
            pen.line(&[(0.14, 0.88), (0.6, 0.42)], 0.1, rgb(0x30343c));
            pen.line(&[(0.5, 0.52), (0.6, 0.42)], 0.1, Color32::WHITE);
            pen.poly(&[(0.72, 0.06), (0.78, 0.22), (0.95, 0.24), (0.82, 0.34), (0.86, 0.5), (0.72, 0.41), (0.58, 0.5), (0.62, 0.34), (0.49, 0.24), (0.66, 0.22)], yellow);
        }
        Icon::Pencil => {
            pen.line(&[(0.2, 0.8), (0.78, 0.22)], 0.2, rgb(0xf2b631));
            pen.line(&[(0.72, 0.28), (0.82, 0.18)], 0.2, rgb(0xe57f9b));
            pen.poly(&[(0.1, 0.9), (0.14, 0.72), (0.28, 0.86)], rgb(0xf3d9b1));
        }
        Icon::Copy => {
            pen.page(0.08, 0.06, 0.56, 0.7);
            pen.page(0.36, 0.26, 0.56, 0.7);
        }
        Icon::Link => {
            let c = rgb(0x9aa3b2);
            pen.line(&[(0.18, 0.62), (0.3, 0.74), (0.5, 0.54), (0.38, 0.42), (0.18, 0.62)], 0.1, c);
            pen.line(&[(0.5, 0.46), (0.62, 0.58), (0.82, 0.38), (0.7, 0.26), (0.5, 0.46)], 0.1, c);
        }
        Icon::Check => {
            pen.line(&[(0.14, 0.52), (0.4, 0.78), (0.88, 0.22)], 0.16, darker(green, 0.25));
            pen.line(&[(0.14, 0.52), (0.4, 0.78), (0.88, 0.22)], 0.1, green);
        }
        Icon::Tv => {
            pen.poly(&[(0.08, 0.24), (0.92, 0.24), (0.92, 0.8), (0.08, 0.8)], rgb(0x3a4150));
            pen.poly(&[(0.16, 0.32), (0.84, 0.32), (0.84, 0.72), (0.16, 0.72)], rgb(0x4aa3f0));
            pen.gloss(&[(0.16, 0.32), (0.84, 0.32), (0.84, 0.48), (0.16, 0.56)]);
            pen.line(&[(0.36, 0.08), (0.5, 0.22), (0.64, 0.08)], 0.04, rgb(0x9aa3b2));
        }
    }
}

/// FileBot's image buttons (createImageButton): a small bevelled button that only shows an icon.
pub fn button(ui: &mut egui::Ui, p: &Palette, icon: Icon, tip: &str, enabled: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(32.0, 28.0), if enabled { Sense::click() } else { Sense::hover() });
    theme::button_face(ui.painter(), rect, 4.0, p, resp.hovered(), resp.is_pointer_button_down_on(), enabled);
    let ir = Rect::from_center_size(rect.center(), vec2(18.0, 18.0));
    draw(ui.painter(), icon, ir);
    if !enabled {
        ui.painter().rect_filled(rect.shrink(1.0), 4.0, p.btn_bottom.gamma_multiply(0.6));
    }
    resp.on_hover_text(tip)
}

/// A bevelled button with an icon and a label beside it (menus, toolbars with text).
pub fn text_button(ui: &mut egui::Ui, p: &Palette, icon: Icon, label: &str, enabled: bool) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(label.to_string(), egui::FontId::proportional(13.0), p.ink);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 40.0, 28.0), if enabled { Sense::click() } else { Sense::hover() });
    theme::button_face(ui.painter(), rect, 4.0, p, resp.hovered(), resp.is_pointer_button_down_on(), enabled);
    draw(ui.painter(), icon, Rect::from_min_size(rect.left_top() + vec2(8.0, 5.0), vec2(18.0, 18.0)));
    let color = if enabled { p.ink } else { p.muted };
    ui.painter().galley(pos2(rect.left() + 32.0, rect.center().y - galley.size().y / 2.0), galley, color);
    resp
}
