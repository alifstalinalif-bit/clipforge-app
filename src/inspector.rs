//! Panel Inspector (kanan): Video / Audio / Warna / Efek untuk clip terpilih.

use crate::grade::Look;
use crate::model::*;
use crate::theme::*;
use crate::widgets::*;
use crate::{ClipForge, InsTab};
use egui::{Color32, RichText, ScrollArea, Sense, Vec2};

impl ClipForge {
    pub(crate) fn inspector(&mut self, ui: &mut egui::Ui) {
        panel_header(ui, "Inspector");
        ui.horizontal(|ui| {
            for (t, l) in [(InsTab::Video, "Video"), (InsTab::Audio, "Audio"), (InsTab::Color, "Warna"), (InsTab::Effects, "Efek")] {
                if chip(ui, l, self.ins == t).clicked() {
                    self.ins = t;
                }
            }
        });
        ui.add_space(2.0);

        let Some(sel) = self.tl.p.selected else {
            ui.add_space(8.0);
            ui.weak("Tap sebuah clip di timeline");
            ui.weak("untuk mengedit propertinya.");
            return;
        };
        let Some(orig) = self.tl.p.clip(sel).cloned() else { return };
        let mut c = orig;
        let lt = c.local(self.tl.p.playhead).clamp(0.0, c.len);
        let ease = c.ease;
        let tab = self.ins;
        let show_scopes = self.scopes;
        let mut e = Edit::default();
        let mut open_text = false;
        let is_vis = matches!(c.kind, Kind::Video | Kind::Image);

        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(if c.kind == Kind::Text && !c.solid { "Teks" } else { c.name.as_str() }).strong());
                ui.label(RichText::new(c.kind.label()).small().color(kind_color(c.kind)));
            });
            if c.link != 0 {
                ui.label(RichText::new("Video + audio terhubung").small().color(TEXT_DIM));
            }
            match tab {
                InsTab::Video => {
                    if c.kind == Kind::Text && !c.solid {
                        egui::CollapsingHeader::new("Teks").default_open(true).show(ui, |ui| {
                            ui.label(RichText::new(if c.text.is_empty() { "(kosong)" } else { c.text.as_str() }).size(13.0));
                            if ui.button("Ubah teks...").clicked() {
                                open_text = true;
                            }
                            e.or(drag_row(ui, "Ukuran", &mut c.font, 0.02..=0.6, 0.002, ""));
                            ui.horizontal(|ui| {
                                ui.add_sized([LABEL_W, 20.0], egui::Label::new(RichText::new("Warna").color(TEXT_DIM)));
                                let r = ui.color_edit_button_srgb(&mut c.color);
                                e.began |= r.drag_started() || r.clicked();
                                e.changed |= r.changed();
                            });
                            ui.horizontal_wrapped(|ui| {
                                for (lbl, f) in [
                                    ("Tebal", &mut c.style.bold),
                                    ("Outline", &mut c.style.outline),
                                    ("Bayangan", &mut c.style.shadow),
                                    ("Kotak", &mut c.style.boxed),
                                ] {
                                    let r = ui.toggle_value(f, lbl);
                                    e.began |= r.clicked();
                                    e.changed |= r.changed();
                                }
                            });
                        });
                    }
                    if c.solid {
                        egui::CollapsingHeader::new("Matte").default_open(true).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.add_sized([LABEL_W, 20.0], egui::Label::new(RichText::new("Warna").color(TEXT_DIM)));
                                let r = ui.color_edit_button_srgb(&mut c.color);
                                e.began |= r.drag_started() || r.clicked();
                                e.changed |= r.changed();
                            });
                        });
                    }
                    if c.kind != Kind::Audio {
                        egui::CollapsingHeader::new("Transform").default_open(true).show(ui, |ui| {
                            ui.label(RichText::new("Tap belah ketupat = keyframe").small().color(TEXT_DIM));
                            e.or(anim_row(ui, "Posisi X", &mut c.pos_x, lt, ease, 100.0, -200.0..=200.0, 0.5, " %"));
                            e.or(anim_row(ui, "Posisi Y", &mut c.pos_y, lt, ease, 100.0, -200.0..=200.0, 0.5, " %"));
                            e.or(anim_row(ui, "Skala", &mut c.scale, lt, ease, 100.0, 5.0..=800.0, 1.0, " %"));
                            e.or(anim_row(ui, "Rotasi", &mut c.rot, lt, ease, 1.0, -720.0..=720.0, 0.5, " °"));
                            let r = ui.checkbox(&mut c.ease, "Ease (gerakan halus)");
                            e.began |= r.clicked();
                            e.changed |= r.changed();
                        });
                        egui::CollapsingHeader::new("Compositing").default_open(false).show(ui, |ui| {
                            e.or(anim_row(ui, "Opacity", &mut c.opacity, lt, ease, 100.0, 0.0..=100.0, 0.5, " %"));
                        });
                        egui::CollapsingHeader::new("Crop & Flip").default_open(false).show(ui, |ui| {
                            for (i, l) in ["Kiri", "Atas", "Kanan", "Bawah"].iter().enumerate() {
                                let mut v = c.crop[i] * 100.0;
                                let ed = drag_row(ui, l, &mut v, 0.0..=45.0, 0.3, " %");
                                if ed.changed {
                                    c.crop[i] = v / 100.0;
                                }
                                e.or(ed);
                            }
                            ui.horizontal(|ui| {
                                let r = ui.toggle_value(&mut c.flip_h, "Flip H");
                                e.began |= r.clicked();
                                e.changed |= r.changed();
                                let r = ui.toggle_value(&mut c.flip_v, "Flip V");
                                e.began |= r.clicked();
                                e.changed |= r.changed();
                                if ui.button("Reset").clicked() {
                                    c.crop = [0.0; 4];
                                    c.flip_h = false;
                                    c.flip_v = false;
                                    e.began = true;
                                    e.changed = true;
                                }
                            });
                        });
                        egui::CollapsingHeader::new("Transisi").default_open(false).show(ui, |ui| {
                            for (id, lbl) in [(0, "Masuk"), (1, "Keluar")] {
                                ui.horizontal(|ui| {
                                    ui.add_sized([LABEL_W, 20.0], egui::Label::new(RichText::new(lbl).color(TEXT_DIM)));
                                    let cur = if id == 0 { c.trans_in } else { c.trans_out };
                                    egui::ComboBox::from_id_salt(("trans", id)).selected_text(cur.label()).show_ui(ui, |ui| {
                                        for t in Trans::ALL {
                                            let mut v = cur;
                                            if ui.selectable_value(&mut v, t, t.label()).clicked() {
                                                if id == 0 {
                                                    c.trans_in = t;
                                                } else {
                                                    c.trans_out = t;
                                                }
                                                e.began = true;
                                                e.changed = true;
                                            }
                                        }
                                    });
                                });
                            }
                            e.or(slider_row(ui, "Durasi", &mut c.trans_len, 0.1..=3.0, 0.6));
                        });
                    }
                    egui::CollapsingHeader::new("Label warna").default_open(false).show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for i in 0..LABELS {
                                let (r, resp) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
                                let col = if i == 0 { kind_color(c.kind) } else { LABEL_COLORS[i] };
                                ui.painter().rect_filled(r, 4.0, col);
                                if c.label as usize == i {
                                    ui.painter().rect_stroke(r.expand(1.0), 4.0, egui::Stroke::new(1.5, Color32::WHITE));
                                }
                                if resp.clicked() {
                                    c.label = i as u8;
                                    e.began = true;
                                    e.changed = true;
                                }
                            }
                        });
                    });
                    egui::CollapsingHeader::new("Waktu").default_open(c.kind == Kind::Audio).show(ui, |ui| {
                        let mut st = c.start as f32;
                        let ed = drag_row(ui, "Mulai", &mut st, 0.0..=36000.0, 0.05, " s");
                        if ed.changed {
                            c.start = st as f64;
                        }
                        e.or(ed);
                        let max = (c.max_len().min(36000.0)) as f32;
                        let mut len = c.len as f32;
                        let ed = drag_row(ui, "Durasi", &mut len, 0.1..=max.max(0.1), 0.05, " s");
                        if ed.changed {
                            c.len = len as f64;
                        }
                        e.or(ed);
                        if (c.kind == Kind::Video || c.kind == Kind::Audio) && !c.freeze {
                            let mut sp = c.speed;
                            let ed = drag_row(ui, "Kecepatan", &mut sp, 0.25..=4.0, 0.01, " x");
                            if ed.changed {
                                c.set_speed(sp);
                            }
                            e.or(ed);
                        }
                        e.or(drag_row(ui, "Fade in", &mut c.fade_in, 0.0..=5.0, 0.05, " s"));
                        e.or(drag_row(ui, "Fade out", &mut c.fade_out, 0.0..=5.0, 0.05, " s"));
                    });
                }
                InsTab::Audio => {
                    if c.kind == Kind::Audio || c.kind == Kind::Video {
                        e.or(slider_row(ui, "Volume", &mut c.volume, 0.0..=1.0, 1.0));
                        if c.kind == Kind::Audio {
                            e.or(slider_row(ui, "Pan", &mut c.pan, -1.0..=1.0, 0.0));
                            e.or(slider_row(ui, "Fade in", &mut c.fade_in, 0.0..=5.0, 0.0));
                            e.or(slider_row(ui, "Fade out", &mut c.fade_out, 0.0..=5.0, 0.0));
                            ui.label(RichText::new("Solo / mute: ikon di header track").small().color(TEXT_DIM));
                        } else {
                            ui.label(RichText::new("Pan dan fade audio diatur di clip audio (A1)").small().color(TEXT_DIM));
                        }
                    } else {
                        ui.weak("Clip ini tidak punya audio.");
                    }
                }
                InsTab::Color => {
                    if !is_vis {
                        ui.weak("Koreksi warna hanya untuk video / gambar.");
                    } else {
                        let g = &mut c.grade;
                        let avail = ui.available_width();
                        let wsz = ((avail - 30.0) / 3.0).clamp(44.0, 66.0);
                        ui.horizontal(|ui| {
                            e.or(color_wheel(ui, "lift", "Lift", &mut g.lift, wsz));
                            e.or(color_wheel(ui, "gamma", "Gamma", &mut g.gamma, wsz));
                            e.or(color_wheel(ui, "gain", "Gain", &mut g.gain, wsz));
                        });
                        e.or(slider_row(ui, "Eksposur", &mut g.exposure, -2.0..=2.0, 0.0));
                        e.or(slider_row(ui, "Kontras", &mut g.contrast, 0.0..=2.0, 1.0));
                        e.or(slider_row(ui, "Kecerahan", &mut g.bright, -1.0..=1.0, 0.0));
                        e.or(slider_row(ui, "Saturasi", &mut g.sat, 0.0..=2.0, 1.0));
                        e.or(slider_row(ui, "Suhu", &mut g.temp, -1.0..=1.0, 0.0));
                        e.or(slider_row(ui, "Tint", &mut g.tint, -1.0..=1.0, 0.0));
                        egui::CollapsingHeader::new("Kurva").default_open(false).show(ui, |ui| {
                            e.or(slider_row(ui, "Bayangan", &mut g.curve[0], -0.3..=0.3, 0.0));
                            e.or(slider_row(ui, "Tengah", &mut g.curve[1], -0.3..=0.3, 0.0));
                            e.or(slider_row(ui, "Terang", &mut g.curve[2], -0.3..=0.3, 0.0));
                        });
                        egui::CollapsingHeader::new("Look").default_open(true).show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                for l in Look::ALL {
                                    if chip(ui, l.label(), g.look == l).clicked() {
                                        g.look = l;
                                        e.began = true;
                                        e.changed = true;
                                    }
                                }
                            });
                            if g.look != Look::None {
                                e.or(slider_row(ui, "Intensitas", &mut g.look_amt, 0.0..=1.0, 1.0));
                            }
                        });
                        if ui.button("Reset warna").clicked() {
                            let keep = (g.blur, g.sharpen, g.vignette);
                            *g = crate::grade::Grade::default();
                            g.blur = keep.0;
                            g.sharpen = keep.1;
                            g.vignette = keep.2;
                            e.began = true;
                            e.changed = true;
                        }
                        if c.kind == Kind::Image {
                            ui.label(RichText::new("Koreksi warna gambar belum aktif").small().color(TEXT_DIM));
                        }
                        if show_scopes {
                            ui.add_space(4.0);
                            self.scope_ui(ui);
                        }
                    }
                }
                InsTab::Effects => {
                    if !is_vis {
                        ui.weak("Efek hanya untuk video / gambar.");
                    } else {
                        let g = &mut c.grade;
                        e.or(slider_row(ui, "Blur", &mut g.blur, 0.0..=1.0, 0.0));
                        e.or(slider_row(ui, "Sharpen", &mut g.sharpen, 0.0..=1.0, 0.0));
                        e.or(slider_row(ui, "Vignette", &mut g.vignette, 0.0..=1.0, 0.0));
                        if ui.button("Reset efek").clicked() {
                            g.blur = 0.0;
                            g.sharpen = 0.0;
                            g.vignette = 0.0;
                            e.began = true;
                            e.changed = true;
                        }
                        if c.kind == Kind::Image {
                            ui.label(RichText::new("Efek gambar belum aktif").small().color(TEXT_DIM));
                        }
                    }
                }
            }
        });

        if e.began {
            self.tl.p.push_undo();
        }
        if e.changed {
            self.tl.p.tracks[sel.0].clips[sel.1] = c;
        }
        if open_text {
            self.tl.p.push_undo();
            self.editing_text = true;
        }
    }

    /// Histogram + waveform dari frame video terakhir yang tampil.
    pub(crate) fn scope_ui(&self, ui: &mut egui::Ui) {
        match &self.scope {
            Some(s) => {
                let w = ui.available_width();
                draw_histogram(ui, &s.hist, Vec2::new(w, 54.0));
                ui.add_space(3.0);
                draw_waveform(ui, &s.grid, s.max, SCOPE_COLS, SCOPE_ROWS, Vec2::new(w, 64.0));
            }
            None => {
                ui.weak("Scopes: belum ada frame video.");
            }
        }
    }
}

pub const SCOPE_COLS: usize = 96;
pub const SCOPE_ROWS: usize = 48;
