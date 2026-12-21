//! Media Pool (kiri): media, teks, solid, look, transisi.

use crate::grade::Look;
use crate::model::*;
use crate::theme::*;
use crate::{ClipForge, PoolTab};
use egui::{Align2, Color32, FontId, Pos2, Rect, RichText, ScrollArea, Sense, Vec2};

const SWATCHES: [[u8; 3]; 8] = [
    [0, 0, 0],
    [255, 255, 255],
    [220, 50, 50],
    [255, 140, 30],
    [240, 210, 50],
    [60, 180, 90],
    [50, 120, 230],
    [150, 80, 200],
];

fn fmt_dur(d: f64) -> String {
    let s = d.round() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

impl ClipForge {
    fn apply_to_selected(&mut self, ctx: &egui::Context, f: impl FnOnce(&mut Clip)) {
        match self.tl.p.selected {
            Some(sel) if self.tl.p.clip(sel).is_some() => {
                self.tl.p.push_undo();
                f(&mut self.tl.p.tracks[sel.0].clips[sel.1]);
            }
            _ => self.say(ctx, "Pilih clip di timeline dulu".into()),
        }
    }

    pub(crate) fn add_text_preset(&mut self, i: usize) {
        self.tl.p.add_text();
        let Some(sel) = self.tl.p.selected else { return };
        let c = &mut self.tl.p.tracks[sel.0].clips[sel.1];
        match i {
            0 => {
                c.text = "Judul".into();
                c.font = 0.16;
                c.style.bold = true;
                c.style.shadow = true;
            }
            1 => {
                c.name = "Lower third".into();
                c.text = "Nama\nJabatan".into();
                c.font = 0.07;
                c.pos_x.base = -0.2;
                c.pos_y.base = 0.3;
                c.style.boxed = true;
                c.trans_in = Trans::SlideRight;
                c.trans_len = 0.5;
            }
            2 => {
                c.name = "Subtitle".into();
                c.text = "Subtitle".into();
                c.font = 0.055;
                c.pos_y.base = 0.4;
                c.style.outline = true;
            }
            _ => {}
        }
    }

    pub(crate) fn pool(&mut self, ui: &mut egui::Ui) {
        panel_header(ui, "Media Pool");
        let ctx = ui.ctx().clone();
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(58.0);
                ui.add_space(4.0);
                for (t, l) in [
                    (PoolTab::Media, "Media"),
                    (PoolTab::Text, "Teks"),
                    (PoolTab::Solid, "Solid"),
                    (PoolTab::Looks, "Look"),
                    (PoolTab::Trans, "Transisi"),
                ] {
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(58.0, 26.0), Sense::click());
                    if self.pool_tab == t {
                        ui.painter().rect_filled(r, 4.0, Color32::from_rgb(48, 51, 58));
                        ui.painter().rect_filled(Rect::from_min_size(r.left_top(), Vec2::new(3.0, r.height())), 1.0, ACCENT);
                    }
                    ui.painter().text(
                        Pos2::new(r.left() + 9.0, r.center().y),
                        Align2::LEFT_CENTER,
                        l,
                        FontId::proportional(11.5),
                        if self.pool_tab == t { Color32::WHITE } else { TEXT_DIM },
                    );
                    if resp.clicked() {
                        self.pool_tab = t;
                    }
                }
            });
            ui.separator();
            ui.vertical(|ui| {
                ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.pool_tab {
                    PoolTab::Media => self.pool_media(ui),
                    PoolTab::Text => {
                        for (i, l) in ["Judul besar", "Lower third", "Subtitle", "Teks polos"].iter().enumerate() {
                            if ui.add_sized([ui.available_width(), 30.0], egui::Button::new(*l)).clicked() {
                                self.add_text_preset(i);
                                self.ins = crate::InsTab::Video;
                            }
                        }
                        ui.label(RichText::new("Ditaruh di playhead, track video teratas").small().color(TEXT_DIM));
                    }
                    PoolTab::Solid => {
                        ui.label(RichText::new("Matte warna solid").small().color(TEXT_DIM));
                        ui.horizontal_wrapped(|ui| {
                            for col in SWATCHES {
                                let (r, resp) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
                                ui.painter().rect_filled(r, 6.0, Color32::from_rgb(col[0], col[1], col[2]));
                                ui.painter().rect_stroke(r, 6.0, egui::Stroke::new(1.0, Color32::from_gray(80)));
                                if resp.clicked() {
                                    self.tl.p.add_solid(col);
                                }
                            }
                        });
                    }
                    PoolTab::Looks => {
                        ui.label(RichText::new("Terapkan ke clip terpilih").small().color(TEXT_DIM));
                        for l in Look::ALL {
                            if ui.add_sized([ui.available_width(), 28.0], egui::Button::new(l.label())).clicked() {
                                self.apply_to_selected(&ctx, |c| {
                                    c.grade.look = l;
                                    c.grade.look_amt = 1.0;
                                });
                            }
                        }
                    }
                    PoolTab::Trans => {
                        ui.label(RichText::new("Masuk / Keluar pada clip terpilih").small().color(TEXT_DIM));
                        for t in Trans::ALL {
                            ui.horizontal(|ui| {
                                ui.add_sized([74.0, 24.0], egui::Label::new(t.label()));
                                if ui.small_button("Masuk").clicked() {
                                    self.apply_to_selected(&ctx, |c| c.trans_in = t);
                                }
                                if ui.small_button("Keluar").clicked() {
                                    self.apply_to_selected(&ctx, |c| c.trans_out = t);
                                }
                            });
                        }
                    }
                });
            });
        });
    }

    fn pool_media(&mut self, ui: &mut egui::Ui) {
        if primary_button(ui, "+ Import").clicked() {
            self.browser.open();
        }
        if self.media.is_empty() {
            ui.add_space(6.0);
            ui.weak("Belum ada media.");
            return;
        }
        let mut add: Option<usize> = None;
        let tile = Vec2::new(86.0, 62.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            for (i, m) in self.media.iter().enumerate() {
                let (rect, resp) = ui.allocate_exact_size(tile, Sense::click());
                let p = ui.painter_at(rect);
                let base = kind_color(m.kind);
                p.rect_filled(rect, 5.0, base.gamma_multiply(0.45));
                p.rect_filled(Rect::from_min_max(rect.min, Pos2::new(rect.max.x, rect.min.y + rect.height() * 0.5)), 5.0, base.gamma_multiply(0.25));
                let g = match m.kind {
                    Kind::Video => Glyph::Play,
                    Kind::Audio => Glyph::Wave,
                    _ => Glyph::Eye,
                };
                draw_glyph(&p, Pos2::new(rect.center().x, rect.top() + 22.0), 10.0, g, Color32::from_white_alpha(210));
                if m.kind != Kind::Image {
                    p.text(rect.right_top() + Vec2::new(-4.0, 3.0), Align2::RIGHT_TOP, fmt_dur(m.duration), FontId::monospace(9.0), Color32::from_white_alpha(200));
                }
                let band = Rect::from_min_max(Pos2::new(rect.min.x, rect.max.y - 16.0), rect.max);
                p.rect_filled(band, 5.0, Color32::from_black_alpha(150));
                p.with_clip_rect(band).text(Pos2::new(band.left() + 4.0, band.center().y), Align2::LEFT_CENTER, &m.name, FontId::proportional(9.5), Color32::WHITE);
                if resp.is_pointer_button_down_on() {
                    p.rect_stroke(rect, 5.0, egui::Stroke::new(2.0, ACCENT));
                }
                if resp.clicked() {
                    add = Some(i);
                }
            }
        });
        ui.label(RichText::new("Tap media untuk menaruh di timeline").small().color(TEXT_DIM));
        if let Some(i) = add {
            let m = self.media[i].clone();
            self.tl.p.add_media(&m);
        }
    }
}
