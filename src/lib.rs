mod browser;
mod decoder;
mod grade;
mod inspector;
mod model;
mod platform;
mod pool;
mod preview;
mod scopes;
mod theme;
mod timeline;
mod widgets;

use browser::Browser;
use decoder::{Engine, Fx, LayerReq};
use egui::{Align2, Color32, Frame, Margin, RichText, TextureHandle, TextureOptions, Vec2};
use model::{Kind, MediaItem, Project, FPS};
use platform::{AudioClip, VideoReq};
use std::collections::{HashMap, HashSet};
use std::time::Duration;
use theme::*;
use timeline::Timeline;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum PoolTab {
    Media,
    Text,
    Solid,
    Looks,
    Trans,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum InsTab {
    Video,
    Audio,
    Color,
    Effects,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Aspect {
    W16x9,
    V9x16,
    Square,
    P4x5,
    W21x9,
}

impl Aspect {
    pub const ALL: [Aspect; 5] = [Aspect::W16x9, Aspect::V9x16, Aspect::Square, Aspect::P4x5, Aspect::W21x9];
    pub fn ratio(self) -> f32 {
        match self {
            Aspect::W16x9 => 16.0 / 9.0,
            Aspect::V9x16 => 9.0 / 16.0,
            Aspect::Square => 1.0,
            Aspect::P4x5 => 4.0 / 5.0,
            Aspect::W21x9 => 21.0 / 9.0,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Aspect::W16x9 => "16:9",
            Aspect::V9x16 => "9:16",
            Aspect::Square => "1:1",
            Aspect::P4x5 => "4:5",
            Aspect::W21x9 => "21:9",
        }
    }
    /// Resolusi keluaran (sisi pendek 720).
    pub fn size(self) -> (u32, u32) {
        let r = self.ratio();
        if r >= 1.0 {
            (((720.0 * r) / 2.0).round() as u32 * 2, 720)
        } else {
            (720, ((720.0 / r) / 2.0).round() as u32 * 2)
        }
    }
}

/// Data scopes dari frame video terakhir.
pub(crate) struct ScopeData {
    serial: u64,
    hist: scopes::Hist,
    grid: Vec<u32>,
    max: u32,
}

pub struct ClipForge {
    tl: Timeline,
    media: Vec<MediaItem>,
    browser: Browser,
    playing: bool,
    pool_open: bool,
    ins_open: bool,
    pool_tab: PoolTab,
    ins: InsTab,
    aspect: Aspect,
    safe: bool,
    grid: bool,
    scopes: bool,
    scope: Option<ScopeData>,
    export_open: bool,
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
            pool_open: true,
            ins_open: true,
            pool_tab: PoolTab::Media,
            ins: InsTab::Video,
            aspect: Aspect::W16x9,
            safe: false,
            grid: false,
            scopes: false,
            scope: None,
            export_open: false,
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

    pub(crate) fn say(&mut self, ctx: &egui::Context, msg: String) {
        self.status = msg;
        self.status_until = ctx.input(|i| i.time) + 3.0;
    }

    pub(crate) fn toggle_play(&mut self) {
        let dur = self.tl.p.duration();
        if dur <= 0.0 {
            return;
        }
        if !self.playing && self.tl.p.playhead >= dur - 0.01 {
            self.tl.p.playhead = 0.0;
        }
        self.playing = !self.playing;
    }

    fn clip_fx(c: &model::Clip) -> Fx {
        c.grade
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
        let mut top_frame: Option<std::sync::Arc<decoder::Frame>> = None;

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
                            playing: self.playing && !c.freeze,
                            fx: Self::clip_fx(c),
                        });
                        if let Some(fr) = self.engine.frame_for(c.id, st) {
                            top_frame = Some(fr.clone());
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

        // scopes dihitung hanya saat panel scopes dibuka dan frame berganti
        if self.scopes {
            match top_frame {
                Some(fr) => {
                    if self.scope.as_ref().map_or(true, |s| s.serial != fr.serial) {
                        let hist = scopes::histogram(&fr.rgba);
                        let (grid, max) = scopes::waveform(&fr.rgba, fr.w, fr.h, inspector::SCOPE_COLS, inspector::SCOPE_ROWS);
                        self.scope = Some(ScopeData { serial: fr.serial, hist, grid, max });
                    }
                }
                None => self.scope = None,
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

        // audio: clip aktif + yang mulai < 1 detik lagi (mute / solo ikut dihitung)
        let mut ac: Vec<AudioClip> = vec![];
        for (ti, tr) in self.tl.p.tracks.iter().enumerate() {
            if !tr.audio || !self.tl.p.audible(ti) {
                continue;
            }
            for c in &tr.clips {
                let volume = c.volume_at(t);
                if c.contains(t) {
                    ac.push(AudioClip { id: c.id, path: c.path.clone(), pos: c.src_time(t), volume, pan: c.pan, speed: c.speed });
                } else if c.start > t && c.start - t < 1.0 {
                    ac.push(AudioClip { id: c.id, path: c.path.clone(), pos: -(c.start - t), volume, pan: c.pan, speed: c.speed });
                }
            }
        }
        platform::audio_sync(self.playing, ac);
    }

    // ---------------- UI ----------------

    fn rail(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("rail")
            .exact_width(42.0)
            .resizable(false)
            .frame(Frame::none().fill(RAIL).inner_margin(Margin::symmetric(5.0, 8.0)))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(0.0, 10.0);
                let sz = Vec2::new(32.0, 32.0);
                if glyph_button(ui, sz, "rail_pool", Glyph::Folder, self.pool_open, true).on_hover_text("Media Pool").clicked() {
                    self.pool_open = !self.pool_open;
                }
                if glyph_button(ui, sz, "rail_ins", Glyph::Sliders, self.ins_open, true).on_hover_text("Inspector").clicked() {
                    self.ins_open = !self.ins_open;
                }
                if glyph_button(ui, sz, "rail_scope", Glyph::Wave, self.scopes, true).on_hover_text("Scopes (di tab Warna)").clicked() {
                    self.scopes = !self.scopes;
                    if self.scopes {
                        self.ins_open = true;
                        self.ins = InsTab::Color;
                    }
                }
            });
    }

    fn top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("top")
            .exact_height(40.0)
            .frame(Frame::none().fill(Color32::from_rgb(27, 28, 32)).inner_margin(Margin::symmetric(10.0, 5.0)))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(28.0, 22.0), egui::Sense::hover());
                    ui.painter().rect_filled(r, 6.0, BLUE);
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, "CF", egui::FontId::proportional(12.0), Color32::WHITE);
                    ui.label(RichText::new("CLIP FORGE").strong().size(13.5));
                    if !self.status.is_empty() {
                        ui.separator();
                        ui.label(RichText::new(&self.status).color(Color32::from_rgb(255, 210, 90)));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if primary_button(ui, "Export").clicked() {
                            self.export_open = true;
                        }
                        let cur = self.aspect;
                        ui.menu_button(cur.label(), |ui| {
                            for a in Aspect::ALL {
                                if ui.selectable_label(self.aspect == a, a.label()).clicked() {
                                    self.aspect = a;
                                    ui.close_menu();
                                }
                            }
                        });
                        if chip(ui, "Grid", self.grid).clicked() {
                            self.grid = !self.grid;
                        }
                        if chip(ui, "Aman", self.safe).clicked() {
                            self.safe = !self.safe;
                        }
                        let sz = Vec2::new(32.0, 26.0);
                        if glyph_button(ui, sz, "redo", Glyph::Redo, false, self.tl.p.can_redo()).clicked() {
                            self.tl.p.redo();
                        }
                        if glyph_button(ui, sz, "undo", Glyph::Undo, false, self.tl.p.can_undo()).clicked() {
                            self.tl.p.undo();
                        }
                    });
                });
            });
    }

    fn export_window(&mut self, ctx: &egui::Context) {
        if !self.export_open {
            return;
        }
        let (w, h) = self.aspect.size();
        let (a, b) = self.tl.p.export_range();
        let mut open = true;
        egui::Window::new("Export")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(format!("Rasio {}  ·  {}x{}  ·  {} fps", self.aspect.label(), w, h, FPS as u32));
                ui.label(format!(
                    "Rentang: {} - {}  ({})",
                    Project::timecode(a),
                    Project::timecode(b),
                    if self.tl.p.range().is_some() { "In/Out" } else { "seluruh proyek" }
                ));
                ui.add_space(6.0);
                ui.label(RichText::new("Render MP4 belum aktif di build ini.").color(Color32::from_rgb(255, 210, 90)));
                ui.label(RichText::new("Fitur editing sudah lengkap; encoder MP4 menyusul\nsetelah build ini terkonfirmasi jalan di HP-mu.").small().color(TEXT_DIM));
                ui.add_space(6.0);
                if primary_button(ui, "Tutup").clicked() {
                    self.export_open = false;
                }
            });
        if !open {
            self.export_open = false;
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
            use egui::Key;
            let k = |key: Key| ctx.input(|i| i.key_pressed(key));
            if k(Key::Space) {
                self.toggle_play();
            }
            if k(Key::C) {
                self.tl.p.split_at_playhead();
            }
            if k(Key::M) {
                self.tl.p.toggle_marker();
            }
            if k(Key::I) {
                self.tl.p.set_in();
            }
            if k(Key::O) {
                self.tl.p.set_out();
            }
            if k(Key::V) {
                self.tl.tool = timeline::Tool::Select;
            }
            if k(Key::B) {
                self.tl.tool = timeline::Tool::Blade;
            }
            if k(Key::R) {
                self.tl.tool = timeline::Tool::Ripple;
            }
            if k(Key::Delete) || k(Key::Backspace) {
                self.tl.p.delete_selected();
            }
        }

        let (sw, sh) = {
            let r = ctx.screen_rect();
            (r.width(), r.height())
        };

        self.rail(ctx);
        self.top_bar(ctx);

        let tl_h = (sh * 0.42).max(170.0);
        egui::TopBottomPanel::bottom("timeline")
            .exact_height(tl_h)
            .resizable(false)
            .frame(Frame::none().fill(BG).inner_margin(Margin::same(4.0)))
            .show(ctx, |ui| self.tl.ui(ui));

        if self.pool_open {
            egui::SidePanel::left("pool")
                .exact_width((sw * 0.24).clamp(190.0, 260.0))
                .resizable(false)
                .frame(Frame::none().fill(PANEL))
                .show(ctx, |ui| self.pool(ui));
        }
        if self.ins_open {
            egui::SidePanel::right("inspector")
                .exact_width((sw * 0.28).clamp(215.0, 300.0))
                .resizable(false)
                .frame(Frame::none().fill(PANEL).inner_margin(Margin::symmetric(6.0, 0.0)))
                .show(ctx, |ui| self.inspector(ui));
        }

        self.pump_av(ctx);
        egui::CentralPanel::default().frame(Frame::none().fill(PANEL)).show(ctx, |ui| self.preview(ui));

        self.text_window(ctx);
        self.export_window(ctx);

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

    android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info));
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

/// Mode demo desktop: mengisi proyek contoh (dipakai untuk tangkapan layar UI sungguhan).
#[cfg(not(target_os = "android"))]
impl ClipForge {
    fn seed_demo(&mut self, ctx: &egui::Context) {
        use model::Trans;
        // gambar pemandangan sintetis sebagai "frame" clip
        let (w, h) = (640usize, 360usize);
        let mut px = vec![255u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let fy = y as f32 / h as f32;
                let (r, g, b) = if fy < 0.62 {
                    let k = fy / 0.62;
                    (40.0 + 200.0 * k, 70.0 + 90.0 * k, 130.0 - 20.0 * k)
                } else {
                    (30.0, 28.0, 24.0 + 20.0 * (fy - 0.62))
                };
                let dx = x as f32 - w as f32 * 0.5;
                let dy = y as f32 - h as f32 * 0.55;
                let d = (dx * dx + dy * dy).sqrt();
                let sun = (1.0 - d / 60.0).clamp(0.0, 1.0);
                let o = (y * w + x) * 4;
                px[o] = (r + 255.0 * sun).min(255.0) as u8;
                px[o + 1] = (g + 220.0 * sun).min(255.0) as u8;
                px[o + 2] = (b + 150.0 * sun).min(255.0) as u8;
            }
        }
        let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &px);
        self.fb_tex.insert("demo/sunset.jpg".into(), ctx.load_texture("demo", img, TextureOptions::LINEAR));
        self.fb_req.insert("demo/sunset.jpg".into(), 0);

        let items = [
            ("Day1_Sunset.mp4", Kind::Video, 24.0),
            ("Intro_Music.mp3", Kind::Audio, 40.0),
            ("Portrait.jpg", Kind::Image, 5.0),
            ("Clip_02.mp4", Kind::Video, 12.0),
            ("Wind_SFX.wav", Kind::Audio, 8.0),
        ];
        for (n, k, d) in items {
            self.media.push(MediaItem { name: n.into(), path: format!("demo/{n}"), kind: k, duration: d });
        }
        let p = &mut self.tl.p;
        p.add_media(&MediaItem { name: "Intro_Music.mp3".into(), path: "demo/music.mp3".into(), kind: Kind::Audio, duration: 30.0 });
        p.add_media(&MediaItem { name: "Beach Sunset".into(), path: "demo/sunset.jpg".into(), kind: Kind::Image, duration: 8.0 });
        p.add_media(&MediaItem { name: "Clip_02.mp4".into(), path: "demo/c2.mp4".into(), kind: Kind::Video, duration: 9.0 });
        p.playhead = 5.0;
        p.add_text();
        if let Some(sel) = p.selected {
            let c = &mut p.tracks[sel.0].clips[sel.1];
            c.text = "Pantai Senja".into();
            c.font = 0.12;
            c.pos_y.base = 0.3;
            c.style.shadow = true;
            c.style.bold = true;
            c.trans_in = Trans::Dissolve;
            c.start = 3.0;
            c.len = 8.0;
        }
        p.markers = vec![6.0, 14.0];
        p.mark_in = Some(8.0);
        p.mark_out = Some(12.0);
        p.playhead = 6.5;
        // pilih clip gambar agar Inspector terisi
        let v = p.base_video();
        p.selected = Some((v, 0));
        {
            let c = &mut p.tracks[v].clips[0];
            c.grade.gain.x = 0.5;
            c.grade.gain.y = 0.4;
            c.grade.lift.x = -0.4;
            c.grade.lift.y = -0.3;
            c.grade.exposure = 0.2;
            c.grade.temp = 0.3;
        }
        self.ins = match std::env::var("CF_TAB").as_deref() {
            Ok("video") => InsTab::Video,
            Ok("audio") => InsTab::Audio,
            Ok("fx") => InsTab::Effects,
            _ => InsTab::Color,
        };
        self.scopes = std::env::var("CF_SCOPES").is_ok();
        if self.scopes {
            // scopes butuh frame video; untuk demo isi dari gambar sintetis
            self.scope = Some(ScopeData {
                serial: 1,
                hist: scopes::histogram(&px),
                grid: scopes::waveform(&px, w, h, inspector::SCOPE_COLS, inspector::SCOPE_ROWS).0,
                max: scopes::waveform(&px, w, h, inspector::SCOPE_COLS, inspector::SCOPE_ROWS).1,
            });
        }
        self.safe = true;
    }
}

#[cfg(not(target_os = "android"))]
pub fn run_demo(w: f32, h: f32) -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([w, h]),
        ..Default::default()
    };
    eframe::run_native(
        "Clip Forge",
        options,
        Box::new(|cc| {
            let mut app = ClipForge::new(cc);
            app.seed_demo(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
}
