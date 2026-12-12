// Palettes (Media Renamer 1's theme.py colours) and the layered, bevelled drawing that gives the 3D look.
use eframe::egui::{self, epaint::CornerRadius, pos2, vec2, Color32, Mesh, Painter, Rect, Shape, Stroke, StrokeKind};

pub const NAMES: [&str; 4] = ["midnight", "dark", "forest", "classic"];

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    pub panel: Color32,
    pub border: Color32,
    pub card: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub line: Color32,
    pub field: Color32,
    pub accent: Color32,
    pub accent_top: Color32,
    pub accent_dark: Color32,
    pub mint: Color32,
    pub mint_line: Color32,
    pub red: Color32,
    pub amber: Color32,
    pub btn_top: Color32,
    pub btn_bottom: Color32,
    pub btn_border: Color32,
    pub hot_top: Color32,
    pub hot_bottom: Color32,
    pub title_top: Color32,
    pub title_bottom: Color32,
}

const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub fn label(name: &str) -> &'static str {
    match name {
        "dark" => "Dark",
        "forest" => "Forest",
        "classic" => "Classic",
        _ => "Midnight",
    }
}

/// Colours from Media Renamer 1's theme.pyc constants (dark/forest button shades partly estimated).
pub fn palette(name: &str) -> Palette {
    match name {
        "dark" => Palette {
            dark: true,
            bg: hex(0x0e1311),
            panel: hex(0x131916),
            border: hex(0x2c3832),
            card: hex(0x161c19),
            ink: hex(0xe6eee8),
            muted: hex(0x7d8a82),
            line: hex(0x2a342f),
            field: hex(0x1d2521),
            accent: hex(0x2fb06b),
            accent_top: hex(0x37b872),
            accent_dark: hex(0x1b7a47),
            mint: hex(0x1f2d25),
            mint_line: hex(0x2c4036),
            red: hex(0xef6f6f),
            amber: hex(0xe3a23c),
            btn_top: hex(0x232d28),
            btn_bottom: hex(0x1b2420),
            btn_border: hex(0x3b4a42),
            hot_top: hex(0x34413a),
            hot_bottom: hex(0x232c27),
            title_top: hex(0x0a0e0c),
            title_bottom: hex(0x161d19),
        },
        "forest" => Palette {
            dark: true,
            bg: hex(0x0a1a11),
            panel: hex(0x0d2015),
            border: hex(0x25503a),
            card: hex(0x112619),
            ink: hex(0xe3f1e7),
            muted: hex(0x7fa08a),
            line: hex(0x1d3a2a),
            field: hex(0x173223),
            accent: hex(0x3ccf7c),
            accent_top: hex(0x46d98a),
            accent_dark: hex(0x1f8a50),
            mint: hex(0x1b3a29),
            mint_line: hex(0x2a5a40),
            red: hex(0xf07a7a),
            amber: hex(0xe6b04a),
            btn_top: hex(0x1d3f2d),
            btn_bottom: hex(0x122a1d),
            btn_border: hex(0x2e6046),
            hot_top: hex(0x27533b),
            hot_bottom: hex(0x183625),
            title_top: hex(0x071109),
            title_bottom: hex(0x12281a),
        },
        "classic" => Palette {
            dark: false,
            bg: hex(0xd5d9e0),
            panel: hex(0xdde1e8),
            border: hex(0x9aa1ae),
            card: hex(0xffffff),
            ink: hex(0x111317),
            muted: hex(0x6a7180),
            line: hex(0xaab1bd),
            field: hex(0xffffff),
            accent: hex(0x2f8f57),
            accent_top: hex(0x3aa468),
            accent_dark: hex(0x1f6f42),
            mint: hex(0xcfe0f5),
            mint_line: hex(0xb5cbe8),
            red: hex(0xc62828),
            amber: hex(0xb25e00),
            btn_top: hex(0xf8f9fb),
            btn_bottom: hex(0xdde1e8),
            btn_border: hex(0x8d94a2),
            hot_top: hex(0xffffff),
            hot_bottom: hex(0xe6eaf1),
            title_top: hex(0xc9ccd2),
            title_bottom: hex(0xfcfcfd),
        },
        _ => Palette {
            dark: true,
            bg: hex(0x0b0f17),
            panel: hex(0x0f1520),
            border: hex(0x2a3648),
            card: hex(0x131a26),
            ink: hex(0xe4eaf3),
            muted: hex(0x7b879a),
            line: hex(0x1f2938),
            field: hex(0x18212f),
            accent: hex(0x2fb06b),
            accent_top: hex(0x37b872),
            accent_dark: hex(0x1b7a47),
            mint: hex(0x1a2d2b),
            mint_line: hex(0x28423f),
            red: hex(0xef6f6f),
            amber: hex(0xe3a23c),
            btn_top: hex(0x222d3f),
            btn_bottom: hex(0x161e2c),
            btn_border: hex(0x33415a),
            hot_top: hex(0x2b384e),
            hot_bottom: hex(0x1b2535),
            title_top: hex(0x070a10),
            title_bottom: hex(0x121926),
        },
    }
}

/// egui's own widgets (text fields, menus, check boxes) in the palette's colours.
pub fn apply(ctx: &egui::Context, p: &Palette) {
    let mut v = if p.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = p.bg;
    v.window_fill = p.panel;
    v.extreme_bg_color = p.field;
    v.faint_bg_color = p.card;
    v.override_text_color = Some(p.ink);
    v.window_stroke = Stroke::new(1.0, p.border);
    v.selection.bg_fill = p.accent_dark;
    v.selection.stroke = Stroke::new(1.0, p.accent_top);
    v.hyperlink_color = p.accent_top;
    for w in [&mut v.widgets.inactive, &mut v.widgets.noninteractive] {
        w.bg_fill = p.btn_bottom;
        w.weak_bg_fill = p.btn_bottom;
        w.bg_stroke = Stroke::new(1.0, p.btn_border);
    }
    v.widgets.noninteractive.bg_fill = p.panel;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.line);
    v.widgets.hovered.bg_fill = p.hot_top;
    v.widgets.hovered.weak_bg_fill = p.hot_top;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, p.accent);
    v.widgets.active.bg_fill = p.hot_bottom;
    v.widgets.active.weak_bg_fill = p.hot_bottom;
    ctx.set_visuals(v);
}

/// A vertical gradient with rounded corners: a top cap, a gradient middle and a bottom cap.
pub fn gradient(painter: &Painter, rect: Rect, r: f32, top: Color32, bottom: Color32) {
    let r = r.min(rect.height() / 2.0).max(0.0);
    let ru = r.round() as u8;
    if r > 0.0 {
        let cap = |a: f32, b: f32| Rect::from_min_max(pos2(rect.left(), a), pos2(rect.right(), b));
        painter.rect_filled(cap(rect.top(), rect.top() + r + 1.0), CornerRadius { nw: ru, ne: ru, sw: 0, se: 0 }, top);
        painter.rect_filled(cap(rect.bottom() - r - 1.0, rect.bottom()), CornerRadius { nw: 0, ne: 0, sw: ru, se: ru }, bottom);
    }
    let mid = Rect::from_min_max(pos2(rect.left(), rect.top() + r), pos2(rect.right(), rect.bottom() - r));
    let mut mesh = Mesh::default();
    mesh.colored_vertex(mid.left_top(), top);
    mesh.colored_vertex(mid.right_top(), top);
    mesh.colored_vertex(mid.left_bottom(), bottom);
    mesh.colored_vertex(mid.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    painter.add(Shape::mesh(mesh));
}

/// A soft drop shadow: a few widening, fading rounded rects below and right of `rect`.
pub fn shadow(painter: &Painter, rect: Rect, r: f32, dark: bool) {
    let base = if dark { 90 } else { 40 };
    for i in 1..=4 {
        let f = i as f32;
        let a = (base / (i * 2)) as u8;
        painter.rect_filled(rect.translate(vec2(1.0, f + 1.0)).expand(f), r + f, Color32::from_black_alpha(a));
    }
}

/// A raised card: shadow, gradient body, light top edge (bevel) and border.
pub fn card(painter: &Painter, rect: Rect, r: f32, top: Color32, bottom: Color32, border: Color32, dark: bool) {
    shadow(painter, rect, r, dark);
    gradient(painter, rect, r, top, bottom);
    let hi = Color32::from_white_alpha(if dark { 22 } else { 160 });
    painter.line_segment([rect.left_top() + vec2(r, 1.0), rect.right_top() + vec2(-r, 1.0)], Stroke::new(1.0, hi));
    painter.rect_stroke(rect, r, Stroke::new(1.0, border), StrokeKind::Inside);
}

/// A sunken well (lists, fields): darker inside with an inner shadow along the top.
pub fn well(painter: &Painter, rect: Rect, r: f32, fill: Color32, border: Color32) {
    painter.rect_filled(rect, r, fill);
    for i in 0..3 {
        let a = 50 - i * 15;
        let y = rect.top() + 1.0 + i as f32;
        painter.line_segment([pos2(rect.left() + r, y), pos2(rect.right() - r, y)], Stroke::new(1.0, Color32::from_black_alpha(a)));
    }
    painter.rect_stroke(rect, r, Stroke::new(1.0, border), StrokeKind::Inside);
}

/// Button face for hover/press state.
pub fn button_face(painter: &Painter, rect: Rect, r: f32, p: &Palette, hovered: bool, pressed: bool, enabled: bool) {
    let (top, bottom) = if pressed {
        (p.btn_bottom, p.btn_top)
    } else if hovered && enabled {
        (p.hot_top, p.hot_bottom)
    } else {
        (p.btn_top, p.btn_bottom)
    };
    if !pressed {
        shadow(painter, rect, r, p.dark);
    }
    gradient(painter, rect, r, top, bottom);
    let hi = Color32::from_white_alpha(if p.dark { 26 } else { 200 });
    if !pressed {
        painter.line_segment([rect.left_top() + vec2(r, 1.0), rect.right_top() + vec2(-r, 1.0)], Stroke::new(1.0, hi));
    }
    let border = if hovered && enabled { p.accent } else { p.btn_border };
    painter.rect_stroke(rect, r, Stroke::new(1.0, border), StrokeKind::Inside);
}
