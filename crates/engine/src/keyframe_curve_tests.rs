//! Tests of `effects.setKeyframeCurve`: the ease curve editor's write path. It must set the two
//! handles on the keyframes that bound a segment, be one undo step, and refuse nonsense.

use filmcraft_project::ClipId;
use serde_json::json;

use crate::Session;

fn demo() -> Session {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    s
}

/// The first video clip, with two Opacity keyframes a second apart, keyed at the media times the
/// commands report (a clip's media time at its start is its source in, not zero).
fn animated(s: &mut Session) -> (u64, i64, i64) {
    let it = s.active_sequence().unwrap().video_tracks[0].items[0].clone();
    let clip = it.id.0;
    let fd = filmcraft_time::TICKS_PER_SECOND;
    let mut times = Vec::new();
    for timeline in [it.start.0, it.start.0 + fd] {
        s.execute("playhead.set", json!({"time": timeline})).unwrap();
        let r = s.execute("effects.addKeyframe", json!({"clip": clip, "effect": "opacity", "param": "opacity"})).unwrap();
        times.push(r["mediaTime"].as_i64().unwrap());
    }
    for (i, t) in times.iter().enumerate() {
        let v = if i == 0 { 0.0 } else { 100.0 };
        s.execute("effects.setKeyframe", json!({"clip": clip, "effect": "opacity", "param": "opacity", "mediaTime": t, "value": v})).unwrap();
    }
    s.execute("effects.setInterpolation", json!({"clip": clip, "effect": "opacity", "param": "opacity", "mediaTime": times[0], "interpolation": "bezier"}))
        .unwrap();
    (clip, times[0], times[1])
}

fn curves(s: &Session, clip: u64) -> (Option<[f64; 2]>, Option<[f64; 2]>) {
    let it = s.active_sequence().unwrap().find_item(ClipId(clip)).unwrap().1;
    let p = it.effect("opacity").unwrap().param("opacity").unwrap();
    (p.keyframes[0].out_curve, p.keyframes[p.keyframes.len() - 1].in_curve)
}

#[test]
fn a_curve_is_written_on_both_ends_of_the_segment_and_undoes_in_one_step() {
    let mut s = demo();
    let (clip, from, to) = animated(&mut s);
    let rev = s.revision;
    s.execute(
        "effects.setKeyframeCurve",
        json!({"clip": clip, "effect": "opacity", "param": "opacity", "from": from, "to": to, "out": [0.12, 0.9], "in": [0.8, 0.95]}),
    )
    .unwrap();
    assert_ne!(s.revision, rev, "writing a curve is an edit");
    let (out, into) = curves(&s, clip);
    assert_eq!(out, Some([0.12, 0.9]));
    assert_eq!(into, Some([0.8, 0.95]));
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(curves(&s, clip), (None, None), "one undo takes both handles back");
}

#[test]
fn a_preset_fills_both_handles_and_overshoot_is_kept() {
    let mut s = demo();
    let (clip, from, to) = animated(&mut s);
    s.execute("effects.setKeyframeCurve", json!({"clip": clip, "effect": "opacity", "param": "opacity", "from": from, "to": to, "preset": "backOut"})).unwrap();
    let (out, into) = curves(&s, clip);
    assert_eq!(out, Some([0.34, 1.56]), "y above 1 is overshoot, not clamped away");
    assert_eq!(into, Some([0.64, 1.0]));
}

#[test]
fn values_outside_the_graph_are_clamped_and_junk_is_refused() {
    let mut s = demo();
    let (clip, from, to) = animated(&mut s);
    s.execute(
        "effects.setKeyframeCurve",
        json!({"clip": clip, "effect": "opacity", "param": "opacity", "from": from, "to": to, "out": [-3.0, 9.0], "in": [2.0, -9.0]}),
    )
    .unwrap();
    let (out, into) = curves(&s, clip);
    assert_eq!(out, Some([0.0, 3.0]));
    assert_eq!(into, Some([1.0, -2.0]));
    assert!(
        s.execute("effects.setKeyframeCurve", json!({"clip": clip, "effect": "opacity", "param": "opacity", "from": from, "to": to, "out": [1.0]})).is_err()
    );
    assert!(s.execute("effects.setKeyframeCurve", json!({"clip": clip, "effect": "opacity", "param": "opacity", "from": to, "to": from})).is_err());
    assert!(
        s.execute("effects.setKeyframeCurve", json!({"clip": clip, "effect": "opacity", "param": "opacity", "from": from, "to": to, "preset": "noSuchEase"}))
            .is_err()
    );
    assert!(
        s.execute("effects.setKeyframeCurve", json!({"clip": clip, "effect": "opacity", "param": "opacity", "from": from + 1, "to": to})).is_err(),
        "a segment needs a keyframe at each end"
    );
}

#[test]
fn null_puts_a_side_back_on_its_interpolation() {
    let mut s = demo();
    let (clip, from, to) = animated(&mut s);
    s.execute("effects.setKeyframeCurve", json!({"clip": clip, "effect": "opacity", "param": "opacity", "from": from, "to": to, "preset": "easeInOut"}))
        .unwrap();
    s.execute("effects.setKeyframeCurve", json!({"clip": clip, "effect": "opacity", "param": "opacity", "from": from, "to": to, "out": null})).unwrap();
    let (out, into) = curves(&s, clip);
    assert_eq!(out, None);
    assert_eq!(into, Some([0.58, 1.0]), "the other side keeps what it had");
}
