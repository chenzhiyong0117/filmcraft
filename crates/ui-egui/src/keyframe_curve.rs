//! The keyframe ease curve editor: a window over one segment between two keyframes, with the two
//! Bezier handles drawn on a time/value graph and the built-in ease library beside it.
//!
//! Opened by double-clicking a keyframe in Effect Controls (or its context menu's "Ease Curve…").
//! It edits a [`CurveDraft`] and writes `effects.setKeyframeCurve` on Apply, so the whole curve is
//! one undo step. The handles are the same four numbers CSS `cubic-bezier()` takes, which is what
//! eases from Kease and Flow hand out: `y` may leave 0..1, and that is overshoot.
//!
//! Automation ids: `kfcurve.handle.out`, `kfcurve.handle.in`, `kfcurve.preset.<id>`,
//! `kfcurve.apply`, `kfcurve.cancel`.

use egui::{Color32, Pos2, Rect, Sense, Stroke, Vec2};
use filmcraft_project::{EASE_PRESETS, EasePreset, Interpolation, Keyframe};
use serde_json::json;

use crate::FilmcraftApp;

/// What the window is editing: one segment, and the two handles as they stand.
#[derive(Clone, Debug)]
pub struct CurveDraft {
    pub clip: u64,
    pub effect: usize,
    pub param: String,
    pub mask: Option<usize>,
    /// Media time of the keyframe the segment starts at, and the one it ends at.
    pub from: i64,
    pub to: i64,
    /// The segment's control points in normalized (time, value) space.
    pub out: [f64; 2],
    pub into: [f64; 2],
    /// Which handle a drag is moving: 0 = out, 1 = in.
    pub dragging: Option<u8>,
}

impl CurveDraft {
    #[allow(clippy::too_many_arguments)]
    pub fn new(clip: u64, effect: usize, param: String, mask: Option<usize>, from: i64, to: i64, out: [f64; 2], into: [f64; 2]) -> Self {
        Self { clip, effect, param, mask, from, to, out, into, dragging: None }
    }
}

/// The handles a segment shows before anyone has drawn on it: the flat ones `interp` and the
/// influences describe, so the window opens on the curve the timeline is already playing.
pub fn defaults(start: &Keyframe, end: &Keyframe) -> ([f64; 2], [f64; 2]) {
    let bez = |i: Interpolation| matches!(i, Interpolation::Bezier | Interpolation::AutoBezier | Interpolation::ContinuousBezier);
    let out_on = bez(start.interp) || start.interp == Interpolation::EaseOut;
    let in_on = bez(end.interp) || end.interp == Interpolation::EaseIn || bez(start.interp);
    let out = start.out_curve.unwrap_or(if out_on { [start.out_influence.clamp(0.01, 1.0), 0.0] } else { [1.0 / 3.0, 1.0 / 3.0] });
    let into = end.in_curve.unwrap_or(if in_on { [1.0 - end.in_influence.clamp(0.01, 1.0), 1.0] } else { [2.0 / 3.0, 2.0 / 3.0] });
    (out, into)
}

/// The preset whose handles the draft already is, if any: shown highlighted in the library.
pub fn matching_preset(out: [f64; 2], into: [f64; 2]) -> Option<&'static EasePreset> {
    let close = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() < 0.005 && (a[1] - b[1]).abs() < 0.005;
    EASE_PRESETS.iter().find(|p| {
        let (o, i) = p.handles();
        close(o, out) && close(i, into)
    })
}

const GRAPH: Vec2 = Vec2::new(268.0, 210.0);

/// The graph's value range: enough headroom for the overshoot presets (−0.4 and 1.56 are the ends
/// of the library) without flattening an ordinary ease into a straight line.
const Y_LO: f64 = -0.55;
const Y_HI: f64 = 1.65;

fn to_screen(r: Rect, p: [f64; 2]) -> Pos2 {
    let x = r.min.x + (p[0].clamp(0.0, 1.0) as f32) * r.width();
    let y = r.max.y - (((p[1] - Y_LO) / (Y_HI - Y_LO)) as f32) * r.height();
    Pos2::new(x, y)
}

fn from_screen(r: Rect, p: Pos2) -> [f64; 2] {
    let x = ((p.x - r.min.x) / r.width()).clamp(0.0, 1.0) as f64;
    let y = Y_LO + ((r.max.y - p.y) / r.height()) as f64 * (Y_HI - Y_LO);
    [x, y]
}

/// Draws the window. Returns false when it should close.
pub fn show(app: &mut FilmcraftApp, ctx: &egui::Context) -> bool {
    let Some(mut d) = app.ui.keyframe_curve.clone() else { return false };
    let tk = app.tokens;
    let mut keep = true;
    let mut apply = false;
    let mut elems: Vec<(String, Rect, String)> = Vec::new();

    egui::Window::new(tl!("Ease Curve"))
        .id(egui::Id::unique("keyframe-ease-curve"))
        .collapsible(false)
        .resizable(false)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(crate::widgets::dialog_center(ctx))
        .show(ctx, |ui| {
            ui.label(egui::RichText::new(tl!("Drag the handles: a control point above the top line overshoots")).small().color(tk.text_dim));
            let (r, resp) = ui.allocate_exact_size(GRAPH, Sense::click_and_drag());
            let p = ui.painter_at(r);
            p.rect_filled(r, 4.0, tk.control_well);
            p.rect_stroke(r, 4.0, Stroke::new(1.0, tk.field_border), egui::StrokeKind::Inside);
            // grid at every quarter, with the 0 and 1 value lines stronger (they are what the graph
            // reads against: the start and the end of the segment)
            for i in 1..4 {
                let g = i as f32 / 4.0;
                let x = r.min.x + g * r.width();
                p.line_segment([Pos2::new(x, r.min.y), Pos2::new(x, r.max.y)], Stroke::new(1.0, tk.field_border.gamma_multiply(0.45)));
            }
            for (v, strong) in [(0.0, true), (0.25, false), (0.5, false), (0.75, false), (1.0, true)] {
                let y = to_screen(r, [0.0, v]).y;
                let s = if strong { 1.4 } else { 1.0 };
                p.line_segment([Pos2::new(r.min.x, y), Pos2::new(r.max.x, y)], Stroke::new(s, tk.field_border.gamma_multiply(if strong { 0.9 } else { 0.35 })));
            }
            // the curve, sampled as the renderer evaluates it
            let mut prev = to_screen(r, [0.0, filmcraft_project::keyframe::cubic_bezier_y_for_x(d.out[0], d.out[1], d.into[0], d.into[1], 0.0)]);
            for i in 1..=64 {
                let x = i as f64 / 64.0;
                let y = filmcraft_project::keyframe::cubic_bezier_y_for_x(d.out[0], d.out[1], d.into[0], d.into[1], x);
                let at = to_screen(r, [x, y]);
                p.line_segment([prev, at], Stroke::new(2.0, tk.accent));
                prev = at;
            }
            // handle lines and dots
            let a = Pos2::new(r.min.x, to_screen(r, [0.0, 0.0]).y);
            let b = Pos2::new(r.max.x, to_screen(r, [1.0, 1.0]).y);
            let out_at = to_screen(r, d.out);
            let in_at = to_screen(r, d.into);
            p.line_segment([a, out_at], Stroke::new(1.0, tk.hot_text.gamma_multiply(0.7)));
            p.line_segment([b, in_at], Stroke::new(1.0, tk.hot_text.gamma_multiply(0.7)));
            p.circle_filled(a, 3.0, tk.text_dim);
            p.circle_filled(b, 3.0, tk.text_dim);
            let dot = |p: &egui::Painter, c: Pos2, hot: bool| {
                let col = if hot { tk.hot_text } else { tk.text };
                p.circle_filled(c, 6.0, col);
                p.circle_stroke(c, 6.0, Stroke::new(1.5, tk.control_well));
            };
            let hot_out = d.dragging == Some(0) || resp.hover_pos().is_some_and(|h| h.distance(out_at) < 12.0);
            let hot_in = d.dragging == Some(1) || resp.hover_pos().is_some_and(|h| h.distance(in_at) < 12.0);
            dot(&p, out_at, hot_out);
            dot(&p, in_at, hot_in);
            elems.push(("kfcurve.handle.out".into(), Rect::from_center_size(out_at, Vec2::splat(20.0)), "out".into()));
            elems.push(("kfcurve.handle.in".into(), Rect::from_center_size(in_at, Vec2::splat(20.0)), "in".into()));
            // drag: grab the nearer handle, then follow the pointer until release
            if resp.drag_started()
                && let Some(pos) = resp.interact_pointer_pos()
            {
                d.dragging = Some(if pos.distance(out_at) <= pos.distance(in_at) { 0 } else { 1 });
            }
            if let Some(which) = d.dragging {
                if resp.dragged()
                    && let Some(pos) = resp.interact_pointer_pos()
                {
                    let v = from_screen(r, pos);
                    if which == 0 {
                        d.out = [v[0].clamp(0.0, 1.0), v[1].clamp(-2.0, 3.0)];
                    } else {
                        d.into = [v[0].clamp(0.0, 1.0), v[1].clamp(-2.0, 3.0)];
                    }
                }
                if resp.drag_stopped() || !resp.dragged() {
                    d.dragging = None;
                }
            }
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(format!("out  x {:.2}  y {:.2}     in  x {:.2}  y {:.2}", d.out[0], d.out[1], d.into[0], d.into[1]))
                    .small()
                    .color(tk.text_dim),
            );
            ui.add_space(6.0);
            ui.label(egui::RichText::new(tl!("Presets")).strong());
            let current = matching_preset(d.out, d.into);
            egui::Grid::new("kfcurve-presets").num_columns(2).spacing([6.0, 4.0]).show(ui, |ui| {
                for (i, preset) in EASE_PRESETS.iter().enumerate() {
                    let sel = current.is_some_and(|c| c.id == preset.id);
                    let b = ui.add_sized([128.0, 22.0], egui::Button::selectable(sel, crate::i18n::t(preset.label)));
                    elems.push((format!("kfcurve.preset.{}", preset.id), b.rect, preset.label.to_string()));
                    if b.clicked() {
                        let (o, i2) = preset.handles();
                        d.out = o;
                        d.into = i2;
                    }
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let c = ui.button(tl!("Cancel"));
                elems.push(("kfcurve.cancel".into(), c.rect, "Cancel".into()));
                if c.clicked() {
                    keep = false;
                }
                let o = ui.add(egui::Button::new(egui::RichText::new(tl!("Apply")).color(Color32::WHITE)).fill(tk.accent));
                elems.push(("kfcurve.apply".into(), o.rect, "Apply".into()));
                if o.clicked() {
                    apply = true;
                }
            });
        });
    for (id, r, l) in elems {
        app.auto.add(&id, r, &l);
    }
    if crate::widgets::escape_closes(ctx) {
        keep = false;
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Enter)) && !ctx.egui_wants_keyboard_input() {
        apply = true;
    }
    if apply {
        let mut params = json!({
            "clip": d.clip,
            "effect": d.effect,
            "param": d.param,
            "from": d.from,
            "to": d.to,
            "out": [d.out[0], d.out[1]],
            "in": [d.into[0], d.into[1]],
        });
        if let Some(m) = d.mask {
            params["mask"] = json!(m);
        }
        if let Err(e) = app.session.execute("effects.setKeyframeCurve", params) {
            app.ui.status = e.to_string();
        }
        keep = false;
    }
    if keep {
        app.ui.keyframe_curve = Some(d);
    } else {
        app.ui.keyframe_curve = None;
    }
    keep
}

#[cfg(test)]
mod tests {
    use super::*;
    use filmcraft_time::Tick;

    fn kf(t: i64, interp: Interpolation) -> Keyframe {
        let mut k = Keyframe::new(Tick(t), filmcraft_project::ParamValue::Float(0.0));
        k.interp = interp;
        k
    }

    #[test]
    fn defaults_match_the_shape_the_timeline_plays() {
        let (o, i) = defaults(&kf(0, Interpolation::Linear), &kf(10, Interpolation::Linear));
        assert!((o[0] - 1.0 / 3.0).abs() < 1e-9 && (i[0] - 2.0 / 3.0).abs() < 1e-9);
        let (o, _) = defaults(&kf(0, Interpolation::EaseOut), &kf(10, Interpolation::Linear));
        assert!(o[1].abs() < 1e-9, "a flat handle sits on the value it starts from");
        let mut k = kf(0, Interpolation::Bezier);
        k.out_curve = Some([0.12, 0.9]);
        let (o, _) = defaults(&k, &kf(10, Interpolation::Bezier));
        assert_eq!(o, [0.12, 0.9], "a hand-set handle is what the window opens on");
    }

    #[test]
    fn a_preset_is_found_by_its_handles() {
        let (o, i) = EasePreset::find("backOut").unwrap().handles();
        assert_eq!(matching_preset(o, i).map(|p| p.id), Some("backOut"));
        assert!(matching_preset([0.5, 0.5], [0.5, 0.5]).is_none());
    }

    #[test]
    fn screen_space_round_trips() {
        let r = Rect::from_min_size(Pos2::new(0.0, 0.0), GRAPH);
        for p in [[0.0, 0.0], [1.0, 1.0], [0.33, 1.56], [0.0, -0.4]] {
            let back = from_screen(r, to_screen(r, p));
            assert!((back[0] - p[0]).abs() < 1e-4 && (back[1] - p[1]).abs() < 1e-4, "{p:?} -> {back:?}");
        }
    }
}
