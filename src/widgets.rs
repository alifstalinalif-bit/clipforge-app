//! Widget kecil untuk inspector: baris slider, baris keyframe, roda warna, histogram.

use crate::grade::Wheel;
use crate::model::Anim;
use crate::theme::*;
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};

pub const LABEL_W: f32 = 64.0;

/// Hasil interaksi widget: (mulai_edit -> simpan undo, berubah).
#[derive(Default, Clone, Copy)]
pub struct Edit {
    pub began: bool,
    pub changed: bool,
}

impl Edit {
    pub fn or(&mut self, o: Edit) {
        self.began |= o.began;
        self.changed |= o.changed;
    }
}

/// Slider berlabel; tap dua kali = kembali ke nilai awal.
pub fn slider_row(ui: &mut Ui, label: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>, default: f32) -> Edit {
    let mut e = Edit::default();
    ui.horizontal(|ui| {
        ui.add_sized([LABEL_W, 20.0], egui::Label::new(egui::RichText::new(label).color(TEXT_DIM)));
        let w = (ui.available_width() - 4.0).max(60.0);
        ui.spacing_mut().slider_width = (w - 52.0).max(40.0);
        let r = ui.add(egui::Slider::new(v, range).max_decimals(2));
        if r.double_clicked() {
            *v = default;
            e.began = true;
            e.changed = true;
        } else {
            e.began |= r.drag_started() || (r.changed() && !r.dragged());
            e.changed |= r.changed();
        }
    });
    e
}

/// Baris nilai bisa di-drag (angka) tanpa slider.
pub fn drag_row(ui: &mut Ui, label: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>, speed: f64, suffix: &str) -> Edit {
    let mut e = Edit::default();
    ui.horizontal(|ui| {
        ui.add_sized([LABEL_W, 20.0], egui::Label::new(egui::RichText::new(label).color(TEXT_DIM)));
        let r = ui.add(egui::DragValue::new(v).speed(speed).range(range).suffix(suffix));
        e.began |= r.drag_started() || r.gained_focus();
        e.changed |= r.changed();
    });
    e
}

/// Baris properti beranimasi dengan tombol keyframe (belah ketupat).
pub fn anim_row(
    ui: &mut Ui,
    label: &str,
    a: &mut Anim,
    lt: f64,
    ease: bool,
    mul: f32,
    range: std::ops::RangeInclusive<f32>,
    speed: f64,
    suffix: &str,
) -> Edit {
    let mut e = Edit::default();
    ui.horizontal(|ui| {
        ui.add_sized([LABEL_W, 20.0], egui::Label::new(egui::RichText::new(label).color(TEXT_DIM)));
        let mut v = a.value(lt, ease) * mul;
        let r = ui.add(egui::DragValue::new(&mut v).speed(speed).range(range).suffix(suffix));
        e.began |= r.drag_started() || r.gained_focus();
        if r.changed() {
            a.set_at(lt, v / mul);
            e.changed = true;
        }
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(26.0, 24.0), Sense::click());
        let has = a.key_at(lt).is_some();
        let c = rect.center();
        let pts = vec![Pos2::new(c.x, c.y - 7.0), Pos2::new(c.x + 7.0, c.y), Pos2::new(c.x, c.y + 7.0), Pos2::new(c.x - 7.0, c.y)];
        let fill = if has {
            KEY
        } else if a.animated() {
            Color32::from_gray(95)
        } else {
            Color32::from_gray(55)
        };
        ui.painter().add(Shape::convex_polygon(pts, fill, Stroke::new(1.0, Color32::from_gray(140))));
        if resp.clicked() {
            e.began = true;
            a.toggle_key(lt, ease);
            e.changed = true;
        }
    });
    e
}

fn hue_color(deg: f32, v: f32) -> Color32 {
    let h = (deg.rem_euclid(360.0)) / 60.0;
    let x = 1.0 - ((h % 2.0) - 1.0).abs();
    let (r, g, b) = match h as i32 {
        0 => (1.0, x, 0.0),
        1 => (x, 1.0, 0.0),
        2 => (0.0, 1.0, x),
        3 => (0.0, x, 1.0),
        4 => (x, 0.0, 1.0),
        _ => (1.0, 0.0, x),
    };
    Color32::from_rgb((r * v * 255.0) as u8, (g * v * 255.0) as u8, (b * v * 255.0) as u8)
}

/// Roda warna (puck) + slider master di bawahnya. Tap dua kali pada roda = reset.
pub fn color_wheel(ui: &mut Ui, id: &str, title: &str, w: &mut Wheel, size: f32) -> Edit {
    let mut e = Edit::default();
    ui.vertical(|ui| {
        ui.set_width(size + 6.0);
        ui.label(egui::RichText::new(title).small().color(TEXT_DIM));
        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click_and_drag());
        let _ = id;
        let c = rect.center();
        let r_out = size * 0.5 - 1.0;
        let r_in = r_out * 0.62;
        let p = ui.painter();
        // cincin warna
        let n = 48;
        let mut mesh = egui::epaint::Mesh::default();
        for i in 0..n {
            let a0 = (i as f32) / n as f32 * std::f32::consts::TAU;
            let a1 = ((i + 1) as f32) / n as f32 * std::f32::consts::TAU;
            let (c0, c1) = (hue_color(a0.to_degrees(), 1.0), hue_color(a1.to_degrees(), 1.0));
            let pt = |a: f32, r: f32| Pos2::new(c.x + a.cos() * r, c.y - a.sin() * r);
            let base = mesh.vertices.len() as u32;
            mesh.colored_vertex(pt(a0, r_out), c0);
            mesh.colored_vertex(pt(a1, r_out), c1);
            mesh.colored_vertex(pt(a1, r_in), c1);
            mesh.colored_vertex(pt(a0, r_in), c0);
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base, base + 2, base + 3);
        }
        p.add(Shape::mesh(mesh));
        p.circle_filled(c, r_in - 0.5, Color32::from_rgb(40, 43, 48));
        p.circle_stroke(c, r_in - 0.5, Stroke::new(1.0, Color32::from_gray(70)));
        p.line_segment([Pos2::new(c.x - 3.0, c.y), Pos2::new(c.x + 3.0, c.y)], Stroke::new(1.0, Color32::from_gray(80)));
        p.line_segment([Pos2::new(c.x, c.y - 3.0), Pos2::new(c.x, c.y + 3.0)], Stroke::new(1.0, Color32::from_gray(80)));

        if resp.drag_started() {
            e.began = true;
        }
        if resp.double_clicked() {
            e.began = true;
            e.changed = true;
            w.x = 0.0;
            w.y = 0.0;
        } else if resp.dragged() || resp.clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let mut dx = (pos.x - c.x) / (r_in - 2.0);
                let mut dy = -(pos.y - c.y) / (r_in - 2.0);
                let len = (dx * dx + dy * dy).sqrt();
                if len > 1.0 {
                    dx /= len;
                    dy /= len;
                }
                if resp.clicked() && !resp.dragged() {
                    e.began = true;
                }
                w.x = dx;
                w.y = dy;
                e.changed = true;
            }
        }
        let puck = Pos2::new(c.x + w.x * (r_in - 2.0), c.y - w.y * (r_in - 2.0));
        let p = ui.painter();
        p.circle_filled(puck, 4.5, Color32::WHITE);
        p.circle_stroke(puck, 4.5, Stroke::new(1.0, Color32::BLACK));

        // master (luma)
        ui.spacing_mut().slider_width = size - 4.0;
        let r = ui.add(egui::Slider::new(&mut w.l, -1.0..=1.0).show_value(false));
        if r.double_clicked() {
            w.l = 0.0;
            e.began = true;
            e.changed = true;
        } else {
            e.began |= r.drag_started();
            e.changed |= r.changed();
        }
    });
    e
}

/// Histogram RGB + luma.
pub fn draw_histogram(ui: &mut Ui, h: &crate::scopes::Hist, size: Vec2) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 4.0, Color32::from_rgb(14, 15, 17));
    let n = crate::scopes::BINS;
    let bw = rect.width() / n as f32;
    let max = h.max.max(1) as f32;
    for (arr, col) in [
        (&h.r, Color32::from_rgba_unmultiplied(255, 70, 70, 110)),
        (&h.g, Color32::from_rgba_unmultiplied(70, 255, 120, 110)),
        (&h.b, Color32::from_rgba_unmultiplied(80, 140, 255, 120)),
        (&h.l, Color32::from_rgba_unmultiplied(220, 220, 220, 70)),
    ] {
        for (i, v) in arr.iter().enumerate() {
            let hh = (*v as f32 / max).min(1.0) * (rect.height() - 4.0);
            if hh < 0.5 {
                continue;
            }
            p.rect_filled(
                Rect::from_min_max(Pos2::new(rect.left() + i as f32 * bw, rect.bottom() - hh), Pos2::new(rect.left() + (i as f32 + 1.0) * bw, rect.bottom())),
                0.0,
                col,
            );
        }
    }
    p.text(rect.left_top() + Vec2::new(4.0, 2.0), Align2::LEFT_TOP, "Histogram", FontId::proportional(9.0), TEXT_DIM);
}

/// Waveform luma dari grid hasil `scopes::waveform`.
pub fn draw_waveform(ui: &mut Ui, grid: &[u32], max: u32, cols: usize, rows: usize, size: Vec2) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 4.0, Color32::from_rgb(14, 15, 17));
    if cols == 0 || rows == 0 || grid.len() < cols * rows {
        return;
    }
    let (cw, ch) = (rect.width() / cols as f32, rect.height() / rows as f32);
    let m = (max.max(1) as f32).sqrt();
    for r in 0..rows {
        for c in 0..cols {
            let v = grid[r * cols + c];
            if v == 0 {
                continue;
            }
            let a = ((v as f32).sqrt() / m).clamp(0.0, 1.0);
            p.rect_filled(
                Rect::from_min_size(Pos2::new(rect.left() + c as f32 * cw, rect.top() + r as f32 * ch), Vec2::new(cw + 0.5, ch + 0.5)),
                0.0,
                Color32::from_rgba_unmultiplied(120, 255, 150, (40.0 + 200.0 * a) as u8),
            );
        }
    }
    for f in [0.25f32, 0.5, 0.75] {
        let y = rect.top() + rect.height() * f;
        p.line_segment([Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)], Stroke::new(0.5, Color32::from_white_alpha(25)));
    }
    p.text(rect.left_top() + Vec2::new(4.0, 2.0), Align2::LEFT_TOP, "Waveform", FontId::proportional(9.0), TEXT_DIM);
}
