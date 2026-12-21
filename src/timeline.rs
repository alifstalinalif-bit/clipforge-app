use crate::model::*;
use crate::theme::*;
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};

const HEADER_W: f32 = 88.0;
const RULER_H: f32 = 24.0;
const HANDLE_W: f32 = 24.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Select,
    Blade,
    Ripple,
}

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    None,
    Scrub,
    Pan,
    Move { ti: usize, ci: usize, grab: f64 },
    TrimL { ti: usize, ci: usize },
    TrimR { ti: usize, ci: usize },
}

#[derive(Clone, Copy)]
struct Geo {
    rect: Rect,
    zoom: f32,
    scroll: f64,
    track_h: f32,
}

impl Geo {
    fn x(&self, t: f64) -> f32 {
        self.rect.left() + HEADER_W + ((t - self.scroll) as f32) * self.zoom
    }
    fn t(&self, x: f32) -> f64 {
        ((x - self.rect.left() - HEADER_W) / self.zoom) as f64 + self.scroll
    }
    fn track_top(&self, i: usize) -> f32 {
        self.rect.top() + RULER_H + i as f32 * self.track_h
    }
    fn track_at(&self, y: f32, n: usize) -> Option<usize> {
        let r = (y - self.rect.top() - RULER_H) / self.track_h;
        if r < 0.0 {
            return None;
        }
        let i = r as usize;
        (i < n).then_some(i)
    }
    fn clip_rect(&self, ti: usize, c: &Clip) -> Rect {
        let top = self.track_top(ti);
        Rect::from_min_max(
            Pos2::new(self.x(c.start), top + 2.0),
            Pos2::new(self.x(c.end()), top + self.track_h - 2.0),
        )
    }
}

pub struct Timeline {
    pub p: Project,
    pub zoom: f32, // piksel per detik
    pub scroll: f64,
    pub snap: bool,
    pub tool: Tool,
    snap_line: Option<f64>,
    drag: Drag,
    last_width: f32,
}

impl Timeline {
    pub fn new() -> Self {
        Self {
            p: Project::new(),
            zoom: 60.0,
            scroll: 0.0,
            snap: true,
            tool: Tool::Select,
            snap_line: None,
            drag: Drag::None,
            last_width: 800.0,
        }
    }

    pub fn follow_playhead(&mut self) {
        let vis = ((self.last_width - HEADER_W) / self.zoom) as f64;
        if self.p.playhead > self.scroll + vis * 0.95 || self.p.playhead < self.scroll {
            self.scroll = (self.p.playhead - vis * 0.1).max(0.0);
        }
    }

    fn fit(&mut self) {
        let d = self.p.duration().max(1.0);
        self.zoom = (((self.last_width - HEADER_W - 24.0) as f64 / d) as f32).clamp(6.0, 600.0);
        self.scroll = 0.0;
    }

    // ---------- snapping ----------

    fn snap_points(&self, ignore: &[(usize, usize)]) -> Vec<f64> {
        let mut pts = vec![0.0, self.p.playhead];
        pts.extend(self.p.snap_points());
        for (ti, tr) in self.p.tracks.iter().enumerate() {
            for (ci, c) in tr.clips.iter().enumerate() {
                if !ignore.contains(&(ti, ci)) {
                    pts.push(c.start);
                    pts.push(c.end());
                }
            }
        }
        pts
    }

    fn snap_time(&mut self, t: f64, ignore: &[(usize, usize)]) -> f64 {
        self.snap_line = None;
        if !self.snap {
            return t;
        }
        let thr = 10.0 / self.zoom as f64;
        let mut best: Option<(f64, f64)> = None;
        for p in self.snap_points(ignore) {
            let d = (t - p).abs();
            if d < thr && best.map_or(true, |b| d < b.0) {
                best = Some((d, p));
            }
        }
        match best {
            Some((_, p)) => {
                self.snap_line = Some(p);
                p
            }
            None => t,
        }
    }

    fn snap_edges(&mut self, start: f64, len: f64, ignore: &[(usize, usize)]) -> f64 {
        self.snap_line = None;
        if !self.snap {
            return start;
        }
        let thr = 10.0 / self.zoom as f64;
        let mut best: Option<(f64, f64, f64)> = None; // (jarak, start baru, garis)
        for p in self.snap_points(ignore) {
            for (edge, off) in [(start, 0.0), (start + len, len)] {
                let d = (edge - p).abs();
                if d < thr && best.map_or(true, |b| d < b.0) {
                    best = Some((d, p - off, p));
                }
            }
        }
        match best {
            Some((_, s, line)) => {
                self.snap_line = Some(line);
                s.max(0.0)
            }
            None => start,
        }
    }

    // ---------- interaksi ----------

    fn hit_test(&self, g: &Geo, p: Pos2) -> Drag {
        if p.y < g.rect.top() + RULER_H {
            return if p.x >= g.rect.left() + HEADER_W { Drag::Scrub } else { Drag::None };
        }
        if p.x < g.rect.left() + HEADER_W {
            return Drag::None;
        }
        if (p.x - g.x(self.p.playhead)).abs() < 10.0 {
            return Drag::Scrub;
        }
        if let Some(ti) = g.track_at(p.y, self.p.tracks.len()) {
            for ci in (0..self.p.tracks[ti].clips.len()).rev() {
                let c = &self.p.tracks[ti].clips[ci];
                let r = g.clip_rect(ti, c);
                let sel = self.p.selected == Some((ti, ci));
                let hit = if sel { r.expand2(Vec2::new(10.0, 0.0)) } else { r };
                if p.x >= hit.left() && p.x <= hit.right() {
                    let hw = HANDLE_W.min(r.width() * 0.35);
                    if sel && p.x - r.left() < hw {
                        return Drag::TrimL { ti, ci };
                    }
                    if sel && r.right() - p.x < hw {
                        return Drag::TrimR { ti, ci };
                    }
                    return Drag::Move { ti, ci, grab: g.t(p.x) - c.start };
                }
            }
        }
        Drag::Pan
    }

    fn apply_drag(&mut self, g: &Geo, p: Pos2) {
        let n = self.p.tracks.len();
        match self.drag {
            Drag::Scrub => self.p.playhead = g.t(p.x).max(0.0),
            Drag::Move { ti, ci, grab } => {
                if self.p.clip((ti, ci)).is_none() {
                    return;
                }
                let (len, kind, old_start, link) = {
                    let c = &self.p.tracks[ti].clips[ci];
                    (c.len, c.kind, c.start, c.link)
                };
                let group = self.p.linked((ti, ci));
                let raw = (g.t(p.x) - grab).max(0.0);
                let snapped = self.snap_edges(raw, len, &group);
                let mut d = snapped - old_start;
                // pasangan terhubung ikut bergeser dan tidak boleh keluar dari awal timeline
                if link != 0 {
                    for &(lt, lc) in group.iter().skip(1) {
                        let s = self.p.tracks[lt].clips[lc].start;
                        if s + d < 0.0 {
                            d = -s;
                        }
                    }
                    for &(lt, lc) in group.iter().skip(1) {
                        self.p.tracks[lt].clips[lc].start += d;
                    }
                }
                let start = (old_start + d).max(0.0);

                let mut nti = ti;
                if let Some(tj) = g.track_at(p.y, n) {
                    if tj != ti && self.p.tracks[tj].accepts(kind) {
                        nti = tj;
                    }
                }
                if nti == ti {
                    self.p.tracks[ti].clips[ci].start = start;
                } else {
                    let mut c = self.p.tracks[ti].clips.remove(ci);
                    c.start = start;
                    self.p.tracks[nti].clips.push(c);
                    let nci = self.p.tracks[nti].clips.len() - 1;
                    self.drag = Drag::Move { ti: nti, ci: nci, grab };
                    self.p.selected = Some((nti, nci));
                }
            }
            Drag::TrimL { ti, ci } => {
                if self.p.clip((ti, ci)).is_none() {
                    return;
                }
                let (s, e, si, speed, finite) = {
                    let c = &self.p.tracks[ti].clips[ci];
                    (c.start, c.end(), c.src_in, c.speed as f64, c.src_dur.is_finite())
                };
                let lo = if finite { (s - si / speed.max(0.01)).max(0.0) } else { 0.0 };
                let hi = e - MIN_LEN;
                let raw = self.snap_time(g.t(p.x), &[(ti, ci)]);
                let ns = raw.min(hi).max(lo);
                let ripple = self.tool == Tool::Ripple;
                let c = &mut self.p.tracks[ti].clips[ci];
                let d = ns - c.start;
                if finite {
                    c.src_in += d * speed;
                }
                c.len -= d;
                c.shift_keys(-d);
                if ripple {
                    // ripple: awal clip tetap, clip sesudahnya ikut bergeser
                    let end = c.end() + d;
                    for (oi, o) in self.p.tracks[ti].clips.iter_mut().enumerate() {
                        if oi != ci && o.start >= end - 1e-6 {
                            o.start = (o.start - d).max(0.0);
                        }
                    }
                } else {
                    c.start = ns;
                }
            }
            Drag::TrimR { ti, ci } => {
                if self.p.clip((ti, ci)).is_none() {
                    return;
                }
                let (s, maxl) = {
                    let c = &self.p.tracks[ti].clips[ci];
                    (c.start, c.max_len())
                };
                let lo = s + MIN_LEN;
                let hi = s + maxl;
                let raw = self.snap_time(g.t(p.x), &[(ti, ci)]);
                let ne = raw.min(hi).max(lo);
                let old_end = self.p.tracks[ti].clips[ci].end();
                self.p.tracks[ti].clips[ci].len = ne - s;
                if self.tool == Tool::Ripple {
                    let d = ne - old_end;
                    for (oi, o) in self.p.tracks[ti].clips.iter_mut().enumerate() {
                        if oi != ci && o.start >= old_end - 1e-6 {
                            o.start = (o.start + d).max(0.0);
                        }
                    }
                }
            }
            Drag::Pan | Drag::None => {}
        }
    }

    fn tap(&mut self, g: &Geo, p: Pos2) {
        // tap pada header track: nyalakan/matikan (mute audio / sembunyikan video)
        if p.x < g.rect.left() + HEADER_W && p.y > g.rect.top() + RULER_H {
            if let Some(ti) = g.track_at(p.y, self.p.tracks.len()) {
                let slot = ((p.x - g.rect.left() - 30.0) / 19.0).floor() as i32;
                let tr = &mut self.p.tracks[ti];
                match slot {
                    0 => tr.lock = !tr.lock,
                    1 => tr.off = !tr.off,
                    2 if tr.audio => tr.solo = !tr.solo,
                    _ => {}
                }
            }
            return;
        }
        if self.tool == Tool::Blade {
            if let Some(ti) = g.track_at(p.y, self.p.tracks.len()) {
                if p.x >= g.rect.left() + HEADER_W && p.y > g.rect.top() + RULER_H {
                    let t = self.snap_time(g.t(p.x), &[]);
                    self.snap_line = None;
                    self.p.blade_at(ti, t);
                    return;
                }
            }
        }
        match self.hit_test(g, p) {
            Drag::Scrub => self.p.playhead = g.t(p.x).max(0.0),
            Drag::Move { ti, ci, .. } | Drag::TrimL { ti, ci } | Drag::TrimR { ti, ci } => {
                self.p.selected = Some((ti, ci))
            }
            Drag::Pan => self.p.selected = None,
            Drag::None => {}
        }
    }

    fn toolbar(&mut self, ui: &mut Ui) {
        let has_sel = self.p.selected.is_some();
        let sz = Vec2::new(30.0, 26.0);
        egui::ScrollArea::horizontal()
            .id_salt("tl_toolbar")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (t, g, tip) in [
                        (Tool::Select, Glyph::Select, "Pilih (V)"),
                        (Tool::Blade, Glyph::Blade, "Blade: tap clip untuk memotong (B)"),
                        (Tool::Ripple, Glyph::Ripple, "Ripple trim: clip sesudahnya ikut bergeser (R)"),
                    ] {
                        if glyph_button(ui, sz, tip, g, self.tool == t, true).on_hover_text(tip).clicked() {
                            self.tool = t;
                        }
                    }
                    ui.separator();
                    if glyph_button(ui, sz, "split", Glyph::Split, false, true).on_hover_text("Potong di playhead (C)").clicked() {
                        self.p.split_at_playhead();
                    }
                    if glyph_button(ui, sz, "mk", Glyph::Marker, false, true).on_hover_text("Marker (M)").clicked() {
                        self.p.toggle_marker();
                    }
                    if glyph_button(ui, sz, "mkp", Glyph::StepBack, false, !self.p.markers.is_empty()).on_hover_text("Marker sebelumnya").clicked() {
                        if let Some(t) = self.p.prev_marker() {
                            self.p.playhead = t;
                        }
                    }
                    if glyph_button(ui, sz, "mkn", Glyph::StepFwd, false, !self.p.markers.is_empty()).on_hover_text("Marker berikutnya").clicked() {
                        if let Some(t) = self.p.next_marker() {
                            self.p.playhead = t;
                        }
                    }
                    ui.separator();
                    if glyph_button(ui, sz, "in", Glyph::MarkIn, self.p.mark_in.is_some(), true).on_hover_text("Titik In (I)").clicked() {
                        self.p.set_in();
                    }
                    if glyph_button(ui, sz, "out", Glyph::MarkOut, self.p.mark_out.is_some(), true).on_hover_text("Titik Out (O)").clicked() {
                        self.p.set_out();
                    }
                    let has_range = self.p.range().is_some();
                    if ui.add_enabled(has_range, egui::Button::new("Lift")).on_hover_text("Hapus isi In-Out, celah tetap").clicked() {
                        self.p.lift_range();
                    }
                    if ui.add_enabled(has_range, egui::Button::new("Extract")).on_hover_text("Hapus isi In-Out, celah ditutup").clicked() {
                        self.p.extract_range();
                    }
                    if ui.add_enabled(self.p.mark_in.is_some() || self.p.mark_out.is_some(), egui::Button::new("x")).on_hover_text("Hapus In/Out").clicked() {
                        self.p.clear_inout();
                    }
                    ui.separator();
                    if glyph_button(ui, sz, "copy", Glyph::Copy, false, has_sel).on_hover_text("Salin").clicked() {
                        self.p.copy_selected();
                    }
                    if glyph_button(ui, sz, "cut", Glyph::Cut, false, has_sel).on_hover_text("Potong ke clipboard").clicked() {
                        self.p.cut_selected();
                    }
                    if glyph_button(ui, sz, "paste", Glyph::Paste, false, !self.p.clipboard.is_empty()).on_hover_text("Tempel di playhead").clicked() {
                        self.p.paste();
                    }
                    if glyph_button(ui, sz, "dup", Glyph::Plus, false, has_sel).on_hover_text("Duplikat").clicked() {
                        self.p.duplicate_selected();
                    }
                    if glyph_button(ui, sz, "freeze", Glyph::Freeze, false, has_sel).on_hover_text("Freeze frame 2 detik").clicked() {
                        self.p.freeze_frame(2.0);
                    }
                    ui.separator();
                    if glyph_button(ui, sz, "trim_l", Glyph::MarkIn, false, has_sel).on_hover_text("Pangkas awal sampai playhead").clicked() {
                        self.p.trim_to_playhead(true);
                    }
                    if glyph_button(ui, sz, "trim_r", Glyph::MarkOut, false, has_sel).on_hover_text("Pangkas akhir sampai playhead").clicked() {
                        self.p.trim_to_playhead(false);
                    }
                    if glyph_button(ui, sz, "del", Glyph::Trash, false, has_sel).on_hover_text("Hapus").clicked() {
                        self.p.delete_selected();
                    }
                    if ui.add_enabled(has_sel, egui::Button::new("Hapus+Rapat")).on_hover_text("Ripple delete").clicked() {
                        self.p.ripple_delete_selected();
                    }
                    ui.separator();
                    if glyph_button(ui, sz, "snap", Glyph::Snap, self.snap, true).on_hover_text("Snap").clicked() {
                        self.snap = !self.snap;
                    }
                    if glyph_button(ui, sz, "link", Glyph::Link, self.p.linked_sel, true).on_hover_text("Seleksi terhubung (video+audio)").clicked() {
                        self.p.linked_sel = !self.p.linked_sel;
                    }
                    if ui.button("+V").clicked() {
                        self.p.add_video_track();
                    }
                    if ui.button("+A").clicked() {
                        self.p.add_audio_track();
                    }
                    ui.separator();
                    if glyph_button(ui, sz, "zo", Glyph::Minus, false, true).clicked() {
                        self.zoom = (self.zoom / 1.4).clamp(6.0, 600.0);
                    }
                    ui.add(egui::Slider::new(&mut self.zoom, 6.0..=600.0).logarithmic(true).show_value(false));
                    if glyph_button(ui, sz, "zi", Glyph::Plus, false, true).clicked() {
                        self.zoom = (self.zoom * 1.4).clamp(6.0, 600.0);
                    }
                    if glyph_button(ui, sz, "fit", Glyph::Fit, false, true).on_hover_text("Pas ke layar").clicked() {
                        self.fit();
                    }
                });
            });
    }

    pub fn ui(&mut self, ui: &mut Ui) {
        self.toolbar(ui);

        let size = ui.available_size();
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
        self.last_width = rect.width();
        let n = self.p.tracks.len();
        let track_h = ((rect.height() - RULER_H) / n as f32).clamp(22.0, 48.0);

        // Pinch-to-zoom (dua jari)
        let (zd, mt, hover) = ui.input(|i| (i.zoom_delta(), i.multi_touch(), i.pointer.hover_pos()));
        let pinching = mt.is_some();
        if pinching {
            self.drag = Drag::None;
        }
        if (zd - 1.0).abs() > 1e-4 && (pinching || hover.map_or(false, |h| rect.contains(h))) {
            let cx = mt
                .map(|m| m.start_pos.x)
                .or(hover.map(|h| h.x))
                .unwrap_or(rect.center().x);
            let g0 = Geo { rect, zoom: self.zoom, scroll: self.scroll, track_h };
            let anchor = g0.t(cx);
            self.zoom = (self.zoom * zd).clamp(6.0, 600.0);
            self.scroll = (anchor - ((cx - rect.left() - HEADER_W) / self.zoom) as f64).max(0.0);
        }

        let g = Geo { rect, zoom: self.zoom, scroll: self.scroll, track_h };

        if !pinching {
            if resp.drag_started() {
                if let Some(p) = ui.input(|i| i.pointer.press_origin()) {
                    self.drag = self.hit_test(&g, p);
                    if let Drag::Move { ti, .. } | Drag::TrimL { ti, .. } | Drag::TrimR { ti, .. } = self.drag {
                        if self.p.is_locked(ti) || self.tool == Tool::Blade {
                            self.drag = Drag::Pan;
                        }
                    }
                    match self.drag {
                        Drag::Move { ti, ci, .. } | Drag::TrimL { ti, ci } | Drag::TrimR { ti, ci } => {
                            self.p.selected = Some((ti, ci));
                            self.p.push_undo();
                        }
                        Drag::Scrub => self.p.playhead = g.t(p.x).max(0.0),
                        _ => {}
                    }
                }
            }
            if resp.dragged() {
                if self.drag == Drag::Pan {
                    self.scroll = (self.scroll - resp.drag_delta().x as f64 / self.zoom as f64).max(0.0);
                } else if let Some(p) = resp.interact_pointer_pos() {
                    self.apply_drag(&g, p);
                }
            }
            if resp.drag_stopped() {
                self.drag = Drag::None;
                self.snap_line = None;
            }
            if resp.clicked() {
                if let Some(p) = resp.interact_pointer_pos() {
                    self.tap(&g, p);
                }
            }
        }

        let g = Geo { rect, zoom: self.zoom, scroll: self.scroll, track_h };
        self.paint(ui, &g);
    }

    fn paint(&self, ui: &Ui, g: &Geo) {
        let rect = g.rect;
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, BG);

        let body = Rect::from_min_max(Pos2::new(rect.left() + HEADER_W, rect.top()), rect.max);
        let bp = painter.with_clip_rect(body);

        // latar track
        for (i, tr) in self.p.tracks.iter().enumerate() {
            let y = g.track_top(i);
            let col = if tr.audio { Color32::from_rgb(29, 34, 31) } else { Color32::from_rgb(29, 31, 37) };
            bp.rect_filled(
                Rect::from_min_size(Pos2::new(body.left(), y), Vec2::new(body.width(), g.track_h)),
                0.0,
                col,
            );
            bp.line_segment(
                [Pos2::new(body.left(), y + g.track_h), Pos2::new(body.right(), y + g.track_h)],
                Stroke::new(1.0, LINE),
            );
        }

        // track terkunci: garis miring
        for (i, tr) in self.p.tracks.iter().enumerate() {
            if tr.lock {
                let y = g.track_top(i);
                let hp = bp.with_clip_rect(Rect::from_min_size(Pos2::new(body.left(), y), Vec2::new(body.width(), g.track_h)));
                let mut x = body.left() - g.track_h;
                while x < body.right() {
                    hp.line_segment([Pos2::new(x, y + g.track_h), Pos2::new(x + g.track_h, y)], Stroke::new(1.0, Color32::from_white_alpha(14)));
                    x += 10.0;
                }
            }
        }

        // ruler
        bp.rect_filled(Rect::from_min_size(body.min, Vec2::new(body.width(), RULER_H)), 0.0, HEADER);
        let steps = [0.1, 0.25, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0];
        let step = steps.iter().copied().find(|s| (*s as f32) * self.zoom >= 90.0).unwrap_or(1800.0);
        let mut t = (g.t(body.left()) / step).floor().max(0.0) * step;
        while g.x(t) < body.right() {
            let x = g.x(t);
            bp.line_segment(
                [Pos2::new(x, rect.top() + 13.0), Pos2::new(x, rect.top() + RULER_H)],
                Stroke::new(1.0, TEXT_DIM),
            );
            bp.text(
                Pos2::new(x + 3.0, rect.top() + 1.0),
                Align2::LEFT_TOP,
                Project::timecode(t),
                FontId::monospace(9.0),
                Color32::from_gray(185),
            );
            t += step;
        }

        // rentang In/Out
        if let (Some(a), b) = (self.p.mark_in, self.p.mark_out) {
            let xa = g.x(a);
            let xb = b.map(|b| g.x(b)).unwrap_or(body.right());
            let area = Rect::from_min_max(Pos2::new(xa, rect.top() + RULER_H), Pos2::new(xb, rect.bottom()));
            bp.rect_filled(area, 0.0, Color32::from_rgba_unmultiplied(255, 122, 26, 26));
            bp.line_segment([Pos2::new(xa, rect.top() + 3.0), Pos2::new(xa, rect.bottom())], Stroke::new(1.5, ACCENT));
            bp.text(Pos2::new(xa + 3.0, rect.top() + 12.0), Align2::LEFT_TOP, "I", FontId::proportional(10.0), ACCENT);
        }
        if let Some(b) = self.p.mark_out {
            let xb = g.x(b);
            if self.p.mark_in.is_none() {
                bp.rect_filled(Rect::from_min_max(Pos2::new(body.left(), rect.top() + RULER_H), Pos2::new(xb, rect.bottom())), 0.0, Color32::from_rgba_unmultiplied(255, 122, 26, 26));
            }
            bp.line_segment([Pos2::new(xb, rect.top() + 3.0), Pos2::new(xb, rect.bottom())], Stroke::new(1.5, ACCENT));
            bp.text(Pos2::new(xb - 9.0, rect.top() + 12.0), Align2::LEFT_TOP, "O", FontId::proportional(10.0), ACCENT);
        }

        // clip
        for (ti, tr) in self.p.tracks.iter().enumerate() {
            for (ci, c) in tr.clips.iter().enumerate() {
                let r = g.clip_rect(ti, c);
                if r.right() < body.left() || r.left() > body.right() {
                    continue;
                }
                let sel = self.p.selected == Some((ti, ci));
                let mut col = kind_color(c.kind);
                if c.solid {
                    col = Color32::from_rgb(c.color[0], c.color[1], c.color[2]).gamma_multiply(0.8);
                } else if c.label > 0 {
                    col = LABEL_COLORS[(c.label as usize).min(LABELS - 1)];
                }
                if tr.off {
                    col = col.gamma_multiply(0.4);
                }
                bp.rect_filled(r, 5.0, col);
                {
                    let cp = bp.with_clip_rect(r.intersect(body));
                    if c.kind == Kind::Audio {
                        // gelombang dekoratif (belum dari data audio asli)
                        let seed = c.path.bytes().fold(7u64, |h, b| h.wrapping_mul(131).wrapping_add(b as u64));
                        let mid = r.bottom() - r.height() * 0.32;
                        let amp_max = r.height() * 0.3;
                        let x0 = r.left().max(body.left());
                        let x1 = r.right().min(body.right());
                        let mut x = x0;
                        while x < x1 {
                            let ts = ((c.src_time(g.t(x))) * 14.0).floor() as i64;
                            let mut h = seed ^ (ts as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
                            h ^= h >> 29;
                            h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
                            h ^= h >> 32;
                            let n = (h & 0xFFFF) as f32 / 65535.0;
                            let a = (0.18 + 0.82 * n * n.sqrt()) * c.volume.clamp(0.0, 1.0).max(0.1) * amp_max;
                            cp.line_segment([Pos2::new(x, mid - a), Pos2::new(x, mid + a)], Stroke::new(1.5, Color32::from_rgba_unmultiplied(190, 255, 220, 120)));
                            x += 3.0;
                        }
                    } else if c.kind == Kind::Video || c.kind == Kind::Image {
                        // sekat ala filmstrip
                        let step = (r.height() * 1.7).max(30.0);
                        let mut x = r.left() + step;
                        while x < r.right() && x < body.right() {
                            if x > body.left() {
                                cp.line_segment([Pos2::new(x, r.top() + 14.0), Pos2::new(x, r.bottom())], Stroke::new(1.0, Color32::from_black_alpha(60)));
                            }
                            x += step;
                        }
                    }
                    // penanda transisi
                    let tw = (c.trans_len * self.zoom).min(r.width() * 0.5);
                    if c.trans_in != Trans::None {
                        cp.add(Shape::convex_polygon(vec![r.left_top(), Pos2::new(r.left() + tw, r.top()), Pos2::new(r.left(), r.bottom())], Color32::from_white_alpha(55), Stroke::NONE));
                    }
                    if c.trans_out != Trans::None {
                        cp.add(Shape::convex_polygon(vec![r.right_top(), Pos2::new(r.right() - tw, r.top()), Pos2::new(r.right(), r.bottom())], Color32::from_white_alpha(55), Stroke::NONE));
                    }
                }

                // bayangan fade in/out
                let shade = Color32::from_black_alpha(110);
                if c.fade_in > 0.0 {
                    let fw = (c.fade_in * self.zoom).min(r.width());
                    bp.add(Shape::convex_polygon(
                        vec![r.left_top(), Pos2::new(r.left() + fw, r.top()), r.left_bottom()],
                        shade,
                        Stroke::NONE,
                    ));
                }
                if c.fade_out > 0.0 {
                    let fw = (c.fade_out * self.zoom).min(r.width());
                    bp.add(Shape::convex_polygon(
                        vec![r.right_top(), Pos2::new(r.right() - fw, r.top()), r.right_bottom()],
                        shade,
                        Stroke::NONE,
                    ));
                }

                bp.rect_stroke(
                    r,
                    5.0,
                    Stroke::new(
                        if sel { 2.0 } else { 1.0 },
                        if sel { ACCENT } else { Color32::from_black_alpha(170) },
                    ),
                );
                let tp = bp.with_clip_rect(r.intersect(body));
                let label = if c.kind == Kind::Text && !c.text.is_empty() { c.text.replace('\n', " ") } else { c.name.clone() };
                let label = if c.solid { format!("Solid {}", c.name.trim_start_matches("Solid")) } else { label };
                let label = if (c.speed - 1.0).abs() > 0.01 { format!("{label}  {:.2}x", c.speed) } else { label };
                tp.text(
                    Pos2::new(r.left().max(body.left()) + 10.0, r.center().y - 3.0),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(12.0),
                    Color32::WHITE,
                );

                if sel {
                    let hw = 8.0_f32.min(r.width() * 0.3);
                    for hr in [
                        Rect::from_min_size(r.left_top(), Vec2::new(hw, r.height())),
                        Rect::from_min_size(Pos2::new(r.right() - hw, r.top()), Vec2::new(hw, r.height())),
                    ] {
                        bp.rect_filled(hr, 3.0, Color32::from_white_alpha(235));
                    }
                    // penanda keyframe
                    for kt in c.all_key_times() {
                        let cx = g.x(c.start + kt);
                        let cy = r.bottom() - 7.0;
                        if cx < r.left() - 1.0 || cx > r.right() + 1.0 {
                            continue;
                        }
                        bp.add(Shape::convex_polygon(
                            vec![
                                Pos2::new(cx, cy - 5.0),
                                Pos2::new(cx + 5.0, cy),
                                Pos2::new(cx, cy + 5.0),
                                Pos2::new(cx - 5.0, cy),
                            ],
                            Color32::from_rgb(255, 214, 80),
                            Stroke::new(1.0, Color32::BLACK),
                        ));
                    }
                }
            }
        }

        for m in &self.p.markers {
            let x = g.x(*m);
            if x < body.left() - 8.0 || x > body.right() + 8.0 {
                continue;
            }
            bp.line_segment([Pos2::new(x, rect.top() + RULER_H), Pos2::new(x, rect.bottom())], Stroke::new(1.0, MARKER.gamma_multiply(0.55)));
            bp.add(Shape::convex_polygon(
                vec![Pos2::new(x - 6.0, rect.top() + 1.0), Pos2::new(x + 6.0, rect.top() + 1.0), Pos2::new(x, rect.top() + 12.0)],
                MARKER,
                Stroke::NONE,
            ));
        }

        if self.p.tracks.iter().all(|t| t.clips.is_empty()) {
            bp.text(
                Pos2::new(body.center().x, body.top() + RULER_H + (body.height() - RULER_H) / 2.0),
                Align2::CENTER_CENTER,
                "Timeline kosong. Tap + Import, lalu tap + di media.",
                FontId::proportional(13.0),
                TEXT_DIM,
            );
        }

        // garis snap
        if let Some(s) = self.snap_line {
            let x = g.x(s);
            bp.line_segment(
                [Pos2::new(x, rect.top() + RULER_H), Pos2::new(x, rect.bottom())],
                Stroke::new(1.0, Color32::from_rgb(255, 210, 60)),
            );
        }

        // playhead
        let px = g.x(self.p.playhead);
        bp.line_segment(
            [Pos2::new(px, rect.top()), Pos2::new(px, rect.bottom())],
            Stroke::new(2.0, PLAYHEAD),
        );
        bp.add(Shape::convex_polygon(
            vec![
                Pos2::new(px - 8.0, rect.top()),
                Pos2::new(px + 8.0, rect.top()),
                Pos2::new(px, rect.top() + 15.0),
            ],
            PLAYHEAD,
            Stroke::NONE,
        ));

        // kolom header track (di atas konten yang tergeser)
        painter.rect_filled(Rect::from_min_size(rect.min, Vec2::new(HEADER_W, rect.height())), 0.0, HEADER);
        painter.text(
            Pos2::new(rect.left() + HEADER_W / 2.0, rect.top() + RULER_H / 2.0),
            Align2::CENTER_CENTER,
            Project::timecode(self.p.playhead),
            FontId::monospace(10.5),
            Color32::WHITE,
        );
        for (i, tr) in self.p.tracks.iter().enumerate() {
            let y = g.track_top(i);
            let base = if tr.audio { AUDIO } else { VIDEO };
            painter.rect_filled(Rect::from_min_size(Pos2::new(rect.left(), y), Vec2::new(3.0, g.track_h)), 0.0, base);
            painter.text(
                Pos2::new(rect.left() + 8.0, y + g.track_h / 2.0),
                Align2::LEFT_CENTER,
                &tr.name,
                FontId::proportional(12.5),
                Color32::from_gray(215),
            );
            let r = (g.track_h * 0.22).clamp(4.5, 7.0);
            let cy = y + g.track_h / 2.0;
            let dim = Color32::from_gray(95);
            let on_col = |on: bool, c: Color32| if on { c } else { dim };
            draw_glyph(&painter, Pos2::new(rect.left() + 39.0, cy), r, Glyph::Lock, on_col(tr.lock, Color32::from_rgb(255, 200, 80)));
            let gl = if tr.audio { Glyph::Speaker } else { Glyph::Eye };
            draw_glyph(&painter, Pos2::new(rect.left() + 58.0, cy), r, gl, if tr.off { dim } else { Color32::from_gray(225) });
            if tr.audio {
                draw_glyph(&painter, Pos2::new(rect.left() + 77.0, cy), r, Glyph::Solo, on_col(tr.solo, ACCENT));
            }
            painter.line_segment([Pos2::new(rect.left(), y + g.track_h), Pos2::new(rect.left() + HEADER_W, y + g.track_h)], Stroke::new(1.0, LINE));
        }
    }
}
