mod browser;
mod decoder;
mod model;
mod platform;
mod theme;
mod timeline;

use browser::Browser;
use decoder::{Engine, Fx, LayerReq};
use egui::{
    Align2, Color32, FontId, Frame, Margin, Pos2, Rect, RichText, ScrollArea, Sense, Shape, Stroke,
    TextureHandle, TextureOptions, Vec2,
};
use model::{Anim, Clip, Kind, MediaItem, Project, FPS};
use platform::{AudioClip, VideoReq};
use std::collections::{HashMap, HashSet};
use std::time::Duration;
use theme::*;
use timeline::Timeline;

#[derive(Clone, Copy, PartialEq)]
enum Drawer {
    Media,
    Edit,
    Closed,
}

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
}

pub struct ClipForge {
    tl: Timeline,
    media: Vec<MediaItem>,
    browser: Browser,
    playing: bool,
    drawer: Drawer,
    status: String,
    status_until: f64,
    last_immersive: f64,
    engine: Engine,
    layer_tex: HashMap<u64, (TextureHandle, u64)>,
    fb_tex: HashMap<String, TextureHandle>,
    fb_req: HashMap<String, i64>,
    editing_text: bool,
    shift: bool,
}

fn quad_corners(center: Pos2, size: Vec2, rot_deg: f32) -> [Pos2; 4] {
    let (s, c) = rot_deg.to_radians().sin_cos();
    let (hw, hh) = (size.x / 2.0, size.y / 2.0);
    let pts = [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)];
    let mut out = [Pos2::ZERO; 4];
    for (i, (x, y)) in pts.iter().enumerate() {
        out[i] = Pos2::new(center.x + x * c - y * s, center.y + x * s + y * c);
    }
    out
}

fn draw_quad(p: &egui::Painter, tex: egui::TextureId, corners: [Pos2; 4], tint: Color32) {
    let uvs = [Pos2::new(0.0, 0.0), Pos2::new(1.0, 0.0), Pos2::new(1.0, 1.0), Pos2::new(0.0, 1.0)];
    let mut mesh = egui::epaint::Mesh::with_texture(tex);
    for (pos, uv) in corners.iter().zip(uvs) {
        mesh.vertices.push(egui::epaint::Vertex { pos: *pos, uv, color: tint });
    }
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    p.add(Shape::mesh(mesh));
}

fn fmt_dur(d: f64) -> String {
    let s = d.round() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Baris properti beranimasi: nilai, tombol keyframe. Mengembalikan (mulai_edit, berubah).
fn anim_row(
    ui: &mut egui::Ui,
    label: &str,
    a: &mut Anim,
    lt: f64,
    ease: bool,
    mul: f32,
    range: std::ops::RangeInclusive<f32>,
    speed: f64,
    suffix: &str,
) -> (bool, bool) {
    let mut began = false;
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.add_sized([62.0, 20.0], egui::Label::new(label));
        let mut v = a.value(lt, ease) * mul;
        let r = ui.add(egui::DragValue::new(&mut v).speed(speed).range(range).suffix(suffix));
        began |= r.drag_started() || r.gained_focus();
        if r.changed() {
            a.set_at(lt, v / mul);
            changed = true;
        }
        // tombol keyframe (belah ketupat)
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(26.0, 24.0), Sense::click());
        let has = a.key_at(lt).is_some();
        let c = rect.center();
        let pts = vec![
            Pos2::new(c.x, c.y - 7.0),
            Pos2::new(c.x + 7.0, c.y),
            Pos2::new(c.x, c.y + 7.0),
            Pos2::new(c.x - 7.0, c.y),
        ];
        let fill = if has { Color32::from_rgb(255, 214, 80) } else if a.animated() { Color32::from_gray(90) } else { Color32::from_gray(55) };
        ui.painter().add(Shape::convex_polygon(pts, fill, Stroke::new(1.0, Color32::from_gray(140))));
        if resp.clicked() {
            began = true;
            a.toggle_key(lt, ease);
            changed = true;
        }
    });
    (began, changed)
}

fn plain_row(
    ui: &mut egui::Ui,
    label: &str,
    v: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    speed: f64,
    suffix: &str,
) -> (bool, bool) {
    let mut began = false;
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.add_sized([62.0, 20.0], egui::Label::new(label));
        let r = ui.add(egui::DragValue::new(v).speed(speed).range(range).suffix(suffix));
        began |= r.drag_started() || r.gained_focus();
        changed |= r.changed();
    });
    (began, changed)
}

impl ClipForge {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::apply(&cc.egui_ctx);
        platform::set_immersive();
        platform::av_init(&cc.egui_ctx);
        Self {
            tl: Timeline::new(),
            media: vec![],
            browser: Browser::new(),
            playing: false,
            drawer: Drawer::Media,
            status: String::new(),
            status_until: 0.0,
            last_immersive: 0.0,
            engine: Engine::start(),
            layer_tex: HashMap::new(),
            fb_tex: HashMap::new(),
            fb_req: HashMap::new(),
            editing_text: false,
            shift: false,
        }
    }

    fn say(&mut self, ctx: &egui::Context, msg: String) {
        self.status = msg;
        self.status_until = ctx.input(|i| i.time) + 3.0;
    }

    fn toggle_play(&mut self) {
        let dur = self.tl.p.duration();
        if dur <= 0.0 {
            return;
        }
        if !self.playing && self.tl.p.playhead >= dur - 0.01 {
            self.tl.p.playhead = 0.0;
        }
        self.playing = !self.playing;
    }

    fn clip_fx(c: &Clip) -> Fx {
        Fx { brightness: c.bright, contrast: c.contrast, saturation: c.sat }
    }

    /// Hubungkan timeline ke decoder native, decoder cadangan (gambar), dan pemutar audio.
    fn pump_av(&mut self, ctx: &egui::Context) {
        // frame dari jalur cadangan (gambar / video yang gagal di decoder native)
        for f in platform::video_take() {
            let img = egui::ColorImage::from_rgba_unmultiplied(f.size, &f.rgba);
            match self.fb_tex.get_mut(&f.path) {
                Some(t) => t.set(img, TextureOptions::LINEAR),
                None => {
                    let h = ctx.load_texture(format!("fb:{}", f.path), img, TextureOptions::LINEAR);
                    self.fb_tex.insert(f.path, h);
                }
            }
        }

        let t = self.tl.p.playhead;
        let layers = self.tl.p.visual_layers(t);
        let mut reqs: Vec<LayerReq> = vec![];
        let mut keep: HashSet<u64> = HashSet::new();

        for &(ti, ci) in &layers {
            let c = &self.tl.p.tracks[ti].clips[ci];
            keep.insert(c.id);
            match c.kind {
                Kind::Video => {
                    let st = c.src_time(t);
                    if self.engine.failed(c.id) {
                        let q = (st * FPS).round() as i64;
                        if self.fb_req.get(&c.path) != Some(&q) {
                            self.fb_req.insert(c.path.clone(), q);
                            platform::video_request(VideoReq { path: c.path.clone(), image: false, t: st });
                        }
                    } else {
                        reqs.push(LayerReq {
                            key: c.id,
                            path: c.path.clone(),
                            t: st,
                            playing: self.playing,
                            fx: Self::clip_fx(c),
                        });
                        if let Some(fr) = self.engine.frame_for(c.id, st) {
                            let need = self.layer_tex.get(&c.id).map_or(true, |(_, s)| *s != fr.serial);
                            if need {
                                let img = egui::ColorImage::from_rgba_unmultiplied([fr.w, fr.h], &fr.rgba);
                                match self.layer_tex.get_mut(&c.id) {
                                    Some((h, s)) => {
                                        h.set(img, TextureOptions::LINEAR);
                                        *s = fr.serial;
                                    }
                                    None => {
                                        let h = ctx.load_texture(format!("layer{}", c.id), img, TextureOptions::LINEAR);
                                        self.layer_tex.insert(c.id, (h, fr.serial));
                                    }
                                }
                            }
                        }
                    }
                }
                Kind::Image => {
                    if !self.fb_req.contains_key(&c.path) {
                        self.fb_req.insert(c.path.clone(), 0);
                        platform::video_request(VideoReq { path: c.path.clone(), image: true, t: 0.0 });
                    }
                }
                _ => {}
            }
        }

        // siapkan decoder untuk clip yang akan mulai < 1,5 detik lagi (potongan tidak tersendat)
        for (ti, ci) in self.tl.p.upcoming_visuals(t, 1.5) {
            let c = &self.tl.p.tracks[ti].clips[ci];
            if keep.contains(&c.id) || self.engine.failed(c.id) {
                continue;
            }
            keep.insert(c.id);
            reqs.push(LayerReq {
                key: c.id,
                path: c.path.clone(),
                t: c.src_time(c.start),
                playing: false,
                fx: Self::clip_fx(c),
            });
        }
        reqs.truncate(5);
        self.engine.set_layers(reqs);
        self.layer_tex.retain(|k, _| keep.contains(k));

        // audio: clip aktif + yang mulai < 1 detik lagi
        let mut ac: Vec<AudioClip> = vec![];
        for tr in self.tl.p.tracks.iter().filter(|tr| tr.audio && !tr.off) {
            for c in &tr.clips {
                let volume = c.volume_at(t);
                if c.contains(t) {
                    ac.push(AudioClip { id: c.id, path: c.path.clone(), pos: c.src_time(t), volume, speed: c.speed });
                } else if c.start > t && c.start - t < 1.0 {
                    ac.push(AudioClip { id: c.id, path: c.path.clone(), pos: -(c.start - t), volume, speed: c.speed });
                }
            }
        }
        platform::audio_sync(self.playing, ac);
    }

    // ---------------- UI ----------------

    fn top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("top")
            .exact_height(38.0)
            .frame(Frame::none().fill(HEADER).inner_margin(Margin::symmetric(8.0, 4.0)))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(RichText::new("CLIP FORGE").strong().size(14.0).color(ACCENT));
                    ui.separator();
                    if ui.selectable_label(self.drawer == Drawer::Media, "Media").clicked() {
                        self.drawer = if self.drawer == Drawer::Media { Drawer::Closed } else { Drawer::Media };
                    }
                    if ui.selectable_label(self.drawer == Drawer::Edit, "Edit").clicked() {
                        self.drawer = if self.drawer == Drawer::Edit { Drawer::Closed } else { Drawer::Edit };
                    }
                    ui.separator();
                    if primary_button(ui, "+ Import").clicked() {
                        self.browser.open();
                    }
                    if ui.button("+ Teks").clicked() {
                        self.tl.p.add_text();
                        self.drawer = Drawer::Edit;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.monospace(Project::timecode(self.tl.p.duration()));
                        if !self.status.is_empty() {
                            ui.separator();
                            ui.label(RichText::new(&self.status).color(Color32::from_rgb(255, 210, 90)));
                        }
                    });
                });
            });
    }

    fn drawer_panel(&mut self, ctx: &egui::Context) {
        if self.drawer == Drawer::Closed {
            return;
        }
        let w = (ctx.screen_rect().width() * 0.28).clamp(210.0, 300.0);
        egui::SidePanel::left("drawer")
            .exact_width(w)
            .resizable(false)
            .frame(Frame::none().fill(PANEL).inner_margin(Margin::same(8.0)))
            .show(ctx, |ui| match self.drawer {
                Drawer::Media => self.media_ui(ui),
                Drawer::Edit => self.inspector_ui(ui),
                Drawer::Closed => {}
            });
    }

    fn media_ui(&mut self, ui: &mut egui::Ui) {
        panel_title(ui, "MEDIA");
        if self.media.is_empty() {
            ui.add_space(6.0);
            ui.weak("Belum ada media.");
            ui.weak("Tap + Import di atas.");
        }
        let mut add: Option<usize> = None;
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (i, m) in self.media.iter().enumerate() {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::hover());
                let add_rect = Rect::from_min_size(Pos2::new(rect.right() - 42.0, rect.top()), Vec2::new(42.0, 40.0));
                let add_resp = ui.interact(add_rect, ui.id().with(("add", i)), Sense::click());
                let p = ui.painter_at(rect);
                p.rect_filled(rect, 6.0, Color32::from_gray(44));
                p.rect_filled(Rect::from_min_size(rect.left_top(), Vec2::new(5.0, rect.height())), 2.0, kind_color(m.kind));
                let text_clip = Rect::from_min_max(rect.min, Pos2::new(add_rect.left() - 2.0, rect.max.y));
                let tp = p.with_clip_rect(text_clip);
                tp.text(Pos2::new(rect.left() + 13.0, rect.top() + 13.0), Align2::LEFT_CENTER, &m.name, FontId::proportional(12.5), Color32::WHITE);
                let sub = if m.kind == Kind::Image {
                    "Gambar".to_string()
                } else {
                    format!("{}  {}", m.kind.label(), fmt_dur(m.duration))
                };
                tp.text(Pos2::new(rect.left() + 13.0, rect.top() + 29.0), Align2::LEFT_CENTER, sub, FontId::proportional(10.0), TEXT_DIM);
                let br = add_rect.shrink2(Vec2::new(5.0, 6.0));
                let col = if add_resp.is_pointer_button_down_on() { Color32::from_rgb(30, 100, 180) } else { ACCENT };
                p.rect_filled(br, 6.0, col);
                p.text(br.center(), Align2::CENTER_CENTER, "+", FontId::proportional(18.0), Color32::WHITE);
                if add_resp.clicked() {
                    add = Some(i);
                }
                ui.add_space(3.0);
            }
        });
        if let Some(i) = add {
            let m = self.media[i].clone();
            self.tl.p.add_media(&m);
        }
    }

    fn inspector_ui(&mut self, ui: &mut egui::Ui) {
        panel_title(ui, "EFFECT CONTROLS");
        let Some(sel) = self.tl.p.selected else {
            ui.add_space(6.0);
            ui.weak("Tap sebuah clip di timeline");
            ui.weak("untuk mengedit propertinya.");
            return;
        };
        let Some(orig) = self.tl.p.clip(sel).cloned() else { return };
        let mut c = orig;
        let lt = c.local(self.tl.p.playhead).clamp(0.0, c.len);
        let ease = c.ease;
        let mut began = false;
        let mut changed = false;
        let mut open_text = false;

        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.label(RichText::new(if c.kind == Kind::Text { "Teks" } else { c.name.as_str() }).strong());
            ui.label(RichText::new(c.kind.label()).small().color(kind_color(c.kind)));
            if c.link != 0 {
                ui.label(RichText::new("Video + audio terhubung").small().color(TEXT_DIM));
            }
            ui.add_space(4.0);

            if c.kind == Kind::Text {
                egui::CollapsingHeader::new("Teks").default_open(true).show(ui, |ui| {
                    ui.label(RichText::new(&c.text).size(13.0));
                    if ui.button("Ubah teks...").clicked() {
                        open_text = true;
                    }
                    let (b, ch) = plain_row(ui, "Ukuran", &mut c.font, 0.03..=0.5, 0.002, "");
                    began |= b;
                    changed |= ch;
                    ui.horizontal(|ui| {
                        ui.add_sized([62.0, 20.0], egui::Label::new("Warna"));
                        let r = ui.color_edit_button_srgb(&mut c.color);
                        began |= r.drag_started() || r.clicked();
                        changed |= r.changed();
                    });
                });
            }

            if c.kind != Kind::Audio {
                egui::CollapsingHeader::new("Transform").default_open(true).show(ui, |ui| {
                    ui.label(RichText::new("Tap belah ketupat untuk keyframe").small().color(TEXT_DIM));
                    let (b, ch) = anim_row(ui, "Posisi X", &mut c.pos_x, lt, ease, 100.0, -200.0..=200.0, 0.5, " %");
                    began |= b;
                    changed |= ch;
                    let (b, ch) = anim_row(ui, "Posisi Y", &mut c.pos_y, lt, ease, 100.0, -200.0..=200.0, 0.5, " %");
                    began |= b;
                    changed |= ch;
                    let (b, ch) = anim_row(ui, "Skala", &mut c.scale, lt, ease, 100.0, 5.0..=800.0, 1.0, " %");
                    began |= b;
                    changed |= ch;
                    let (b, ch) = anim_row(ui, "Rotasi", &mut c.rot, lt, ease, 1.0, -720.0..=720.0, 0.5, " °");
                    began |= b;
                    changed |= ch;
                    let (b, ch) = anim_row(ui, "Opacity", &mut c.opacity, lt, ease, 100.0, 0.0..=100.0, 0.5, " %");
                    began |= b;
                    changed |= ch;
                    let r = ui.checkbox(&mut c.ease, "Ease (gerakan halus)");
                    began |= r.clicked();
                    changed |= r.changed();
                });
            }

            egui::CollapsingHeader::new("Waktu").default_open(true).show(ui, |ui| {
                let mut st = c.start as f32;
                let (b, ch) = plain_row(ui, "Mulai", &mut st, 0.0..=36000.0, 0.05, " s");
                began |= b;
                if ch {
                    c.start = st as f64;
                    changed = true;
                }
                let max = (c.max_len().min(36000.0)) as f32;
                let mut len = c.len as f32;
                let (b, ch) = plain_row(ui, "Durasi", &mut len, 0.1..=max.max(0.1), 0.05, " s");
                began |= b;
                if ch {
                    c.len = len as f64;
                    changed = true;
                }
                if c.kind == Kind::Video || c.kind == Kind::Audio {
                    let mut sp = c.speed;
                    let (b, ch) = plain_row(ui, "Kecepatan", &mut sp, 0.25..=4.0, 0.01, " x");
                    began |= b;
                    if ch {
                        c.set_speed(sp);
                        changed = true;
                    }
                }
                let (b, ch) = plain_row(ui, "Fade in", &mut c.fade_in, 0.0..=5.0, 0.05, " s");
                began |= b;
                changed |= ch;
                let (b, ch) = plain_row(ui, "Fade out", &mut c.fade_out, 0.0..=5.0, 0.05, " s");
                began |= b;
                changed |= ch;
            });

            if c.kind == Kind::Audio || c.kind == Kind::Video {
                egui::CollapsingHeader::new("Audio").default_open(c.kind == Kind::Audio).show(ui, |ui| {
                    let (b, ch) = plain_row(ui, "Volume", &mut c.volume, 0.0..=1.0, 0.01, "");
                    began |= b;
                    changed |= ch;
                    ui.label(RichText::new("Volume video diatur di klip audio (A1)").small().color(TEXT_DIM));
                });
            }

            if c.kind == Kind::Video || c.kind == Kind::Image {
                egui::CollapsingHeader::new("Warna").default_open(false).show(ui, |ui| {
                    let (b, ch) = plain_row(ui, "Brightness", &mut c.bright, -1.0..=1.0, 0.01, "");
                    began |= b;
                    changed |= ch;
                    let (b, ch) = plain_row(ui, "Contrast", &mut c.contrast, 0.0..=2.0, 0.01, "");
                    began |= b;
                    changed |= ch;
                    let (b, ch) = plain_row(ui, "Saturasi", &mut c.sat, 0.0..=2.0, 0.01, "");
                    began |= b;
                    changed |= ch;
                    if ui.button("Reset warna").clicked() {
                        c.bright = 0.0;
                        c.contrast = 1.0;
                        c.sat = 1.0;
                        began = true;
                        changed = true;
                    }
                    if c.kind == Kind::Image {
                        ui.label(RichText::new("Koreksi warna gambar belum aktif").small().color(TEXT_DIM));
                    }
                });
            }
        });

        if began {
            self.tl.p.push_undo();
        }
        if changed {
            self.tl.p.tracks[sel.0].clips[sel.1] = c;
        }
        if open_text {
            self.tl.p.push_undo();
            self.editing_text = true;
        }
    }

    /// Keyboard layar sederhana (jalan di semua HP, tidak bergantung pada IME Android).
    fn text_window(&mut self, ctx: &egui::Context) {
        if !self.editing_text {
            return;
        }
        let Some(sel) = self.tl.p.selected else {
            self.editing_text = false;
            return;
        };
        let mut done = false;
        let kw = (ctx.screen_rect().width() * 0.62 / 10.0 - 4.0).clamp(24.0, 54.0);
        let mut shift = self.shift;
        egui::Window::new("Ubah teks")
            .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -4.0))
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                let Some(c) = self.tl.p.tracks.get_mut(sel.0).and_then(|t| t.clips.get_mut(sel.1)) else {
                    done = true;
                    return;
                };
                ui.label(RichText::new(if c.text.is_empty() { "(kosong)" } else { c.text.as_str() }).size(15.0));
                ui.add_space(2.0);
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                for row in ["1234567890", "qwertyuiop", "asdfghjkl", "zxcvbnm"] {
                    ui.horizontal(|ui| {
                        for ch in row.chars() {
                            let s = if shift { ch.to_uppercase().to_string() } else { ch.to_string() };
                            if ui.add_sized([kw, 30.0], egui::Button::new(s.as_str())).clicked() {
                                c.text.push_str(&s);
                                if shift {
                                    shift = false;
                                }
                            }
                        }
                    });
                }
                ui.horizontal(|ui| {
                    if ui.add_sized([kw * 1.5, 30.0], egui::SelectableLabel::new(shift, "Shift")).clicked() {
                        shift = !shift;
                    }
                    for s in [".", ",", "!", "?", "-", ":"] {
                        if ui.add_sized([kw * 0.8, 30.0], egui::Button::new(s)).clicked() {
                            c.text.push_str(s);
                        }
                    }
                    if ui.add_sized([kw * 2.2, 30.0], egui::Button::new("Spasi")).clicked() {
                        c.text.push(' ');
                    }
                    if ui.add_sized([kw * 1.5, 30.0], egui::Button::new("Hapus")).clicked() {
                        c.text.pop();
                    }
                    if ui.add_sized([kw * 1.5, 30.0], egui::Button::new("Baris")).clicked() {
                        c.text.push('\n');
                    }
                    if ui.add_sized([kw * 1.5, 30.0], egui::Button::new(RichText::new("Selesai").color(ACCENT))).clicked() {
                        done = true;
                    }
                });
            });
        self.shift = shift;
        if done {
            self.editing_text = false;
        }
    }

    fn monitor(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(Frame::none().fill(BG).inner_margin(Margin::same(6.0)))
            .show(ctx, |ui| {
                let avail = ui.available_size();
                let w = (avail.y * 16.0 / 9.0).min(avail.x);
                let h = w * 9.0 / 16.0;
                let (area, _) = ui.allocate_exact_size(avail, Sense::hover());
                let rect = Rect::from_center_size(area.center(), Vec2::new(w, h));
                let resp = ui.interact(rect, ui.id().with("monitor"), Sense::click_and_drag());
                let painter = ui.painter_at(area);
                painter.rect_filled(rect, 4.0, Color32::BLACK);
                let vp = painter.with_clip_rect(rect);

                let t = self.tl.p.playhead;
                let layers = self.tl.p.visual_layers(t);

                // kumpulkan data layer (milik sendiri) agar tidak menahan pinjaman ke self
                let mut items: Vec<Item> = vec![];
                for &(ti, ci) in &layers {
                    let c = &self.tl.p.tracks[ti].clips[ci];
                    let lt = c.local(t);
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
                        center: Vec2::new(c.pos_x.value(lt, c.ease) * rect.width(), c.pos_y.value(lt, c.ease) * rect.height()),
                        scale: c.scale.value(lt, c.ease).max(0.01),
                        rot: c.rot.value(lt, c.ease),
                        opacity: c.opacity_at(t),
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
                        Kind::Text => {
                            let font = FontId::proportional((it.font * rect.height() * it.scale).max(6.0));
                            let col = Color32::from_rgba_unmultiplied(it.color[0], it.color[1], it.color[2], a);
                            let galley = vp.layout(it.text.clone(), font, col, rect.width() * 0.95);
                            let half = galley.size() / 2.0;
                            let ang = it.rot.to_radians();
                            let (s, co) = ang.sin_cos();
                            let off = Vec2::new(half.x * co - half.y * s, half.x * s + half.y * co);
                            let size = galley.size();
                            let mut ts = egui::epaint::TextShape::new(center - off, galley, col);
                            ts.angle = ang;
                            vp.add(Shape::Text(ts));
                            Some(quad_corners(center, size, it.rot))
                        }
                        _ => it.tex.map(|(id, [tw, th])| {
                            let fit = (rect.width() / tw as f32).min(rect.height() / th as f32);
                            let size = Vec2::new(tw as f32 * fit * it.scale, th as f32 * fit * it.scale);
                            let corners = quad_corners(center, size, it.rot);
                            draw_quad(&vp, id, corners, Color32::from_white_alpha(a));
                            corners
                        }),
                    };
                    if Some(it.id) == sel_id {
                        sel_outline = corners;
                    }
                }

                if items.is_empty() {
                    let msg = if self.tl.p.duration() > 0.0 { "" } else { "Import media, lalu tap + untuk menaruhnya di timeline" };
                    vp.text(rect.center(), Align2::CENTER_CENTER, msg, FontId::proportional(12.0), Color32::from_gray(100));
                } else if items.iter().all(|i| i.tex.is_none() && i.kind != Kind::Text) {
                    vp.text(rect.center(), Align2::CENTER_CENTER, "Memuat frame...", FontId::proportional(12.0), Color32::from_gray(110));
                }

                if let Some(c) = sel_outline {
                    for i in 0..4 {
                        vp.line_segment([c[i], c[(i + 1) % 4]], Stroke::new(1.5, ACCENT));
                    }
                }

                vp.text(
                    rect.left_bottom() + Vec2::new(8.0, -6.0),
                    Align2::LEFT_BOTTOM,
                    format!("{} / {}", Project::timecode(t), Project::timecode(self.tl.p.duration())),
                    FontId::monospace(11.0),
                    Color32::from_white_alpha(170),
                );
                painter.rect_stroke(rect, 4.0, Stroke::new(1.0, Color32::from_gray(55)));

                // gerakkan / skala layer terpilih langsung di monitor (otomatis jadi keyframe bila sudah dianimasi)
                if let Some(sel) = self.tl.p.selected {
                    let active = layers.contains(&sel);
                    let movable = self.tl.p.clip(sel).map_or(false, |c| c.kind != Kind::Audio);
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
            });
    }
}

impl eframe::App for ClipForge {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = ctx.input(|i| i.time);

        if now - self.last_immersive > 1.0 {
            platform::set_immersive();
            self.last_immersive = now;
        }
        ctx.request_repaint_after(Duration::from_millis(1000));

        if !self.status.is_empty() && now > self.status_until {
            self.status.clear();
        }

        // jam playback: playhead maju sesuai waktu nyata (audio dan video mengikuti)
        if self.playing {
            let dt = ctx.input(|i| i.stable_dt) as f64;
            self.tl.p.playhead += dt;
            let dur = self.tl.p.duration();
            if self.tl.p.playhead >= dur {
                self.tl.p.playhead = dur;
                self.playing = false;
            }
            self.tl.follow_playhead();
            ctx.request_repaint();
        }

        if !ctx.wants_keyboard_input() && !self.editing_text {
            if ctx.input(|i| i.key_pressed(egui::Key::Space)) {
                self.toggle_play();
            }
            if ctx.input(|i| i.key_pressed(egui::Key::C)) {
                self.tl.p.split_at_playhead();
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace)) {
                self.tl.p.delete_selected();
            }
        }

        self.top_bar(ctx);

        let tl_h = (ctx.screen_rect().height() * 0.42).max(170.0);
        let mut playing = self.playing;
        egui::TopBottomPanel::bottom("timeline")
            .exact_height(tl_h)
            .resizable(false)
            .frame(Frame::none().fill(BG).inner_margin(Margin::same(5.0)))
            .show(ctx, |ui| self.tl.ui(ui, &mut playing));
        self.playing = playing;

        self.drawer_panel(ctx);
        self.pump_av(ctx);
        self.monitor(ctx);
        self.text_window(ctx);

        if let Some(msg) = self.browser.ui(ctx, &mut self.media) {
            self.say(ctx, msg);
        }
    }
}

fn run(options: eframe::NativeOptions) -> eframe::Result {
    eframe::run_native("Clip Forge", options, Box::new(|cc| Ok(Box::new(ClipForge::new(cc)))))
}

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    use winit::platform::android::EventLoopBuilderExtAndroid;

    android_logger::init_once(
        android_logger::Config::default().with_max_level(log::LevelFilter::Info),
    );
    platform::init(app.clone());
    let mut options = eframe::NativeOptions::default();
    options.event_loop_builder = Some(Box::new(move |builder| {
        builder.with_android_app(app);
    }));
    run(options).unwrap();
}

#[cfg(not(target_os = "android"))]
pub fn run_desktop() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1280.0, 720.0]),
        ..Default::default()
    };
    run(options)
}
