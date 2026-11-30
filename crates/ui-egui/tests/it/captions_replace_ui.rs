//! Find and replace in the Text panel's Captions tab: while searching, a replace row appears under
//! the search field; Replace All asks for a second click, then rewrites every match in one undo step.

use std::sync::mpsc::{Sender, channel};

use egui_kittest::Harness;
use filmcraft_engine::Session;
use filmcraft_ui_egui::FilmcraftApp;
use filmcraft_ui_egui::control::ControlRequest;
use serde_json::{Value, json};

struct Driver {
    harness: Harness<'static, FilmcraftApp>,
    tx: Sender<ControlRequest>,
}

impl Driver {
    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            let ctx = self.harness.ctx.clone();
            let mut raw = std::mem::take(self.harness.input_mut());
            eframe::App::raw_input_hook(self.harness.state_mut(), &ctx, &mut raw);
            *self.harness.input_mut() = raw;
            self.harness.step();
        }
    }
    fn ok(&mut self, method: &str, params: Value) -> Value {
        let (req, reply) = ControlRequest::new(method, params.clone());
        self.tx.send(req).expect("control channel");
        for _ in 0..600 {
            self.frames(1);
            if let Ok(r) = reply.try_recv() {
                assert_eq!(r["ok"], true, "{method} {params}: {r}");
                return r["result"].clone();
            }
        }
        panic!("no reply to {method} {params}");
    }
    fn exec(&mut self, command: &str, params: Value) -> Value {
        self.ok("engine.execute", json!({"command": command, "params": params}))
    }
    fn ids(&mut self, prefix: &str) -> Vec<String> {
        self.frames(1);
        let v = self.ok("ui.elements", json!({"prefix": prefix}));
        v.as_array().expect("elements").iter().filter_map(|e| e["id"].as_str().map(str::to_string)).collect()
    }
    fn captions(&mut self) -> Vec<Value> {
        let r = self.exec("captions.list", json!({}));
        r["tracks"][0]["captions"].as_array().expect("captions").clone()
    }
}

#[test]
fn replace_all_rewrites_every_match_and_one_undo_brings_them_back() {
    let dir = std::env::temp_dir().join(format!("filmcraft-caption-replace-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let srt = dir.join("claude.srt");
    std::fs::write(
        &srt,
        "1\n00:00:01,000 --> 00:00:02,500\n模型开始赚钱\n\n2\n00:00:03,000 --> 00:00:04,000\n模型还在投入\n\n3\n00:00:04,500 --> 00:00:05,500\n无关的一行\n",
    )
    .expect("write srt");

    let mut session = Session::default();
    session.execute("file.openDemoProject", json!({})).expect("demo project");
    let (tx, rx) = channel();
    let app = FilmcraftApp::new(session).with_control(rx);
    let harness = Harness::builder().with_size(egui::vec2(1600.0, 980.0)).with_max_steps(10_000).build_eframe(move |cc| {
        filmcraft_ui_egui::framework::install_headless(&cc.egui_ctx);
        app
    });
    let mut d = Driver { harness, tx };
    d.frames(4);
    d.exec("captions.import", json!({"path": srt.to_string_lossy()}));
    assert_eq!(d.captions().len(), 3);

    d.ok("ui.panel.show", json!({"panel": "Text"}));
    d.frames(2);
    // no replace row until something is searched for
    assert!(!d.ids("text.captions.").iter().any(|s| s == "text.captions.replaceWith"), "the replace row waits for a search");

    d.ok("ui.click", json!({"id": "text.captions.search"}));
    d.ok("ui.type", json!({"text": "模型"}));
    d.frames(3);
    assert!(d.ids("text.captions.").iter().any(|s| s == "text.captions.replaceWith"), "searching reveals the replace row");

    d.ok("ui.click", json!({"id": "text.captions.replaceWith"}));
    d.ok("ui.type", json!({"text": "大模型"}));
    d.frames(2);
    // Replace All is a two-step commit: the first click only arms it
    d.ok("ui.click", json!({"id": "text.captions.replaceAll"}));
    d.frames(2);
    let caps = d.captions();
    assert_eq!(caps[0]["text"], "模型开始赚钱", "the first click must not replace anything");
    d.ok("ui.click", json!({"id": "text.captions.replaceAll"}));
    d.frames(4);
    let caps = d.captions();
    assert_eq!(caps[0]["text"], "大模型开始赚钱", "{caps:?}");
    assert_eq!(caps[1]["text"], "大模型还在投入", "{caps:?}");
    assert_eq!(caps[2]["text"], "无关的一行", "an untouched caption stays");

    d.exec("edit.undo", json!({}));
    let caps = d.captions();
    assert_eq!(caps[0]["text"], "模型开始赚钱", "one undo restores both replacements");
    assert_eq!(caps[1]["text"], "模型还在投入");
}
