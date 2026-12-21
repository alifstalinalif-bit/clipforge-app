use crate::model::Kind;
use egui::{Color32, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2};

pub const ACCENT: Color32 = Color32::from_rgb(255, 122, 26); // oranye ala DaVinci
pub const BLUE: Color32 = Color32::from_rgb(45, 140, 235);
pub const BG: Color32 = Color32::from_rgb(23, 24, 27);
pub const PANEL: Color32 = Color32::from_rgb(32, 34, 38);
pub const HEADER: Color32 = Color32::from_rgb(38, 40, 45);
pub const RAIL: Color32 = Color32::from_rgb(18, 19, 22);
pub const LINE: Color32 = Color32::from_rgb(14, 15, 17);
pub const TEXT_DIM: Color32 = Color32::from_rgb(138, 143, 153);
pub const VIDEO: Color32 = Color32::from_rgb(66, 108, 176);
pub const AUDIO: Color32 = Color32::from_rgb(47, 143, 100);
pub const IMAGE: Color32 = Color32::from_rgb(130, 96, 180);
pub const TEXTC: Color32 = Color32::from_rgb(204, 128, 46);
pub const PLAYHEAD: Color32 = ACCENT;
pub const MARKER: Color32 = Color32::from_rgb(58, 208, 255);
pub const KEY: Color32 = Color32::from_rgb(255, 214, 80);

/// Warna label clip (indeks 0 = warna bawaan sesuai jenis).
pub const LABEL_COLORS: [Color32; 8] = [
    Color32::TRANSPARENT,
    Color32::from_rgb(200, 70, 70),
    Color32::from_rgb(220, 140, 50),
    Color32::from_rgb(200, 180, 60),
    Color32::from_rgb(70, 170, 90),
    Color32::from_rgb(60, 170, 190),
    Color32::from_rgb(110, 110, 210),
    Color32::from_rgb(190, 90, 180),
];

pub fn apply(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.extreme_bg_color = Color32::from_rgb(20, 21, 24);
    v.faint_bg_color = Color32::from_rgb(38, 40, 45);
    v.selection.bg_fill = ACCENT;
    v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    v.widgets.inactive.bg_fill = Color32::from_rgb(52, 55, 61);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(52, 55, 61);
    v.widgets.hovered.bg_fill = Color32::from_rgb(70, 74, 82);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(70, 74, 82);
    v.widgets.active.bg_fill = ACCENT;
    v.widgets.active.weak_bg_fill = ACCENT;
    v.widgets.inactive.rounding = egui::Rounding::same(6.0);
    v.widgets.hovered.rounding = egui::Rounding::same(6.0);
    v.widgets.active.rounding = egui::Rounding::same(6.0);
    v.window_rounding = egui::Rounding::same(10.0);
    ctx.set_visuals(v);

    ctx.style_mut(|s| {
        use egui::TextStyle::*;
        s.text_styles.insert(Heading, egui::FontId::proportional(16.0));
        s.text_styles.insert(Body, egui::FontId::proportional(12.5));
        s.text_styles.insert(Button, egui::FontId::proportional(12.5));
        s.text_styles.insert(Small, egui::FontId::proportional(10.0));
        s.text_styles.insert(Monospace, egui::FontId::monospace(12.0));
        s.spacing.interact_size = Vec2::new(30.0, 26.0);
        s.spacing.item_spacing = Vec2::new(5.0, 4.0);
        s.spacing.button_padding = Vec2::new(7.0, 3.0);
        s.spacing.slider_width = 90.0;
    });
}

pub fn primary_button(ui: &mut Ui, text: &str) -> Response {
    ui.add(
        egui::Button::new(egui::RichText::new(text).color(Color32::WHITE).strong())
            .fill(ACCENT)
            .min_size(Vec2::new(0.0, 28.0)),
    )
}

pub fn panel_header(ui: &mut Ui, text: &str) -> Rect {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, HEADER);
    ui.painter().text(
        Pos2::new(rect.left() + 9.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        egui::FontId::proportional(12.0),
        Color32::from_gray(205),
    );
    rect
}

#[derive(Clone, Copy, PartialEq)]
pub enum Glyph {
    Play,
    Pause,
    ToStart,
    ToEnd,
    StepBack,
    StepFwd,
    Select,
    Blade,
    Ripple,
    Marker,
    MarkIn,
    MarkOut,
    Snap,
    Link,
    Undo,
    Redo,
    Lock,
    Eye,
    Speaker,
    Solo,
    Copy,
    Cut,
    Paste,
    Freeze,
    Plus,
    Minus,
    Fit,
    Trash,
    Folder,
    Sliders,
    Wave,
    Split,
}

/// Tombol ikon yang digambar sendiri (tidak tergantung font).
pub fn glyph_button(ui: &mut Ui, size: Vec2, id: &str, g: Glyph, active: bool, enabled: bool) -> Response {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    glyph_at(ui, rect, id, g, active, enabled)
}

pub fn glyph_at(ui: &mut Ui, rect: Rect, id: &str, g: Glyph, active: bool, enabled: bool) -> Response {
    let resp = ui.interact(rect, ui.id().with(id), if enabled { Sense::click() } else { Sense::hover() });
    let bg = if !enabled {
        Color32::from_rgb(40, 42, 46)
    } else if resp.is_pointer_button_down_on() {
        Color32::from_rgb(90, 94, 102)
    } else if active {
        ACCENT
    } else if resp.hovered() {
        Color32::from_rgb(66, 70, 78)
    } else {
        Color32::from_rgb(48, 51, 57)
    };
    let p = ui.painter();
    p.rect_filled(rect, 6.0, bg);
    let col = if enabled { Color32::WHITE } else { Color32::from_gray(95) };
    draw_glyph(p, rect.center(), rect.width().min(rect.height()) * 0.36, g, col);
    resp
}

/// Gambar ikon di tengah `c` dengan "jari-jari" r.
pub fn draw_glyph(p: &egui::Painter, c: Pos2, r: f32, g: Glyph, col: Color32) {
    let st = Stroke::new((r * 0.2).max(1.3), col);
    let pt = |x: f32, y: f32| Pos2::new(c.x + x * r, c.y + y * r);
    let poly = |pts: Vec<Pos2>| {
        p.add(Shape::convex_polygon(pts, col, Stroke::NONE));
    };
    let line = |a: Pos2, b: Pos2| {
        p.line_segment([a, b], st);
    };
    let bar = |x: f32| {
        p.add(Shape::rect_filled(Rect::from_center_size(pt(x, 0.0), Vec2::new(r * 0.28, r * 1.3)), 1.0, col));
    };
    match g {
        Glyph::Play => poly(vec![pt(-0.5, -0.8), pt(-0.5, 0.8), pt(0.8, 0.0)]),
        Glyph::Pause => {
            bar(-0.35);
            bar(0.35);
        }
        Glyph::ToStart => {
            bar(-0.75);
            poly(vec![pt(0.8, -0.8), pt(0.8, 0.8), pt(-0.5, 0.0)]);
        }
        Glyph::ToEnd => {
            poly(vec![pt(-0.8, -0.8), pt(-0.8, 0.8), pt(0.5, 0.0)]);
            bar(0.75);
        }
        Glyph::StepBack => poly(vec![pt(0.6, -0.8), pt(0.6, 0.8), pt(-0.7, 0.0)]),
        Glyph::StepFwd => poly(vec![pt(-0.6, -0.8), pt(-0.6, 0.8), pt(0.7, 0.0)]),
        Glyph::Select => poly(vec![pt(-0.5, -0.9), pt(-0.5, 0.7), pt(-0.1, 0.35), pt(0.25, 0.95), pt(0.5, 0.82), pt(0.15, 0.25), pt(0.7, 0.2)]),
        Glyph::Blade => {
            line(pt(-0.7, 0.8), pt(0.7, -0.8));
            p.circle_filled(pt(-0.6, 0.7), r * 0.22, col);
            line(pt(0.0, -0.9), pt(0.0, -0.45));
            line(pt(0.0, 0.45), pt(0.0, 0.9));
        }
        Glyph::Ripple => {
            line(pt(-0.9, -0.5), pt(-0.9, 0.5));
            line(pt(-0.9, 0.0), pt(0.5, 0.0));
            poly(vec![pt(0.3, -0.45), pt(0.3, 0.45), pt(0.9, 0.0)]);
        }
        Glyph::Split => {
            line(pt(0.0, -0.9), pt(0.0, 0.9));
            line(pt(-0.8, -0.4), pt(-0.35, -0.4));
            line(pt(0.35, 0.4), pt(0.8, 0.4));
        }
        Glyph::Marker => poly(vec![pt(-0.6, -0.8), pt(0.6, -0.8), pt(0.6, 0.1), pt(0.0, 0.85), pt(-0.6, 0.1)]),
        Glyph::MarkIn => {
            line(pt(-0.5, -0.8), pt(-0.5, 0.8));
            line(pt(-0.5, -0.8), pt(0.6, -0.8));
            line(pt(-0.5, 0.8), pt(0.6, 0.8));
        }
        Glyph::MarkOut => {
            line(pt(0.5, -0.8), pt(0.5, 0.8));
            line(pt(0.5, -0.8), pt(-0.6, -0.8));
            line(pt(0.5, 0.8), pt(-0.6, 0.8));
        }
        Glyph::Snap => {
            line(pt(-0.7, -0.7), pt(-0.7, 0.2));
            line(pt(0.7, -0.7), pt(0.7, 0.2));
            line(pt(-0.7, 0.2), pt(-0.4, 0.8));
            line(pt(0.7, 0.2), pt(0.4, 0.8));
            line(pt(-0.4, 0.8), pt(0.4, 0.8));
        }
        Glyph::Link => {
            p.rect_stroke(Rect::from_center_size(pt(-0.35, 0.0), Vec2::new(r * 1.1, r * 0.8)), r * 0.35, st);
            p.rect_stroke(Rect::from_center_size(pt(0.35, 0.0), Vec2::new(r * 1.1, r * 0.8)), r * 0.35, st);
        }
        Glyph::Undo | Glyph::Redo => {
            let s = if g == Glyph::Undo { 1.0 } else { -1.0 };
            line(pt(s * 0.7, 0.55), pt(s * 0.7, -0.1));
            line(pt(s * 0.7, -0.1), pt(s * -0.2, -0.1));
            poly(vec![pt(s * -0.2, -0.65), pt(s * -0.2, 0.45), pt(s * -0.9, -0.1)]);
        }
        Glyph::Lock => {
            p.rect_filled(Rect::from_center_size(pt(0.0, 0.3), Vec2::new(r * 1.4, r * 1.0)), 2.0, col);
            p.rect_stroke(Rect::from_center_size(pt(0.0, -0.45), Vec2::new(r * 0.8, r * 0.9)), r * 0.4, st);
        }
        Glyph::Eye => {
            p.rect_stroke(Rect::from_center_size(c, Vec2::new(r * 1.8, r * 1.0)), r * 0.5, st);
            p.circle_filled(c, r * 0.28, col);
        }
        Glyph::Speaker => {
            poly(vec![pt(-0.9, -0.3), pt(-0.4, -0.3), pt(0.1, -0.8), pt(0.1, 0.8), pt(-0.4, 0.3), pt(-0.9, 0.3)]);
            line(pt(0.45, -0.4), pt(0.45, 0.4));
            line(pt(0.8, -0.7), pt(0.8, 0.7));
        }
        Glyph::Solo => {
            p.circle_stroke(c, r * 0.8, st);
            p.circle_filled(c, r * 0.3, col);
        }
        Glyph::Copy => {
            p.rect_stroke(Rect::from_center_size(pt(0.2, 0.2), Vec2::new(r * 1.1, r * 1.3)), 2.0, st);
            p.rect_stroke(Rect::from_center_size(pt(-0.2, -0.2), Vec2::new(r * 1.1, r * 1.3)), 2.0, st);
        }
        Glyph::Cut => {
            line(pt(-0.6, -0.8), pt(0.6, 0.5));
            line(pt(0.6, -0.8), pt(-0.6, 0.5));
            p.circle_stroke(pt(-0.55, 0.6), r * 0.25, st);
            p.circle_stroke(pt(0.55, 0.6), r * 0.25, st);
        }
        Glyph::Paste => {
            p.rect_stroke(Rect::from_center_size(pt(0.0, 0.1), Vec2::new(r * 1.4, r * 1.6)), 2.0, st);
            p.rect_filled(Rect::from_center_size(pt(0.0, -0.75), Vec2::new(r * 0.7, r * 0.3)), 1.0, col);
        }
        Glyph::Freeze => {
            line(pt(0.0, -0.9), pt(0.0, 0.9));
            line(pt(-0.8, -0.45), pt(0.8, 0.45));
            line(pt(-0.8, 0.45), pt(0.8, -0.45));
        }
        Glyph::Plus => {
            line(pt(-0.7, 0.0), pt(0.7, 0.0));
            line(pt(0.0, -0.7), pt(0.0, 0.7));
        }
        Glyph::Minus => line(pt(-0.7, 0.0), pt(0.7, 0.0)),
        Glyph::Fit => {
            line(pt(-0.9, 0.0), pt(0.9, 0.0));
            poly(vec![pt(-0.9, 0.0), pt(-0.45, -0.4), pt(-0.45, 0.4)]);
            poly(vec![pt(0.9, 0.0), pt(0.45, -0.4), pt(0.45, 0.4)]);
        }
        Glyph::Trash => {
            p.rect_stroke(Rect::from_center_size(pt(0.0, 0.2), Vec2::new(r * 1.1, r * 1.3)), 2.0, st);
            line(pt(-0.7, -0.5), pt(0.7, -0.5));
            line(pt(-0.25, -0.5), pt(-0.25, -0.8));
            line(pt(0.25, -0.5), pt(0.25, -0.8));
        }
        Glyph::Folder => {
            p.rect_stroke(Rect::from_center_size(pt(0.0, 0.1), Vec2::new(r * 1.8, r * 1.2)), 2.0, st);
            line(pt(-0.9, -0.5), pt(-0.3, -0.5));
        }
        Glyph::Sliders => {
            for (i, x) in [-0.6f32, 0.0, 0.6].iter().enumerate() {
                line(pt(*x, -0.85), pt(*x, 0.85));
                p.circle_filled(pt(*x, [0.4f32, -0.3, 0.1][i]), r * 0.24, col);
            }
        }
        Glyph::Wave => {
            let pts: Vec<Pos2> = [(-0.9, 0.4), (-0.5, -0.2), (-0.2, 0.5), (0.2, -0.8), (0.5, 0.1), (0.9, 0.3)].iter().map(|(x, y)| pt(*x, *y)).collect();
            p.add(Shape::line(pts, st));
        }
    }
}

/// Chip teks kecil yang bisa dipilih (untuk rasio, tab, dsb.).
pub fn chip(ui: &mut Ui, text: &str, active: bool) -> Response {
    let col = if active { Color32::WHITE } else { Color32::from_gray(170) };
    ui.add(
        egui::Button::new(egui::RichText::new(text).color(col).size(11.5))
            .fill(if active { ACCENT } else { Color32::from_rgb(48, 51, 57) })
            .min_size(Vec2::new(0.0, 24.0)),
    )
}

pub fn kind_color(k: Kind) -> Color32 {
    match k {
        Kind::Video => VIDEO,
        Kind::Audio => AUDIO,
        Kind::Image => IMAGE,
        Kind::Text => TEXTC,
    }
}
