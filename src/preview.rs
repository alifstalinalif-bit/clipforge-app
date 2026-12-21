//! Panel Preview (tengah): monitor multi-layer, panduan (safe area / grid), progress bar, transport.

use crate::model::*;
use crate::theme::*;
use crate::ClipForge;
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, Vec2};

/// Satu layer yang digambar di monitor.
struct Item {
    id: u64,
    kind: Kind,
    tex: Option<(egui::TextureId, [usize; 2])>,
    text: String,
    color: [u8; 3],
    font: f32,
    center: Vec2, // offset dari tengah monitor (piksel)
    scale: f32,
    rot: f32,
    opacity: f32,
    crop: [f32; 4],
    flip: (bool, bool),
    style: TextStyle,
    solid: bool,
}

pub fn quad_corners(center: Pos2, size: Vec2, rot_deg: f32) -> [Pos2; 4] {
    let (s, c) = rot_deg.to_radians().sin_cos();
    let (hw, hh) = (size.x / 2.0, size.y / 2.0);
    let pts = [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)];
    let mut out = [Pos2::ZERO; 4];
    for (i, (x, y)) in pts.iter().enumerate() {
        out[i] = Pos2::new(center.x + x * c - y * s, center.y + x * s + y * c);
    }
    out
}

fn draw_quad(p: &egui::Painter, tex: egui::TextureId, corners: [Pos2; 4], uv: [f32; 4], tint: Color32) {
    let uvs = [Pos2::new(uv[0], uv[1]), Pos2::new(uv[2], uv[1]), Pos2::new(uv[2], uv[3]), Pos2::new(uv[0], uv[3])];
    let mut mesh = egui::epaint::Mesh::with_texture(tex);
    for (pos, uv) in corners.iter().zip(uvs) {
        mesh.vertices.push(egui::epaint::Vertex { pos: *pos, uv, color: tint });
    }
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    p.add(Shape::mesh(mesh));
}

fn text_shape(origin: Pos2, galley: std::sync::Arc<egui::Galley>, ang: f32) -> Shape {
    let mut ts = egui::epaint::TextShape::new(origin, galley, Color32::WHITE);
    ts.angle = ang;
    Shape::Text(ts)
}

impl ClipForge {
    pub(crate) fn preview(&mut self, ui: &mut egui::Ui) {
        let area = ui.available_rect_before_wrap();
        ui.allocate_rect(area, Sense::hover());
        let p = ui.painter_at(area);
        let t = self.tl.p.playhead;
        let dur = self.tl.p.duration();

        // header
        let hdr = Rect::from_min_size(area.min, Vec2::new(area.width(), 24.0));
        p.rect_filled(hdr, 0.0, HEADER);
        p.text(Pos2::new(hdr.left() + 9.0, hdr.center().y), Align2::LEFT_CENTER, "Preview", FontId::proportional(12.0), Color32::from_gray(205));
        p.text(
            Pos2::new(hdr.right() - 8.0, hdr.center().y),
            Align2::RIGHT_CENTER,
            format!("{}  /  {}", Project::timecode(t), Project::timecode(dur)),
            FontId::monospace(12.0),
            Color32::WHITE,
        );

        let transport_h = 34.0;
        let bar_h = 12.0;
        let tr = Rect::from_min_max(Pos2::new(area.left(), area.bottom() - transport_h), area.max);
        let bar = Rect::from_min_max(Pos2::new(area.left() + 12.0, tr.top() - bar_h), Pos2::new(area.right() - 12.0, tr.top()));
        let mon = Rect::from_min_max(Pos2::new(area.left() + 6.0, hdr.bottom() + 4.0), Pos2::new(area.right() - 6.0, bar.top() - 2.0));

        self.monitor(ui, mon);

        // progress bar (tap / geser untuk seek)
        let resp = ui.interact(bar.expand2(Vec2::new(0.0, 6.0)), ui.id().with("seekbar"), Sense::click_and_drag());
        if (resp.dragged() || resp.clicked()) && dur > 0.0 {
            if let Some(pos) = resp.interact_pointer_pos() {
                self.tl.p.playhead = (((pos.x - bar.left()) / bar.width()).clamp(0.0, 1.0) as f64) * dur;
            }
        }
        let by = bar.center().y;
        let track = Rect::from_min_max(Pos2::new(bar.left(), by - 2.0), Pos2::new(bar.right(), by + 2.0));
        p.rect_filled(track, 2.0, Color32::from_gray(52));
        if dur > 0.0 {
            let fx = bar.left() + bar.width() * (t / dur).clamp(0.0, 1.0) as f32;
            p.rect_filled(Rect::from_min_max(track.min, Pos2::new(fx, track.max.y)), 2.0, ACCENT);
            p.circle_filled(Pos2::new(fx, by), 5.0, Color32::WHITE);
            for m in &self.tl.p.markers {
                let mx = bar.left() + bar.width() * (*m / dur).clamp(0.0, 1.0) as f32;
                p.circle_filled(Pos2::new(mx, by), 2.5, MARKER);
            }
        }

        // transport
        let cy = tr.center().y;
        let sz = Vec2::new(32.0, 26.0);
        let mut x = area.center().x - (32.0 * 4.0 + 44.0 + 4.0 * 5.0) / 2.0;
        let mut put = |w: f32| {
            let r = Rect::from_center_size(Pos2::new(x + w / 2.0, cy), Vec2::new(w, sz.y));
            x += w + 5.0;
            r
        };
        let r = put(32.0);
        if glyph_at(ui, r, "tp_start", Glyph::ToStart, false, true).clicked() {
            self.tl.p.playhead = 0.0;
            self.tl.scroll = 0.0;
        }
        let r = put(32.0);
        if glyph_at(ui, r, "tp_back", Glyph::StepBack, false, true).clicked() {
            self.tl.p.playhead = (self.tl.p.playhead - 1.0 / FPS).max(0.0);
        }
        let r = put(44.0);
        let g = if self.playing { Glyph::Pause } else { Glyph::Play };
        if glyph_at(ui, r, "tp_play", g, true, true).clicked() {
            self.toggle_play();
        }
        let r = put(32.0);
        if glyph_at(ui, r, "tp_fwd", Glyph::StepFwd, false, true).clicked() {
            self.tl.p.playhead = (self.tl.p.playhead + 1.0 / FPS).min(dur);
        }
        let r = put(32.0);
        if glyph_at(ui, r, "tp_end", Glyph::ToEnd, false, true).clicked() {
            self.tl.p.playhead = dur;
        }
    }

    fn monitor(&mut self, ui: &mut egui::Ui, mon: Rect) {
        let ratio = self.aspect.ratio();
        let w = (mon.height() * ratio).min(mon.width());
        let h = w / ratio;
        let rect = Rect::from_center_size(mon.center(), Vec2::new(w, h));
        let resp = ui.interact(rect, ui.id().with("monitor"), Sense::click_and_drag());
        let painter = ui.painter_at(mon);
        painter.rect_filled(mon, 3.0, Color32::from_rgb(8, 8, 9));
        painter.rect_filled(rect, 0.0, Color32::BLACK);
        let vp = painter.with_clip_rect(rect);

        let t = self.tl.p.playhead;
        let layers = self.tl.p.visual_layers(t);

        let mut items: Vec<Item> = vec![];
        for &(ti, ci) in &layers {
            let c = &self.tl.p.tracks[ti].clips[ci];
            let lt = c.local(t);
            let adj = c.trans_at(t);
            let tex = match c.kind {
                Kind::Video => {
                    if self.engine.failed(c.id) {
                        self.fb_tex.get(&c.path).map(|h| (h.id(), h.size()))
                    } else {
                        self.layer_tex.get(&c.id).map(|(h, _)| (h.id(), h.size()))
                    }
                }
                Kind::Image => self.fb_tex.get(&c.path).map(|h| (h.id(), h.size())),
                _ => None,
            };
            items.push(Item {
                id: c.id,
                kind: c.kind,
                tex,
                text: c.text.clone(),
                color: c.color,
                font: c.font,
                center: Vec2::new((c.pos_x.value(lt, c.ease) + adj.dx) * rect.width(), (c.pos_y.value(lt, c.ease) + adj.dy) * rect.height()),
                scale: (c.scale.value(lt, c.ease) * adj.scale).max(0.01),
                rot: c.rot.value(lt, c.ease),
                opacity: c.opacity_at(t),
                crop: c.crop,
                flip: (c.flip_h, c.flip_v),
                style: c.style,
                solid: c.solid,
            });
        }

        let sel_id = self.tl.p.selected.and_then(|s| self.tl.p.clip(s)).map(|c| c.id);
        let mut sel_outline: Option<[Pos2; 4]> = None;

        for it in &items {
            if it.opacity <= 0.001 {
                continue;
            }
            let center = rect.center() + it.center;
            let a = (it.opacity * 255.0) as u8;
            let corners = match it.kind {
                Kind::Text if it.solid => {
                    let corners = quad_corners(center, rect.size() * it.scale, it.rot);
                    vp.add(Shape::convex_polygon(corners.to_vec(), Color32::from_rgba_unmultiplied(it.color[0], it.color[1], it.color[2], a), Stroke::NONE));
                    Some(corners)
                }
                Kind::Text => {
                    let px = (it.font * rect.height() * it.scale).max(6.0);
                    let font = FontId::proportional(px);
                    let col = Color32::from_rgba_unmultiplied(it.color[0], it.color[1], it.color[2], a);
                    let galley = vp.layout(it.text.clone(), font.clone(), col, rect.width() * 0.95);
                    let size = galley.size();
                    let half = size / 2.0;
                    let ang = it.rot.to_radians();
                    let (s, co) = ang.sin_cos();
                    let off = Vec2::new(half.x * co - half.y * s, half.x * s + half.y * co);
                    let origin = center - off;
                    let rot_v = |v: Vec2| Vec2::new(v.x * co - v.y * s, v.x * s + v.y * co);
                    if it.style.boxed {
                        let bc = quad_corners(center, size + Vec2::splat(px * 0.5), it.rot);
                        vp.add(Shape::convex_polygon(bc.to_vec(), Color32::from_black_alpha((a as f32 * 0.6) as u8), Stroke::NONE));
                    }
                    if it.style.shadow || it.style.outline {
                        let black = Color32::from_black_alpha((a as f32 * 0.85) as u8);
                        let gb = vp.layout(it.text.clone(), font.clone(), black, rect.width() * 0.95);
                        if it.style.shadow {
                            let d = rot_v(Vec2::splat(px * 0.05 + 1.0));
                            vp.add(text_shape(origin + d, gb.clone(), ang));
                        }
                        if it.style.outline {
                            let d = px * 0.04 + 1.0;
                            for (ox, oy) in [(-d, 0.0), (d, 0.0), (0.0, -d), (0.0, d), (-d, -d), (d, -d), (-d, d), (d, d)] {
                                vp.add(text_shape(origin + rot_v(Vec2::new(ox, oy)), gb.clone(), ang));
                            }
                        }
                    }
                    if it.style.bold {
                        vp.add(text_shape(origin + rot_v(Vec2::new(px * 0.025 + 0.4, 0.0)), galley.clone(), ang));
                    }
                    vp.add(text_shape(origin, galley, ang));
                    Some(quad_corners(center, size, it.rot))
                }
                _ => it.tex.and_then(|(id, [tw, th])| {
                    let fit = (rect.width() / tw as f32).min(rect.height() / th as f32);
                    let full = Vec2::new(tw as f32 * fit * it.scale, th as f32 * fit * it.scale);
                    let [l, t, r, b] = it.crop;
                    let vis = Vec2::new(full.x * (1.0 - l - r), full.y * (1.0 - t - b));
                    if vis.x < 1.0 || vis.y < 1.0 {
                        return None;
                    }
                    let (s, co) = it.rot.to_radians().sin_cos();
                    let o = Vec2::new((l - r) / 2.0 * full.x, (t - b) / 2.0 * full.y);
                    let o = Vec2::new(o.x * co - o.y * s, o.x * s + o.y * co);
                    let corners = quad_corners(center + o, vis, it.rot);
                    let (u0, u1) = if it.flip.0 { (1.0 - l, r) } else { (l, 1.0 - r) };
                    let (v0, v1) = if it.flip.1 { (1.0 - t, b) } else { (t, 1.0 - b) };
                    draw_quad(&vp, id, corners, [u0, v0, u1, v1], Color32::from_white_alpha(a));
                    Some(corners)
                }),
            };
            if Some(it.id) == sel_id {
                sel_outline = corners;
            }
        }

        if items.is_empty() {
            let msg = if self.tl.p.duration() > 0.0 { "" } else { "Import media, lalu tap media untuk menaruhnya di timeline" };
            vp.text(rect.center(), Align2::CENTER_CENTER, msg, FontId::proportional(12.0), Color32::from_gray(100));
        } else if items.iter().all(|i| i.tex.is_none() && i.kind != Kind::Text) {
            vp.text(rect.center(), Align2::CENTER_CENTER, "Memuat frame...", FontId::proportional(12.0), Color32::from_gray(110));
        }

        // panduan
        if self.safe {
            let a = Stroke::new(1.0, Color32::from_white_alpha(110));
            painter.rect_stroke(rect.shrink2(Vec2::new(rect.width() * 0.05, rect.height() * 0.05)), 0.0, a);
            painter.rect_stroke(rect.shrink2(Vec2::new(rect.width() * 0.1, rect.height() * 0.1)), 0.0, Stroke::new(1.0, Color32::from_white_alpha(60)));
            painter.text(
                rect.right_bottom() - Vec2::new(rect.width() * 0.05 + 4.0, rect.height() * 0.05 + 2.0),
                Align2::RIGHT_BOTTOM,
                "Area aman",
                FontId::proportional(9.5),
                Color32::from_white_alpha(170),
            );
        }
        if self.grid {
            let s = Stroke::new(1.0, Color32::from_white_alpha(45));
            for f in [1.0f32 / 3.0, 2.0 / 3.0] {
                painter.line_segment([Pos2::new(rect.left() + rect.width() * f, rect.top()), Pos2::new(rect.left() + rect.width() * f, rect.bottom())], s);
                painter.line_segment([Pos2::new(rect.left(), rect.top() + rect.height() * f), Pos2::new(rect.right(), rect.top() + rect.height() * f)], s);
            }
        }
        if let Some(c) = sel_outline {
            for i in 0..4 {
                vp.line_segment([c[i], c[(i + 1) % 4]], Stroke::new(1.5, ACCENT));
            }
        }
        painter.text(rect.left_top() + Vec2::new(6.0, 4.0), Align2::LEFT_TOP, self.aspect.label(), FontId::proportional(10.0), Color32::from_white_alpha(140));
        painter.rect_stroke(rect, 0.0, Stroke::new(1.0, Color32::from_gray(55)));

        // geser / skala layer terpilih langsung di monitor
        if let Some(sel) = self.tl.p.selected {
            let active = layers.contains(&sel);
            let movable = self.tl.p.clip(sel).map_or(false, |c| c.kind != Kind::Audio) && !self.tl.p.is_locked(sel.0);
            if active && movable {
                if resp.drag_started() {
                    self.tl.p.push_undo();
                }
                let pinch = ui.input(|i| i.zoom_delta());
                let over = ui.input(|i| i.pointer.hover_pos()).map_or(false, |p| rect.contains(p));
                let d = if resp.dragged() { resp.drag_delta() } else { Vec2::ZERO };
                let zoomed = (pinch - 1.0).abs() > 1e-4 && over;
                if d != Vec2::ZERO || zoomed {
                    let c = &mut self.tl.p.tracks[sel.0].clips[sel.1];
                    let lt = c.local(t).clamp(0.0, c.len);
                    let ease = c.ease;
                    if d != Vec2::ZERO {
                        let nx = c.pos_x.value(lt, ease) + d.x / rect.width();
                        let ny = c.pos_y.value(lt, ease) + d.y / rect.height();
                        c.pos_x.set_at(lt, nx);
                        c.pos_y.set_at(lt, ny);
                    }
                    if zoomed {
                        let ns = (c.scale.value(lt, ease) * pinch).clamp(0.05, 8.0);
                        c.scale.set_at(lt, ns);
                    }
                }
            }
        }
    }
}
