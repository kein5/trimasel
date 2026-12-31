//! The keyboard wired the way `trimasel.exe` wires it, without VR hardware,
//! a conversion server, or another application's window:
//!
//! - keys go through the no-mode-switch layer (`ModelessEngine`) over one
//!   shared conversion engine;
//! - committed text goes to the focused window through an `OutputSink`
//!   that can refuse it, like a window that runs as administrator;
//! - the menu switches private typing, erases learning, and quits after
//!   erasing saved data;
//! - an application opens a field over the real local endpoint
//!   (`ServerRuntime` and a protocol client), and the same keyboard types
//!   into it.
//!
//! The conversion engine is the small Mozc-like fake of the
//! `trimasel-modeless` tests.

mod common;
#[path = "integration/flick.rs"]
mod flick;
#[path = "integration/gojuon.rs"]
mod gojuon;
#[path = "../../trimasel-modeless/tests/fake/mod.rs"]
mod mozc_like;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::Rig;
use mozc_like::FakeEngine;
use trimasel_conversion::{ConversionEngine, SharedEngine};
use trimasel_modeless::{Language, ModelessControl, ModelessEngine, OverrideStore};
use trimasel_overlay::{
    ConsentText, EngineHost, KeyboardController, LicenseText, MenuServices, ModelStatus,
    RecordingSink, Settings, SinkEvent, SinkMode, TickOutcome,
};
use trimasel_protocol::local::{self, LocalStream};
use trimasel_protocol::message::*;
use trimasel_protocol::{ProtocolClient, ProtocolServer, ServerConfig, ServerRuntime};
use trimasel_ui::{DeliveryMode, KeyKind, PanelView, Target, WordSide};
use trimasel_vr::Hand;

const WAIT: Duration = Duration::from_secs(5);

/// The keyboard with the same parts `trimasel.exe` connects.
struct Wired {
    rig: Rig,
    engine: FakeEngine,
    store: OverrideStore,
    control: ModelessControl,
    mode: Arc<Mutex<SinkMode>>,
    removed: Rc<Cell<u32>>,
    runtime: Option<ServerRuntime>,
}

/// Menu services for headless tests.
struct Services {
    downloads: Option<Rc<Cell<u32>>>,
    conversion: Option<Rc<Cell<Option<trimasel_overlay::ConversionPreferences>>>>,
    removed: Rc<Cell<u32>>,
}

impl MenuServices for Services {
    fn model_status(&self) -> ModelStatus {
        if self.downloads.is_some() {
            ModelStatus::Missing
        } else if self.conversion.is_some() {
            ModelStatus::Ready { active: true }
        } else {
            ModelStatus::Unavailable
        }
    }
    fn apply_conversion(&self, p: trimasel_overlay::ConversionPreferences) -> bool {
        let Some(saved) = &self.conversion else {
            return false;
        };
        saved.set(Some(p));
        true
    }
    fn model_consent(&self, _: trimasel_overlay::UiLanguage) -> ConsentText {
        ConsentText {
            title: "Download Zenz?".into(),
            body: "Offline test model".into(),
            accept: "Download".into(),
            decline: "Not now".into(),
            ..Default::default()
        }
    }
    fn accept_model_download(&self) {
        if let Some(downloads) = &self.downloads {
            downloads.set(downloads.get() + 1);
        }
    }
    fn cancel_model_download(&self) {}
    fn check_model_file(&self) {}
    fn model_folder(&self) -> String {
        String::new()
    }
    fn licenses(&self, _: trimasel_overlay::UiLanguage) -> Vec<LicenseText> {
        vec![LicenseText {
            title: "TRIMASEL (MIT License)".into(),
            body: "MIT License".into(),
        }]
    }
    fn data_folder(&self) -> String {
        "C:/Users/you/AppData/Local/trimasel".into()
    }
    fn remove_user_data(&self) -> Result<(), String> {
        self.removed.set(self.removed.get() + 1);
        Ok(())
    }
}

#[test]
fn conversion_choices_survive_overlay_restart_and_placement_changes() {
    use trimasel_conversion::HistoryMode;
    let path =
        std::env::temp_dir().join(format!("trimasel-conversion-{}.json", std::process::id()));
    let saved = Rc::new(Cell::new(None));
    let start = |settings| {
        let mut rig = Rig::with(settings, Some(path.clone()), common::FakeEngine::new());
        rig.app.controller_mut().set_services(Box::new(Services {
            downloads: None,
            conversion: Some(saved.clone()),
            removed: Rc::default(),
        }));
        rig.click(Hand::Right, Target::Menu);
        rig.click(Hand::Right, Target::MenuItem(5));
        rig
    };
    let mut rig = start(Settings::from_json("{}").unwrap());
    let panel = rig.app.shown_view().unwrap().panel.as_ref().unwrap();
    assert!(!panel.items[0].enabled);
    assert_eq!(panel.items[1].detail, "オン");
    for i in [1, 0, 2, 3, 4] {
        rig.click(Hand::Right, Target::MenuItem(i));
    }
    assert_eq!(saved.get(), None);
    rig.click(Hand::Right, Target::PanelButton(0));
    let p = saved.get().unwrap();
    assert_eq!(p.zenz, Some(false));
    assert!(p.live_conversion && p.feedback_learning);
    assert_eq!(p.history, HistoryMode::ReadOnly);
    assert_eq!(p.delay_ms, Some(600));
    assert_eq!(Settings::load(&path).unwrap().conversion, p);
    rig.click(Hand::Right, Target::PanelButton(0));
    rig.click(Hand::Right, Target::Placement);
    drop(rig);

    let restored = Settings::load(&path).unwrap();
    assert_eq!(restored.conversion, p);
    assert!(!restored.conversion.effective(true).enabled);
    let rig = start(restored);
    let items = &rig.app.shown_view().unwrap().panel.as_ref().unwrap().items;
    assert_eq!(items[0].detail, "オン");
    assert_eq!(items[1].detail, "オフ");
    assert_eq!(items[2].detail, "オン");
    assert_eq!(items[3].detail, "過去の履歴だけ使う");
    assert_eq!(items[4].detail, "600 ミリ秒");
    std::fs::remove_file(path).unwrap();
}

// Aim from in front of the keyboard when it is attached to the other hand.
fn face_controller_keyboard(rig: &mut Rig) {
    use trimasel_vr::{Pose, Vec3};
    rig.backend().frame.controllers[1].aim = Some(Pose::translation(Vec3::new(0.2, 1.1, 0.0)));
}

// A directory in place of config.json makes saves fail even for an administrator.
fn blocked_placement_save(name: &str) -> (Rig, std::path::PathBuf) {
    let path = std::env::temp_dir().join(format!("trimasel-{name}-{}", std::process::id()));
    std::fs::create_dir(&path).unwrap();
    let rig = Rig::with(
        Settings::default(),
        Some(path.clone()),
        common::FakeEngine::new(),
    );
    (rig, path)
}

#[test]
fn placement_warns_once_but_attempts_every_save() {
    use trimasel_overlay::PlacementMode;
    let (mut rig, path) = blocked_placement_save("placement-once");
    rig.click(Hand::Right, Target::Placement);
    assert_eq!(rig.app.placement().mode(), PlacementMode::Head);
    assert!(rig.app.settings_error.is_some());
    let panel = rig.app.shown_view().unwrap().panel.as_ref().unwrap();
    assert_eq!(panel.title, "設定を保存できませんでした");
    rig.click(Hand::Right, Target::Menu);
    rig.click(Hand::Right, Target::Placement);
    assert!(rig.app.settings_error.is_some());
    assert_eq!(rig.app.placement().mode(), PlacementMode::Controller);
    assert!(rig.app.shown_view().unwrap().panel.is_none());

    std::fs::remove_dir(&path).unwrap();
    face_controller_keyboard(&mut rig);
    rig.click(Hand::Right, Target::Placement);
    assert!(rig.app.settings_error.is_none());
    assert_eq!(
        Settings::load(&path).unwrap().placement.mode,
        PlacementMode::Playspace
    );

    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    rig.click(Hand::Right, Target::Placement);
    std::fs::remove_dir(&path).unwrap();
    assert!(rig.app.settings_error.is_some());
    assert!(rig.app.shown_view().unwrap().panel.is_none());
}

#[test]
fn a_placement_warning_waits_until_the_confirmation_and_menu_close() {
    let (mut rig, path) = blocked_placement_save("placement-confirm");
    let removed = Rc::new(Cell::new(0));
    rig.app.controller_mut().set_services(Box::new(Services {
        downloads: None,
        conversion: None,
        removed: removed.clone(),
    }));
    rig.click(Hand::Right, Target::Menu);
    rig.click(Hand::Right, Target::MenuItem(4));
    let before = rig.app.shown_view().unwrap().panel.clone().unwrap();
    assert_eq!(before.title, "保存データをすべて消して終了しますか？");
    rig.click(Hand::Right, Target::Placement);
    std::fs::remove_dir(&path).unwrap();
    assert!(rig.app.settings_error.is_some());
    assert_eq!(rig.app.shown_view().unwrap().panel.as_ref(), Some(&before));
    rig.click(Hand::Right, Target::PanelButton(1));
    assert_eq!(removed.get(), 0);
    assert_eq!(
        rig.app.shown_view().unwrap().panel.as_ref().unwrap().title,
        "メニュー"
    );
    rig.click(Hand::Right, Target::Menu);
    assert_eq!(
        rig.app.shown_view().unwrap().panel.as_ref().unwrap().title,
        "設定を保存できませんでした"
    );
}

#[test]
fn a_successful_save_clears_a_deferred_placement_warning() {
    let (mut rig, path) = blocked_placement_save("placement-recovered");
    rig.click(Hand::Right, Target::Menu);
    rig.click(Hand::Right, Target::Placement);
    assert!(rig.app.settings_error.is_some());
    std::fs::remove_dir(&path).unwrap();
    rig.click(Hand::Right, Target::Placement);
    std::fs::remove_file(path).unwrap();
    assert!(rig.app.settings_error.is_none());
    face_controller_keyboard(&mut rig);
    rig.click(Hand::Right, Target::Menu);
    assert!(rig.app.shown_view().unwrap().panel.is_none());
}

#[test]
fn failed_save_warns_that_the_change_is_only_in_memory() {
    let dir = std::env::temp_dir().join(format!("trimasel-save-failure-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut rig = Rig::with(
        Settings::default(),
        Some(dir.clone()),
        common::FakeEngine::new(),
    );
    rig.app.controller_mut().set_services(Box::new(Services {
        downloads: None,
        conversion: Some(Rc::default()),
        removed: Rc::default(),
    }));
    for t in [
        Target::Menu,
        Target::MenuItem(5),
        Target::MenuItem(2),
        Target::PanelButton(0),
    ] {
        rig.click(Hand::Right, t);
    }
    std::fs::remove_dir(dir).unwrap();
    assert!(rig.app.settings_error.is_some());
    assert!(rig.app.settings().conversion.feedback_learning);
    assert_eq!(
        rig.app.shown_view().unwrap().panel.as_ref().unwrap().title,
        "設定を保存できませんでした"
    );
}

fn endpoint() -> String {
    static N: AtomicU32 = AtomicU32::new(0);
    let n = N.fetch_add(1, Ordering::SeqCst);
    #[cfg(windows)]
    {
        format!(r"\\.\pipe\trimasel-overlay-test-{}-{n}", std::process::id())
    }
    #[cfg(unix)]
    {
        // Both ends run in this process. The Cargo target path alone can
        // exceed the Unix socket address limit.
        std::env::temp_dir()
            .join(format!("trimasel-overlay-{}-{n}.sock", std::process::id()))
            .to_str()
            .unwrap()
            .to_owned()
    }
}

impl Wired {
    /// Generic mode only.
    fn new() -> Self {
        Self::build(false)
    }

    /// With the local protocol server on a real endpoint.
    fn with_server() -> Self {
        Self::build(true)
    }

    fn build(server: bool) -> Self {
        let engine = FakeEngine::default();
        let mut shared = SharedEngine::new(Box::new(engine.clone()));
        shared.start().unwrap();
        let store = OverrideStore::in_memory();
        let control = ModelessControl::new();
        let layer = || ModelessEngine::with_control(shared.clone(), store.clone(), control.clone());

        let sink = RecordingSink::new();
        let (events, mode) = (sink.handle(), sink.mode());
        let mut controller =
            KeyboardController::new(EngineHost::ready(Box::new(layer())), Box::new(sink));
        controller.set_modeless_control(control.clone());
        let removed = Rc::new(Cell::new(0));
        controller.set_services(Box::new(Services {
            downloads: None,
            removed: removed.clone(),
            conversion: None,
        }));
        let runtime = server.then(|| {
            let listener = local::bind(&endpoint()).unwrap();
            let server = ProtocolServer::new(layer(), ServerConfig::default(), Instant::now());
            let (runtime, host_events) = ServerRuntime::start(listener, server);
            controller.attach_host(runtime.host(), host_events);
            runtime
        });
        let rig = Rig::with_controller(
            Settings::default(),
            None,
            controller,
            events,
            Arc::default(),
        );
        Self {
            rig,
            engine,
            store,
            control,
            mode,
            removed,
            runtime,
        }
    }

    fn type_keys(&mut self, text: &str) {
        for c in text.chars() {
            let t = match c {
                ' ' => self.rig.kind(KeyKind::Space),
                '\n' => self.rig.kind(KeyKind::Enter),
                c => self.rig.key(c),
            };
            self.rig.click(Hand::Right, t);
        }
    }

    fn click(&mut self, t: Target) {
        self.rig.click(Hand::Right, t);
    }

    fn view(&self) -> trimasel_ui::KeyboardView {
        self.rig.app.shown_view().expect("rendered").clone()
    }

    fn panel(&self) -> PanelView {
        self.view().panel.expect("a panel is open")
    }

    fn preedit(&self) -> String {
        self.view()
            .preview
            .segments
            .iter()
            .map(|s| s.text.as_str())
            .collect()
    }

    fn candidates(&self) -> Vec<String> {
        self.view().candidates.into_iter().map(|c| c.text).collect()
    }

    fn sent(&self) -> String {
        self.rig
            .sink()
            .into_iter()
            .map(|e| match e {
                SinkEvent::Text(t) => t,
                SinkEvent::Key(k) => format!("<{:?}>", k.key),
            })
            .collect()
    }

    fn engine_calls(&self) -> usize {
        self.engine.log.lock().unwrap().text_calls()
    }

    /// Ticks until `done`, waiting for the server's threads.
    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + WAIT;
        loop {
            self.rig.tick();
            if done(self) {
                return;
            }
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn connect(&self, name: &str) -> ProtocolClient<LocalStream> {
        let runtime = self.runtime.as_ref().expect("server is running");
        let stream = local::connect(runtime.endpoint(), WAIT).unwrap();
        let client = ProtocolClient::new(stream, true).unwrap();
        client
            .send(&ClientMessage::Hello(Hello {
                client_name: name.into(),
                client_version: None,
                capabilities: vec![],
            }))
            .unwrap();
        assert!(matches!(
            client.recv(WAIT).unwrap(),
            ServerMessage::Welcome(_)
        ));
        client
    }
}

fn open(
    client: &ProtocolClient<LocalStream>,
    session: &str,
    field: &str,
    hint: FieldHint,
    text: &str,
) {
    client
        .send(&ClientMessage::OpenKeyboard(OpenKeyboard {
            session_id: session.into(),
            request_id: None,
            field_id: field.into(),
            initial_text: text.into(),
            cursor_pos: None,
            selection_end: None,
            field_hint: hint,
            purpose: None,
            max_length: None,
            anchor_pose: None,
        }))
        .unwrap();
    match client.recv_skipping_pings(WAIT).unwrap() {
        ServerMessage::KeyboardOpened(k) => assert_eq!(k.session_id, session),
        other => panic!("{other:?}"),
    }
}

/// The next message that is not a composition update or a ping.
fn next_event(client: &ProtocolClient<LocalStream>) -> ServerMessage {
    loop {
        match client.recv_skipping_pings(WAIT).unwrap() {
            ServerMessage::CompositionUpdate(_) => {}
            other => return other,
        }
    }
}

fn next_commit(client: &ProtocolClient<LocalStream>) -> Commit {
    match next_event(client) {
        ServerMessage::Commit(c) => c,
        other => panic!("{other:?}"),
    }
}

fn ack(client: &ProtocolClient<LocalStream>, commit: &Commit, accepted: bool) {
    client
        .send(&ClientMessage::CommitAck(CommitAck {
            session_id: commit.session_id.clone(),
            commit_id: commit.commit_id,
            accepted,
            updated_text: None,
            updated_cursor_pos: None,
        }))
        .unwrap();
}

#[test]
fn reopening_zenz_consent_requires_a_fresh_press_from_either_hand() {
    for hand in Hand::ALL {
        let mut w = Wired::new();
        let downloads = Rc::new(Cell::new(0));
        w.rig.app.controller_mut().set_services(Box::new(Services {
            conversion: None,
            removed: Rc::default(),
            downloads: Some(downloads.clone()),
        }));
        w.click(Target::Menu);
        // Back to the keyboard and Download share the first button slot. Open the consent
        // screen with the first hand as the second hand releases Back.
        let accept = Target::PanelButton(0);
        w.rig.aim(Hand::Right, accept);
        w.rig.trigger(Hand::Right, 1.0);
        w.rig.aim(Hand::Left, Target::MenuItem(2));
        w.rig.trigger(Hand::Left, 1.0);
        w.rig.backend().set_trigger(Hand::Right, 0.0);
        w.rig.trigger(Hand::Left, 0.0);
        assert_eq!(downloads.get(), 0);
        let consent = w.panel();
        assert_eq!(consent.title, "Download Zenz?");
        assert!(consent.buttons[0].enabled);
        w.rig.aim(hand, accept);
        w.rig.trigger(hand, 1.0);
        w.rig.click(hand.other(), Target::PanelButton(2));
        assert_eq!(w.panel().title, "メニュー");
        w.rig.click(hand.other(), Target::MenuItem(2));
        assert_eq!(w.panel(), consent);
        w.rig.trigger(hand, 0.0);
        assert_eq!(downloads.get(), 0);
        assert_eq!(w.panel(), consent);

        w.rig.click(hand, accept);
        assert_eq!(downloads.get(), 1);
    }
}

#[test]
fn two_hands_deliver_the_same_mixed_text_once_after_declining_zenz() {
    for alternate in [true, false] {
        let mut w = Wired::new();
        let downloads = Rc::new(Cell::new(0));
        w.rig.app.controller_mut().set_services(Box::new(Services {
            conversion: None,
            removed: Rc::default(),
            downloads: Some(downloads.clone()),
        }));
        w.click(Target::Menu);
        w.click(Target::MenuItem(2));
        assert_eq!(w.panel().title, "Download Zenz?");
        w.click(Target::PanelButton(2));
        assert_eq!(w.panel().title, "メニュー");
        w.click(Target::Menu);

        // Alternate every press, then use the left and right halves of QWERTY.
        for (i, ch) in "kyouha \nhello ame ".chars().enumerate() {
            let key = match ch {
                ' ' => w.rig.kind(KeyKind::Space),
                '\n' => w.rig.kind(KeyKind::Enter),
                _ => w.rig.key(ch),
            };
            let left = if alternate {
                i % 2 == 0
            } else {
                "qwertasdfgzxcvb ".contains(ch)
            };
            w.rig
                .click(if left { Hand::Left } else { Hand::Right }, key);
        }
        assert_eq!(w.sent(), "今日はhello ");
        let index = w.candidates().iter().position(|c| c == "飴").unwrap();
        w.rig.click(Hand::Left, Target::Candidate(index));
        assert_eq!(w.sent(), "今日はhello 飴");
        assert_eq!(downloads.get(), 0);

        // Positive control for the same synthetic consent screen and counter.
        w.click(Target::Menu);
        w.click(Target::MenuItem(2));
        w.click(Target::PanelButton(0));
        assert_eq!(downloads.get(), 1);
    }
}

#[test]
fn keys_convert_without_a_mode_and_reach_the_focused_window() {
    let mut w = Wired::new();
    w.type_keys("kyouha");
    assert_eq!(w.preedit(), "きょうは");
    assert_eq!(w.view().word, Some(WordSide::Japanese));
    w.type_keys(" ");
    assert_eq!(w.preedit(), "今日は");
    assert!(w.candidates().contains(&"京は".to_owned()));
    assert_eq!(w.sent(), "", "nothing is typed before the commit");
    w.type_keys("\n");
    assert_eq!(w.sent(), "今日は");
    assert_eq!(w.view().preview.context, "今日は");
    assert_eq!(w.view().word, None, "no word is being typed");

    // An English word stays as typed; no mode key was pressed.
    w.type_keys("hello");
    assert_eq!(w.preedit(), "hello");
    assert_eq!(w.view().word, Some(WordSide::Latin));
    w.type_keys(" ");
    assert_eq!(w.sent(), "今日はhello ");

    // A candidate picked with the laser is committed and typed.
    w.type_keys("ame ");
    let i = w.candidates().iter().position(|c| c == "飴").unwrap();
    w.click(Target::Candidate(i));
    assert_eq!(w.sent(), "今日はhello 飴");

    // Enter with nothing composed belongs to the focused window.
    w.type_keys("\n");
    assert_eq!(w.sent(), "今日はhello 飴<Enter>");
    assert_eq!(w.view().preview.context, "", "the line was sent");
}

#[test]
fn the_dimmed_text_follows_editing_keys_in_the_focused_window() {
    let mut w = Wired::new();
    let [backspace, enter, left, right] = [
        KeyKind::Backspace,
        KeyKind::Enter,
        KeyKind::Left,
        KeyKind::Right,
    ]
    .map(|kind| w.rig.kind(kind));
    w.type_keys("kyouha \n");
    w.click(backspace);
    assert_eq!(w.sent(), "今日は<Backspace>");
    assert_eq!(w.view().preview.context, "今日");

    // Inside a composition the window's text does not change.
    for key in [backspace, left] {
        w.type_keys("noha");
        w.click(key);
        assert_ne!(w.preedit(), "");
        assert_eq!(w.view().preview.context, "今日");
        let clear = w.rig.kind(KeyKind::Clear);
        w.click(clear);
    }

    // The window refused the key, so its text is still there.
    *w.mode.lock().unwrap() = SinkMode::Block;
    for key in [backspace, enter, left] {
        w.click(key);
        assert_eq!(w.panel().title, "キーを送れませんでした");
        w.click(Target::PanelButton(0));
        assert_eq!(w.view().preview.context, "今日");
    }

    // After an arrow key, other text stands before the cursor.
    *w.mode.lock().unwrap() = SinkMode::Deliver;
    for arrow in [left, right] {
        w.type_keys("hello ");
        assert!(w.view().preview.context.ends_with("hello "));
        w.click(arrow);
        assert_eq!(w.view().preview.context, "");
    }
    w.click(backspace);
    assert_eq!(
        w.sent(),
        "今日は<Backspace>hello <Left>hello <Right><Backspace>"
    );
}

/// What the engine is told about the text before the cursor.
fn told_context(w: &mut Wired) -> String {
    w.type_keys("a");
    let sent = w.engine.log.lock().unwrap().contexts.last().cloned();
    let clear = w.rig.kind(KeyKind::Clear);
    w.click(clear);
    sent.unwrap().0
}

#[test]
fn conversion_follows_editing_keys_the_window_received() {
    let mut w = Wired::new();
    let [backspace, enter, left] =
        [KeyKind::Backspace, KeyKind::Enter, KeyKind::Left].map(|kind| w.rig.kind(kind));

    // A deleted English word no longer makes `no` English.
    w.type_keys("hello ");
    for _ in "hello ".chars() {
        w.click(backspace);
    }
    w.type_keys("no");
    assert_eq!(w.view().word, Some(WordSide::Japanese));
    w.type_keys("\n");
    w.type_keys("kyouha \n");
    w.click(backspace);
    assert_eq!(told_context(&mut w), "の今日");

    // The window refused the key, so its text is still there.
    *w.mode.lock().unwrap() = SinkMode::Block;
    for key in [backspace, left] {
        w.click(key);
        w.click(Target::PanelButton(0));
        assert_eq!(told_context(&mut w), "の今日");
    }
    *w.mode.lock().unwrap() = SinkMode::Deliver;

    // Earlier lines stay useful for the next one. `Backspace` first takes
    // back the line break, then text.
    w.click(enter);
    assert_eq!(told_context(&mut w), "の今日");
    w.click(backspace);
    assert_eq!(told_context(&mut w), "の今日");
    w.click(backspace);
    assert_eq!(told_context(&mut w), "の今");

    // After an arrow key, other text stands before the cursor: a new engine
    // session starts and is told nothing.
    w.type_keys("hello ");
    let told = |w: &Wired| {
        let log = w.engine.log.lock().unwrap();
        (log.sessions_created, log.contexts.len())
    };
    let (sessions, contexts) = told(&w);
    w.click(left);
    w.type_keys("no");
    assert_eq!(w.view().word, Some(WordSide::Japanese));
    assert_eq!(told(&w), (sessions + 1, contexts));
}

#[test]
fn conversion_forgets_text_that_was_refused_and_dropped() {
    let mut w = Wired::new();
    let refuse = |w: &mut Wired, mode: SinkMode, keys: &str, waiting: &str| {
        *w.mode.lock().unwrap() = mode;
        w.type_keys(keys);
        assert_eq!(w.rig.app.controller().undelivered(), waiting);
        *w.mode.lock().unwrap() = SinkMode::Deliver;
    };
    let [send_again, drop_text] = [0, 1].map(Target::PanelButton);

    // The window is still empty, so `no` follows no English word.
    refuse(&mut w, SinkMode::Block, "hello ", "hello ");
    w.click(drop_text);
    w.type_keys("no");
    assert_eq!(w.view().word, Some(WordSide::Japanese));
    w.type_keys("\n");

    // Only the part that did not arrive is forgotten.
    refuse(&mut w, SinkMode::BlockAfter(2), "hello ", "llo ");
    w.click(drop_text);
    assert_eq!(told_context(&mut w), "のhe");

    // Text that arrives in the end stays.
    refuse(&mut w, SinkMode::Block, "ok ", "ok ");
    w.click(send_again);
    assert_eq!(told_context(&mut w), "のheok ");
}

#[test]
fn closing_a_blocked_key_notice_does_not_resume_held_backspace() {
    for hand in Hand::ALL {
        let mut w = Wired::new();
        let delete = w.rig.kind(KeyKind::Backspace);
        w.rig.aim(hand, delete);
        w.rig.trigger(hand, 1.0);
        w.rig.run_ms(600);
        let mut sent = w.rig.sink();
        let backspace = SinkEvent::Key(trimasel_conversion::Key::Backspace.into());
        assert!(sent.len() >= 2 && sent.iter().all(|event| event == &backspace));

        // Only the next repeat fails. A blocked control key has no text to retry.
        *w.mode.lock().unwrap() = SinkMode::Block;
        w.until("blocked Backspace notice", |w| w.view().panel.is_some());
        let notice = w.panel();
        assert_eq!(notice.title, "キーを送れませんでした");
        assert_eq!(notice.buttons.len(), 1);
        assert_eq!(w.rig.app.controller().undelivered(), "");
        *w.mode.lock().unwrap() = SinkMode::Deliver;
        w.rig.click(hand.other(), Target::PanelButton(0));
        assert!(w.view().panel.is_none());

        // Keep holding past the repeat delay even though delivery works again.
        w.rig.run_ms(650);
        w.rig.trigger(hand, 0.0);
        assert_eq!(w.rig.sink(), sent);

        w.rig.click(hand, delete);
        sent.push(backspace);
        assert_eq!(w.rig.sink(), sent);
    }
}

#[test]
fn dropping_a_refused_word_keeps_the_word_being_typed() {
    let mut w = Wired::new();
    // `n` commits the converted word and starts the next one.
    w.type_keys("kyouha ");
    *w.mode.lock().unwrap() = SinkMode::Block;
    w.type_keys("n");
    assert_eq!(w.rig.app.controller().undelivered(), "今日は");
    *w.mode.lock().unwrap() = SinkMode::Deliver;
    w.click(Target::PanelButton(1));
    w.type_keys("o");
    assert_eq!(w.preedit(), "の");
    w.type_keys("\n");
    assert_eq!(told_context(&mut w), "の");
}

#[test]
fn an_arrow_key_an_application_does_not_use_keeps_its_field_context() {
    let mut w = Wired::with_server();
    let client = w.connect("astarot");
    open(&client, "s1", "chat", FieldHint::Chat, "hello ");
    w.until("the field to open", |w| {
        w.rig.app.controller().remote_field().is_some()
    });
    let left = w.rig.kind(KeyKind::Left);
    w.click(left);
    w.type_keys("no");
    w.until("the word", |w| w.preedit() == "no");
    assert_eq!(w.view().word, Some(WordSide::Latin));
    let sent = w.engine.log.lock().unwrap().contexts.last().cloned();
    assert_eq!(sent.unwrap().0, "hello ");
}

#[test]
fn the_word_key_switches_both_ways_and_the_choice_is_learned() {
    let mut w = Wired::new();
    let word_key = w.rig.kind(KeyKind::WordOverride);
    w.type_keys("make");
    assert_eq!(w.preedit(), "まけ");
    assert_eq!(w.view().word, Some(WordSide::Japanese));
    w.click(word_key);
    assert_eq!(w.preedit(), "make");
    assert_eq!(w.view().word, Some(WordSide::Latin));
    w.click(word_key);
    assert_eq!(w.preedit(), "まけ");
    w.click(word_key);
    w.type_keys(" ");
    assert_eq!(w.sent(), "make ");
    assert_eq!(
        w.store.get("make").map(|o| o.prefer),
        Some(Language::English)
    );

    // The next time the word starts on the side that was chosen, even
    // after a Japanese word.
    w.type_keys("ame \n");
    w.type_keys("make");
    assert_eq!(w.preedit(), "make");
    assert_eq!(w.view().word, Some(WordSide::Latin));
}

#[test]
fn a_letter_held_across_a_partial_delivery_notice_needs_a_fresh_press() {
    for held in Hand::ALL {
        for (choice, expected) in [(0, "今日は"), (1, "今")] {
            let mut w = Wired::new();
            w.type_keys("kyouha ");
            let letter = w.rig.key('a');
            w.rig.aim(held, letter);
            w.rig.trigger(held, 1.0);
            assert_eq!(w.view().pressed[held.index()], Some(letter));

            *w.mode.lock().unwrap() = SinkMode::BlockAfter(1);
            w.rig.click(held.other(), w.rig.kind(KeyKind::Enter));
            assert_eq!(w.sent(), "今");
            assert_eq!(w.rig.app.controller().undelivered(), "日は");
            assert!(w.view().panel.is_some());

            // Keep the trigger down until the other hand closes the notice.
            *w.mode.lock().unwrap() = SinkMode::Deliver;
            w.rig.click(held.other(), Target::PanelButton(choice));
            assert!(w.view().panel.is_none());
            assert_eq!(w.rig.app.controller().undelivered(), "");
            w.rig.trigger(held, 0.0);
            assert_eq!(w.sent(), expected);
            assert!(w.preedit().is_empty());

            w.rig.click(held, letter);
            assert_eq!(w.preedit(), "あ");
            assert_eq!(w.sent(), expected);
        }
    }
}

#[test]
fn simultaneous_retry_and_discard_wait_for_a_fresh_choice() {
    for retry_hand in Hand::ALL {
        for choice in [0, 1] {
            let mut w = Wired::new();
            *w.mode.lock().unwrap() = SinkMode::BlockAfter(1);
            w.type_keys("kyouha \n");
            assert_eq!(w.sent(), "今");
            let notice = w.panel();
            let discard_hand = retry_hand.other();
            w.rig.aim(retry_hand, Target::PanelButton(0));
            w.rig.trigger(retry_hand, 1.0);
            w.rig.aim(discard_hand, Target::PanelButton(1));
            w.rig.trigger(discard_hand, 1.0);

            *w.mode.lock().unwrap() = SinkMode::Deliver;
            w.rig.backend().set_trigger(retry_hand, 0.0);
            w.rig.trigger(discard_hand, 0.0);
            w.rig.tick();
            assert_eq!(w.sent(), "今");
            assert_eq!(w.rig.app.controller().undelivered(), "日は");
            assert_eq!(w.panel(), notice);

            w.click(Target::PanelButton(choice));
            assert!(w.view().panel.is_none());
            assert_eq!(w.sent(), if choice == 0 { "今日は" } else { "今" });
        }
    }
}

#[test]
fn partial_resend_cancels_the_other_hands_stale_notice_button() {
    for resend in Hand::ALL {
        let other = resend.other();
        // Simultaneous releases here both request retry.
        for (button, simultaneous) in [(0, true), (0, false), (1, false)] {
            let mut w = Wired::new();
            *w.mode.lock().unwrap() = SinkMode::BlockAfter(1);
            w.type_keys("kyouha \n");
            assert_eq!(w.sent(), "今");
            assert_eq!(w.rig.app.controller().undelivered(), "日は");
            let retry = Target::PanelButton(0);
            let held = Target::PanelButton(button);
            w.rig.aim(other, held);
            w.rig.trigger(other, 1.0);
            w.rig.aim(resend, retry);
            w.rig.trigger(resend, 1.0);
            *w.mode.lock().unwrap() = SinkMode::BlockAfter(1);
            w.rig.backend().set_trigger(resend, 0.0);
            if !simultaneous {
                w.rig.tick();
                *w.mode.lock().unwrap() = SinkMode::Deliver;
            }
            w.rig.trigger(other, 0.0);
            assert_eq!(w.sent(), "今日");
            assert_eq!(w.view().preview.context, "今日");
            assert_eq!(w.rig.app.controller().undelivered(), "は");
            assert_eq!(w.panel().lines.last().unwrap(), "まだ送れていない文字：は");

            *w.mode.lock().unwrap() = SinkMode::Deliver;
            w.click(held);
            assert!(w.view().panel.is_none());
            assert_eq!(w.sent(), if button == 0 { "今日は" } else { "今日" });
        }
    }
}

#[test]
fn text_the_window_refuses_is_kept_and_can_be_sent_again() {
    let mut w = Wired::new();
    *w.mode.lock().unwrap() = SinkMode::Block;
    w.type_keys("kyouha \n");
    assert_eq!(w.sent(), "");
    let p = w.panel();
    assert_eq!(p.title, "文字を送れませんでした");
    assert!(p.modal);
    assert_eq!(p.lines.last().unwrap(), "まだ送れていない文字：今日は");
    assert_eq!(p.buttons[0].label, "もう一度送る");
    assert_eq!(p.buttons[1].label, "この文字を捨てる");
    assert_eq!(w.rig.app.controller().undelivered(), "今日は");
    assert_eq!(w.view().preview.context, "", "not shown as typed");

    // The notice covers the keys, and the menu button is locked.
    let calls = w.engine_calls();
    let a = w.rig.key('a');
    w.click(a);
    w.click(Target::Menu);
    assert_eq!(w.engine_calls(), calls);
    assert_eq!(w.panel().title, "文字を送れませんでした");

    // Still refused: the notice stays and nothing is lost.
    w.click(Target::PanelButton(0));
    assert_eq!(w.rig.app.controller().undelivered(), "今日は");
    assert_eq!(w.panel().title, "文字を送れませんでした");

    *w.mode.lock().unwrap() = SinkMode::BlockAfter(1);
    w.click(Target::PanelButton(0));
    assert_eq!(w.sent(), "今");
    assert_eq!(w.view().preview.context, "今");
    assert_eq!(
        w.panel().lines.last().unwrap(),
        "まだ送れていない文字：日は"
    );
    assert_eq!(w.rig.app.controller().undelivered(), "日は");

    *w.mode.lock().unwrap() = SinkMode::Deliver;
    w.click(Target::PanelButton(0));
    assert_eq!(w.sent(), "今日は");
    assert!(w.view().panel.is_none());
    assert_eq!(w.view().preview.context, "今日は");

    // Part of a commit arrived: only the rest waits, and it can be
    // discarded.
    *w.mode.lock().unwrap() = SinkMode::BlockAfter(2);
    w.type_keys("hello ");
    assert_eq!(w.sent(), "今日はhe");
    assert_eq!(w.rig.app.controller().undelivered(), "llo ");
    assert_eq!(w.view().preview.context, "今日はhe");
    w.click(Target::PanelButton(1));
    assert!(w.view().panel.is_none());
    assert_eq!(w.rig.app.controller().undelivered(), "");

    // A refused key has nothing to send again.
    w.type_keys("\n");
    let p = w.panel();
    assert_eq!(p.title, "キーを送れませんでした");
    assert_eq!(p.buttons.len(), 1);
    w.click(Target::PanelButton(0));
    assert!(w.view().panel.is_none());
    *w.mode.lock().unwrap() = SinkMode::Deliver;
    w.type_keys("\n");
    assert_eq!(w.sent(), "今日はhe<Enter>");
}

#[test]
fn a_refused_commit_survives_closing_the_keyboard() {
    let mut w = Wired::new();
    *w.mode.lock().unwrap() = SinkMode::Block;
    w.type_keys("hello ");
    w.click(Target::Close);
    assert!(!w.rig.app.is_visible());
    w.rig.app.open().unwrap();
    w.rig.tick();
    assert_eq!(
        w.panel().lines.last().unwrap(),
        "まだ送れていない文字：hello"
    );
    *w.mode.lock().unwrap() = SinkMode::Deliver;
    w.click(Target::PanelButton(0));
    assert_eq!(w.sent(), "hello ");
}

#[test]
fn reopening_after_partial_delivery_cancels_a_held_notice_choice() {
    for hand in Hand::ALL {
        for held in [0, 1] {
            let mut w = Wired::new();
            *w.mode.lock().unwrap() = SinkMode::BlockAfter(1);
            w.type_keys("kyouha \n");
            assert_eq!(w.sent(), "今");
            assert_eq!(w.rig.app.controller().undelivered(), "日は");
            let notice = w.panel();

            let button = Target::PanelButton(held);
            w.rig.aim(hand, button);
            w.rig.trigger(hand, 1.0);
            assert_eq!(w.view().pressed[hand.index()], Some(button));
            w.rig.click(hand.other(), Target::Close);
            assert!(!w.rig.app.is_visible());

            *w.mode.lock().unwrap() = SinkMode::Deliver;
            w.rig.app.open().unwrap();
            w.rig.aim(hand, button);
            w.rig.trigger(hand, 0.0);
            assert_eq!(w.panel(), notice);
            assert_eq!(w.sent(), "今");
            assert_eq!(w.rig.app.controller().undelivered(), "日は");

            // Only the new choice counts, even if it reverses the old one.
            let fresh = 1 - held;
            w.rig.click(hand, Target::PanelButton(fresh));
            assert_eq!(w.sent(), if fresh == 0 { "今日は" } else { "今" });
            assert_eq!(w.rig.app.controller().undelivered(), "");
            assert!(w.view().panel.is_none());
        }
    }
}

#[test]
fn the_menu_switch_types_secrets_directly_and_remembers_nothing() {
    let mut w = Wired::new();
    w.type_keys("ame \n");
    assert_eq!(w.view().preview.context, "雨");
    assert!(!w.view().private);

    w.click(Target::Menu);
    let p = w.panel();
    assert_eq!(p.title, "メニュー");
    assert_eq!(p.items[0].label, "パスワードなどを入力する");
    assert_eq!(p.items[0].detail, "オフ");
    w.click(Target::MenuItem(0));
    assert_eq!(w.panel().items[0].detail, "オン：変換せず、覚えません");
    assert!(w.control.is_private());
    // The menu button closes the menu.
    w.click(Target::Menu);
    let v = w.view();
    assert!(v.panel.is_none() && v.private);
    assert_eq!(
        v.preview.context, "",
        "earlier text is not shown next to a secret"
    );

    let controller = w.rig.app.controller_mut();
    controller.set_context("非公開");
    assert!(controller.view().preview.context.is_empty());

    let calls = w.engine_calls();
    w.type_keys("kyouha");
    assert_eq!(w.sent(), "雨kyouha", "every key is typed as it is");
    assert_eq!(w.engine_calls(), calls, "nothing reached the engine");
    let v = w.view();
    assert_eq!(v.preview.context, "", "a secret is never shown again");
    assert!(v.preview.segments.is_empty() && v.candidates.is_empty());
    assert_eq!(v.word, None);
    assert!(w.store.is_empty());

    // A refused secret is counted, not shown.
    *w.mode.lock().unwrap() = SinkMode::Block;
    w.type_keys("x");
    let p = w.panel();
    assert_eq!(p.lines.last().unwrap(), "まだ送れていない文字：1文字");
    w.click(Target::PanelButton(1));
    *w.mode.lock().unwrap() = SinkMode::Deliver;

    // Off again: conversion is back.
    w.click(Target::Menu);
    w.click(Target::MenuItem(0));
    w.click(Target::PanelButton(0));
    assert!(!w.view().private && w.view().panel.is_none());
    let controller = w.rig.app.controller_mut();
    assert!(controller.view().preview.context.is_empty());
    let tail = "あ".repeat(24);
    controller.set_context(&format!("前{tail}"));
    assert_eq!(controller.view().preview.context, tail);
    w.type_keys("ame");
    assert_eq!(w.preedit(), "あめ");
}

#[test]
fn switching_to_private_typing_drops_the_open_composition() {
    let mut w = Wired::new();
    w.type_keys("kyouha");
    assert_eq!(w.preedit(), "きょうは");
    w.click(Target::Menu);
    w.click(Target::MenuItem(0));
    w.click(Target::Menu);
    let v = w.view();
    assert!(v.private && v.preview.segments.is_empty());
    assert_eq!(w.sent(), "", "the composition was not typed");
    w.type_keys("a");
    assert_eq!(w.sent(), "a");
}

#[test]
fn private_typing_in_a_field_drops_the_saved_generic_composition() {
    let mut w = Wired::with_server();
    w.type_keys("kyouha");
    assert_eq!(w.preedit(), "きょうは");

    let client = w.connect("astarot");
    open(&client, "s1", "chat", FieldHint::Chat, "");
    w.until("the field to open", |w| {
        w.rig.app.controller().remote_field().is_some()
    });
    w.click(Target::Menu);
    w.click(Target::MenuItem(0));
    w.click(Target::Menu);

    client
        .send(&ClientMessage::CloseKeyboard(CloseKeyboard {
            session_id: "s1".into(),
            reason: CloseRequestReason::FieldClosed,
        }))
        .unwrap();
    w.until("Generic mode", |w| {
        w.rig.app.controller().remote_field().is_none()
    });
    let v = w.view();
    assert!(v.private);
    assert!(v.preview.segments.is_empty());
    assert!(v.candidates.is_empty() && !v.draft_kept);
    assert_eq!(w.sent(), "");

    w.click(Target::Menu);
    w.click(Target::MenuItem(0));
    w.click(Target::Menu);
    w.type_keys("ame");
    assert_eq!(w.preedit(), "あめ");
}

#[test]
fn learning_is_erased_from_the_menu_after_a_question() {
    let mut w = Wired::new();
    let word_key = w.rig.kind(KeyKind::WordOverride);
    w.type_keys("make");
    w.click(word_key);
    w.type_keys(" ");
    assert!(!w.store.is_empty());

    w.click(Target::Menu);
    w.click(Target::MenuItem(1));
    assert_eq!(w.panel().title, "変換の学習を消しますか？");
    // "Cancel" keeps everything.
    w.click(Target::PanelButton(1));
    assert!(!w.store.is_empty());
    assert_eq!(w.engine.log.lock().unwrap().clears, 0);

    w.click(Target::MenuItem(1));
    w.click(Target::PanelButton(0));
    assert_eq!(w.panel().title, "変換の学習を消しました");
    assert!(w.store.is_empty(), "the 英 / あ choices are gone");
    assert_eq!(w.engine.log.lock().unwrap().clears, 1, "the engine's too");
    w.click(Target::PanelButton(0));
    w.click(Target::PanelButton(0));
    // After a Japanese word, "make" reads as Japanese again.
    w.type_keys("ame \n");
    w.type_keys("make");
    assert_eq!(w.preedit(), "まけ", "back to the default");
}

#[test]
fn erasing_learning_reports_a_stopped_conversion_server() {
    let mut w = Wired::new();
    w.engine.up.store(false, Ordering::SeqCst);
    w.click(Target::Menu);
    w.click(Target::MenuItem(1));
    w.click(Target::PanelButton(0));
    assert_eq!(w.panel().title, "消せなかったものがあります");
}

#[test]
fn licenses_open_from_the_menu() {
    let mut w = Wired::new();
    w.click(Target::Menu);
    w.click(Target::MenuItem(3));
    let p = w.panel();
    assert_eq!(p.title, "TRIMASEL (MIT License)");
    assert_eq!(p.lines, ["MIT License"]);
    w.click(Target::PanelButton(4));
    assert_eq!(w.panel().title, "メニュー");
    // Without the conversion bundle that runs Zenz, the menu says so.
    assert_eq!(w.panel().items[2].detail, "この構成では使えません");
    w.click(Target::MenuItem(2));
    assert_eq!(w.panel().title, "この構成ではZenzを使えません");
}

#[test]
fn releasing_back_cannot_confirm_erasure_on_a_new_screen() {
    for item in [1, 4] {
        for back in Hand::ALL {
            for same_frame in [false, true] {
                let mut w = Wired::new();
                w.click(Target::Menu);
                let button = Target::PanelButton(0);
                w.rig.aim(back, button);
                w.rig.trigger(back, 1.0);
                w.rig.aim(back.other(), Target::MenuItem(item));
                w.rig.trigger(back.other(), 1.0);
                w.rig.backend().set_trigger(back.other(), 0.0);
                if !same_frame {
                    assert_eq!(w.rig.tick(), TickOutcome::Continue);
                }
                w.rig.backend().set_trigger(back, 0.0);
                assert_eq!(w.rig.tick(), TickOutcome::Continue);
                assert_eq!(w.removed.get(), 0);
                assert_eq!(w.engine.log.lock().unwrap().clears, 0);

                // When Back was processed first the menu may already be closed.
                if !same_frame {
                    w.rig.aim(back, button);
                    w.rig.trigger(back, 1.0);
                    w.rig.backend().set_trigger(back, 0.0);
                    let outcome = w.rig.tick();
                    if item == 4 {
                        assert_eq!(outcome, TickOutcome::Exit);
                        assert_eq!(w.removed.get(), 1);
                    } else {
                        assert_eq!(outcome, TickOutcome::Continue);
                        assert_eq!(w.engine.log.lock().unwrap().clears, 1);
                    }
                }
            }
        }
    }
}

#[test]
fn simultaneous_erase_and_cancel_wait_for_a_fresh_choice() {
    for item in [1, 4] {
        for erase in Hand::ALL {
            for next in [erase, erase.other()] {
                let mut w = Wired::new();
                w.store.record("make", Language::English).unwrap();
                w.click(Target::Menu);
                w.click(Target::MenuItem(item));
                let question = w.panel();

                for (hand, button) in [(erase, 0), (erase.other(), 1)] {
                    w.rig.aim(hand, Target::PanelButton(button));
                    w.rig.trigger(hand, 1.0);
                }
                for hand in Hand::ALL {
                    w.rig.backend().set_trigger(hand, 0.0);
                }
                // An idle frame must not replay either release.
                for _ in 0..2 {
                    assert_eq!(w.rig.tick(), TickOutcome::Continue);
                    assert_eq!(w.removed.get(), 0);
                    assert_eq!(w.engine.log.lock().unwrap().clears, 0);
                    assert!(!w.store.is_empty());
                    assert_eq!(w.panel(), question);
                }

                // Both lasers are still pointing at the original buttons.
                w.rig.trigger(next, 1.0);
                w.rig.backend().set_trigger(next, 0.0);
                let outcome = w.rig.tick();
                if next != erase {
                    assert_eq!(outcome, TickOutcome::Continue);
                    assert_eq!(w.panel().title, "メニュー");
                    assert_eq!(w.removed.get(), 0);
                    assert_eq!(w.engine.log.lock().unwrap().clears, 0);
                    assert!(!w.store.is_empty());
                } else if item == 4 {
                    assert_eq!(outcome, TickOutcome::Exit);
                    assert_eq!(w.removed.get(), 1);
                } else {
                    assert_eq!(outcome, TickOutcome::Continue);
                    assert_eq!(w.panel().title, "変換の学習を消しました");
                    assert_eq!(w.engine.log.lock().unwrap().clears, 1);
                    assert!(w.store.is_empty());
                    assert_eq!(w.removed.get(), 0);
                }
            }
        }
    }
}

#[test]
fn erasing_saved_data_asks_first_and_then_quits() {
    let mut w = Wired::new();
    w.click(Target::Menu);
    w.click(Target::MenuItem(4));
    let p = w.panel();
    assert_eq!(p.title, "保存データをすべて消して終了しますか？");
    assert!(
        p.lines
            .iter()
            .any(|l| l == "場所：C:/Users/you/AppData/Local/trimasel")
    );
    w.click(Target::PanelButton(1));
    assert_eq!(w.removed.get(), 0);
    assert_eq!(w.panel().title, "メニュー");

    w.click(Target::MenuItem(4));
    w.rig.aim(Hand::Right, Target::PanelButton(0));
    w.rig.trigger(Hand::Right, 1.0);
    w.rig.backend().set_trigger(Hand::Right, 0.0);
    assert_eq!(w.rig.tick(), TickOutcome::Exit);
    assert_eq!(w.removed.get(), 1);
}

#[test]
fn an_application_field_gets_the_keys_over_the_local_endpoint() {
    let mut w = Wired::with_server();
    w.type_keys("ame \n");
    assert_eq!(w.sent(), "雨");

    let client = w.connect("astarot");
    open(&client, "s1", "chat", FieldHint::Chat, "こんにちは。");
    w.until("the field to open", |w| {
        w.rig.app.controller().remote_field().is_some()
    });
    let v = w.view();
    assert_eq!(v.delivery, DeliveryMode::Astarot);
    assert_eq!(v.preview.context, "こんにちは。", "the field's text");
    assert!(w.rig.app.is_visible());

    w.type_keys("kyouha");
    w.until("the composition", |w| w.preedit() == "きょうは");
    assert_eq!(w.view().word, Some(WordSide::Japanese));
    w.type_keys(" ");
    w.until("the conversion", |w| w.preedit() == "今日は");
    w.type_keys("\n");
    let commit = next_commit(&client);
    assert_eq!(commit.text, "今日は");
    assert!(!commit.submit_field);
    ack(&client, &commit, true);
    w.until("the commit", |w| {
        w.view().preview.context == "こんにちは。今日は"
    });
    assert_eq!(w.sent(), "雨", "nothing went to the focused window");

    // Enter with nothing composed submits the field and ends the session.
    w.type_keys("\n");
    let submit = next_commit(&client);
    assert!(submit.submit_field && submit.text.is_empty());
    match next_event(&client) {
        ServerMessage::KeyboardClosed(c) => assert_eq!(c.reason, CloseReason::Submitted),
        other => panic!("{other:?}"),
    }
    w.until("Generic mode", |w| {
        w.rig.app.controller().remote_field().is_none()
    });
    let v = w.view();
    assert_eq!(v.delivery, DeliveryMode::Generic);
    assert_eq!(v.preview.context, "雨", "the Generic mode view is back");
    assert!(w.rig.app.is_visible(), "it was open before the field");
    w.type_keys("ame \n");
    assert_eq!(w.sent(), "雨雨");
}

#[test]
fn private_typing_in_a_field_clears_the_saved_generic_context() {
    let mut w = Wired::with_server();
    w.type_keys("ame \n");
    assert_eq!(w.view().preview.context, "雨");

    let client = w.connect("astarot");
    open(&client, "s1", "chat", FieldHint::Chat, "");
    w.until("the field to open", |w| {
        w.rig.app.controller().remote_field().is_some()
    });
    w.click(Target::Menu);
    w.click(Target::MenuItem(0));
    w.click(Target::Menu);
    assert!(w.view().private);

    client
        .send(&ClientMessage::CloseKeyboard(CloseKeyboard {
            session_id: "s1".into(),
            reason: CloseRequestReason::FieldClosed,
        }))
        .unwrap();
    w.until("Generic mode", |w| {
        w.rig.app.controller().remote_field().is_none()
    });
    assert!(w.view().private);
    assert!(w.view().preview.context.is_empty());
}

#[test]
fn the_word_choice_learned_in_a_field_applies_everywhere() {
    let mut w = Wired::with_server();
    let word_key = w.rig.kind(KeyKind::WordOverride);
    let client = w.connect("astarot");
    open(&client, "s1", "chat", FieldHint::Chat, "");
    w.until("the field to open", |w| {
        w.rig.app.controller().remote_field().is_some()
    });
    w.type_keys("make");
    w.until("the composition", |w| w.preedit() == "まけ");
    w.click(word_key);
    w.until("the switch", |w| w.preedit() == "make");
    w.type_keys(" ");
    assert_eq!(next_commit(&client).text, "make ");
    client
        .send(&ClientMessage::CloseKeyboard(CloseKeyboard {
            session_id: "s1".into(),
            reason: CloseRequestReason::FieldClosed,
        }))
        .unwrap();
    w.until("Generic mode", |w| {
        w.rig.app.controller().remote_field().is_none()
    });
    // One store and one conversion engine serve both ways.
    w.type_keys("make");
    assert_eq!(w.preedit(), "make");
}

#[test]
fn a_hidden_keyboard_appears_for_a_field_and_hides_after_it() {
    let mut w = Wired::with_server();
    w.type_keys("kyouha");
    w.click(Target::Close);
    assert!(!w.rig.app.is_visible());

    let client = w.connect("astarot");
    open(&client, "s1", "chat", FieldHint::Chat, "");
    w.until("the keyboard to show", |w| w.rig.app.is_visible());
    assert_eq!(w.preedit(), "", "the field has its own composition");
    assert!(!w.view().draft_kept);

    client
        .send(&ClientMessage::CloseKeyboard(CloseKeyboard {
            session_id: "s1".into(),
            reason: CloseRequestReason::FieldClosed,
        }))
        .unwrap();
    w.until("the keyboard to hide", |w| !w.rig.app.is_visible());
    // The Generic mode draft from before is still there (D6).
    w.rig.app.open().unwrap();
    w.rig.tick();
    assert_eq!(w.preedit(), "きょうは");
    assert!(w.view().draft_kept);
}

#[test]
fn closing_the_keyboard_tells_the_application_and_keeps_its_draft() {
    let mut w = Wired::with_server();
    let client = w.connect("astarot");
    open(&client, "s1", "chat", FieldHint::Chat, "");
    w.until("the field to open", |w| {
        w.rig.app.controller().remote_field().is_some()
    });
    w.type_keys("ame");
    w.until("the composition", |w| w.preedit() == "あめ");
    w.click(Target::Close);
    match next_event(&client) {
        ServerMessage::KeyboardClosed(c) => {
            assert_eq!(c.reason, CloseReason::UserDismissed);
            assert!(c.has_draft);
        }
        other => panic!("{other:?}"),
    }
    assert!(!w.rig.app.is_visible());
    w.until("Generic mode", |w| {
        w.rig.app.controller().remote_field().is_none()
    });

    // The same field opens again with its draft.
    open(&client, "s2", "chat", FieldHint::Chat, "");
    // The hidden texture still shows the draft from s1 until the overlay handles s2.
    w.until("the draft in s2", |w| {
        w.rig
            .app
            .controller()
            .remote_field()
            .is_some_and(|field| field.session_id == "s2")
            && w.preedit() == "あめ"
    });
    assert!(w.rig.app.is_visible());
}

#[test]
fn a_password_field_is_typed_directly_and_never_shown() {
    let mut w = Wired::with_server();
    let client = w.connect("astarot");
    open(&client, "s1", "login", FieldHint::Password, "secret");
    w.until("the field to open", |w| {
        w.rig.app.controller().remote_field().is_some()
    });
    let v = w.view();
    assert!(v.private);
    assert_eq!(v.preview.context, "", "the field's text is not shown");
    w.rig.app.controller_mut().set_context("secret");
    assert!(w.rig.app.controller().view().preview.context.is_empty());
    let calls = w.engine_calls();
    w.type_keys("ka");
    let first = next_commit(&client);
    let second = next_commit(&client);
    assert_eq!((first.text.as_str(), second.text.as_str()), ("k", "a"));
    w.rig.ticks(3);
    let v = w.view();
    assert_eq!(v.preview.context, "");
    assert!(v.preview.segments.is_empty() && v.candidates.is_empty());
    assert_eq!(w.engine_calls(), calls, "nothing reached the engine");
    assert_eq!(w.sent(), "");
}

#[test]
fn late_acceptance_after_reopening_dismisses_the_retry_notice() {
    let mut w = Wired::with_server();
    let client = w.connect("astarot");
    open(&client, "s1", "chat", FieldHint::Chat, "");
    w.until("the field to open", |w| {
        w.rig.app.controller().remote_field().is_some()
    });
    w.type_keys("hello ");
    let commit = next_commit(&client);
    client
        .send(&ClientMessage::CloseKeyboard(CloseKeyboard {
            session_id: "s1".into(),
            reason: CloseRequestReason::FieldClosed,
        }))
        .unwrap();
    assert!(matches!(
        next_event(&client),
        ServerMessage::KeyboardClosed(_)
    ));
    open(&client, "s2", "chat", FieldHint::Chat, "hello ");
    w.until("the retry notice", |w| w.view().panel.is_some());
    ack(&client, &commit, true);
    w.until("the late acceptance", |w| w.view().panel.is_none());
    assert!(
        w.rig
            .app
            .controller()
            .remote_field()
            .unwrap()
            .undelivered
            .is_empty()
    );
}

#[test]
fn refusal_without_field_text_hides_only_the_preview_context() {
    let mut w = Wired::with_server();
    let client = w.connect("astarot");
    open(&client, "s1", "chat", FieldHint::Chat, "前");
    w.until("the field to open", |w| w.view().preview.context == "前");
    w.type_keys("hello ");
    let commit = next_commit(&client);
    assert_eq!(commit.text, "hello ");
    w.type_keys("kyouha");
    w.until("the next word", |w| w.preedit() == "きょうは");
    assert_eq!(w.view().preview.context, "前hello ");

    ack(&client, &commit, false);
    w.until("the retry notice", |w| w.view().panel.is_some());
    assert_eq!(w.view().preview.context, "");
    assert_eq!(w.preedit(), "きょうは");
    assert_eq!(
        w.panel().lines.last().unwrap(),
        "まだ送れていない文字：hello"
    );

    w.click(Target::PanelButton(0));
    let retry = next_commit(&client);
    assert_eq!(retry.text, "hello ");
    ack(&client, &retry, true);
    w.type_keys(" ");
    w.until("the conversion after retry", |w| w.preedit() == "今日は");
    assert!(w.view().panel.is_none());
    assert_eq!(w.view().preview.context, "");

    w.type_keys("\n");
    let next = next_commit(&client);
    assert_eq!(next.text, "今日は");
    client
        .send(&ClientMessage::CommitAck(CommitAck {
            session_id: next.session_id,
            commit_id: next.commit_id,
            accepted: true,
            updated_text: Some("前hello 今日は".into()),
            updated_cursor_pos: Some(10),
        }))
        .unwrap();
    w.until("the restored preview", |w| {
        w.view().preview.context == "前hello 今日は"
    });
}

#[test]
fn a_second_notice_release_cannot_confirm_the_menu_underneath() {
    let mut w = Wired::with_server();
    let client = w.connect("astarot");
    open(&client, "s1", "chat", FieldHint::Chat, "");
    w.until("field", |w| w.rig.app.controller().remote_field().is_some());
    w.type_keys("hello ");
    let commit = next_commit(&client);
    w.click(Target::Menu);
    w.click(Target::MenuItem(1));
    assert_eq!(w.panel().title, "変換の学習を消しますか？");
    ack(&client, &commit, false);
    w.until("notice", |w| {
        w.view()
            .panel
            .is_some_and(|p| p.title == "入力先が文字を受け取りませんでした")
    });
    let notice = w.panel();
    w.rig.aim(Hand::Left, Target::PanelButton(1));
    w.rig.trigger(Hand::Left, 1.0);
    w.rig.aim(Hand::Right, Target::PanelButton(0));
    w.rig.trigger(Hand::Right, 1.0);
    w.rig.backend().set_trigger(Hand::Left, 0.0);
    w.rig.trigger(Hand::Right, 0.0);
    assert_eq!(w.panel(), notice);
    assert_eq!(w.engine.log.lock().unwrap().clears, 0);

    // Both hands now choose retry on the still-visible notice.
    for hand in Hand::ALL {
        w.rig.aim(hand, Target::PanelButton(0));
        w.rig.trigger(hand, 1.0);
    }
    w.rig.backend().set_trigger(Hand::Left, 0.0);
    w.rig.trigger(Hand::Right, 0.0);
    assert_eq!(next_commit(&client).text, "hello ");
    assert_eq!(w.engine.log.lock().unwrap().clears, 0);
    assert_eq!(w.panel().title, "変換の学習を消しますか？");
}

#[test]
fn text_the_application_refuses_is_offered_again() {
    let mut w = Wired::with_server();
    let client = w.connect("astarot");
    open(&client, "s1", "chat", FieldHint::Chat, "");
    w.until("the field to open", |w| {
        w.rig.app.controller().remote_field().is_some()
    });
    w.type_keys("hello ");
    let commit = next_commit(&client);
    assert_eq!(commit.text, "hello ");
    ack(&client, &commit, false);
    w.until("the notice", |w| w.view().panel.is_some());
    let p = w.panel();
    assert_eq!(p.title, "入力先が文字を受け取りませんでした");
    assert_eq!(p.lines.last().unwrap(), "まだ送れていない文字：hello");

    w.click(Target::PanelButton(0));
    assert!(w.view().panel.is_none());
    let again = next_commit(&client);
    assert_eq!(again.text, "hello ");
    assert_ne!(again.commit_id, commit.commit_id);

    // Refused again, then discarded: the next open has nothing waiting.
    ack(&client, &again, false);
    w.until("the notice", |w| w.view().panel.is_some());
    w.click(Target::PanelButton(1));
    assert!(w.view().panel.is_none());
    client
        .send(&ClientMessage::CloseKeyboard(CloseKeyboard {
            session_id: "s1".into(),
            reason: CloseRequestReason::FieldClosed,
        }))
        .unwrap();
    match next_event(&client) {
        ServerMessage::KeyboardClosed(c) => assert!(!c.has_draft),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_stopped_server_returns_the_keyboard_to_generic_mode() {
    let mut w = Wired::with_server();
    let client = w.connect("astarot");
    open(&client, "s1", "chat", FieldHint::Chat, "");
    w.until("the field to open", |w| {
        w.rig.app.controller().remote_field().is_some()
    });
    w.runtime.take().unwrap().stop();
    w.until("Generic mode", |w| {
        w.rig.app.controller().remote_field().is_none()
    });
    assert_eq!(w.view().delivery, DeliveryMode::Generic);
    w.type_keys("ame \n");
    assert_eq!(w.sent(), "雨");
}

#[test]
fn keys_typed_while_conversion_starts_are_not_lost() {
    let (release, wait) = std::sync::mpsc::channel::<()>();
    let engine = FakeEngine::default();
    let started = engine.clone();
    let shared = SharedEngine::start_in_background(move || {
        let _ = wait.recv();
        Box::new(started)
    });
    let store = OverrideStore::in_memory();
    let control = ModelessControl::new();
    let layer = ModelessEngine::with_control(shared.clone(), store, control.clone());
    let sink = RecordingSink::new();
    let events = sink.handle();
    let mut controller =
        KeyboardController::new(EngineHost::ready(Box::new(layer)), Box::new(sink));
    controller.set_modeless_control(control);
    let rig = Rig::with_controller(
        Settings::default(),
        None,
        controller,
        events,
        Arc::default(),
    );
    let mut w = Wired {
        rig,
        engine,
        store: OverrideStore::in_memory(),
        control: ModelessControl::new(),
        mode: Arc::default(),
        removed: Rc::default(),
        runtime: None,
    };
    assert_eq!(w.view().engine, trimasel_ui::EngineStatus::Starting);
    w.type_keys("ok");
    assert_eq!(w.sent(), "ok", "typed directly during warm-up");

    release.send(()).unwrap();
    w.until("conversion to start", |w| {
        w.view().engine == trimasel_ui::EngineStatus::Ready
    });
    assert!(!shared.is_starting());
    w.type_keys("ame \n");
    assert_eq!(w.sent(), "ok雨");
}

fn sync_server(client: &ProtocolClient<LocalStream>, w: &mut Wired) {
    client
        .send(&ClientMessage::Ping(Ping { ts_ms: 1 }))
        .unwrap();
    match next_event(client) {
        ServerMessage::Pong(_) => {}
        other => panic!("unexpected message while syncing: {other:?}"),
    }
    w.rig.ticks(2);
}

#[test]
fn manual_private_typing_in_a_field_never_reaches_preview_drafts_or_engine() {
    let mut w = Wired::with_server();
    let client = w.connect("astarot");

    // A non-password field gets a secret while manual private mode is on.
    open(&client, "s1", "chat", FieldHint::Chat, "前");
    w.until("the field to open", |w| {
        w.rig.app.controller().remote_field().is_some()
    });
    w.click(Target::Menu);
    w.click(Target::MenuItem(0));
    w.click(Target::Menu);
    assert!(w.view().private);

    w.type_keys("pw");
    let first = next_commit(&client);
    let second = next_commit(&client);
    assert_eq!((first.text.as_str(), second.text.as_str()), ("p", "w"));
    client
        .send(&ClientMessage::CommitAck(CommitAck {
            session_id: "s1".into(),
            commit_id: first.commit_id,
            accepted: true,
            updated_text: Some("前p".into()),
            updated_cursor_pos: Some(2),
        }))
        .unwrap();
    // A refused secret commit must not open a retry notice or stay in drafts.
    client
        .send(&ClientMessage::CommitAck(CommitAck {
            session_id: "s1".into(),
            commit_id: second.commit_id,
            accepted: false,
            updated_text: Some("前p".into()),
            updated_cursor_pos: Some(2),
        }))
        .unwrap();
    sync_server(&client, &mut w);
    assert!(w.view().panel.is_none());
    assert!(
        w.rig
            .app
            .controller()
            .remote_field()
            .unwrap()
            .undelivered
            .is_empty()
    );

    // Turning private mode off in the same field must not expose the earlier
    // secret in the preview bar or send it to the conversion engine.
    w.click(Target::Menu);
    w.click(Target::MenuItem(0));
    w.click(Target::Menu);
    assert!(!w.view().private);

    w.type_keys("ame ");
    w.until("conversion after private off", |w| w.preedit() == "雨");
    w.type_keys("\n");
    let committed = next_commit(&client);
    assert_eq!(committed.text, "雨");
    client
        .send(&ClientMessage::CommitAck(CommitAck {
            session_id: "s1".into(),
            commit_id: committed.commit_id,
            accepted: true,
            updated_text: Some("前p雨".into()),
            updated_cursor_pos: Some(3),
        }))
        .unwrap();
    sync_server(&client, &mut w);
    assert_eq!(w.view().preview.context, "");
    assert!(
        w.engine
            .log
            .lock()
            .unwrap()
            .contexts
            .iter()
            .all(|(before, after)| !before.contains('p') && !after.contains('p')),
        "secret text reached the conversion engine: {:?}",
        w.engine.log.lock().unwrap().contexts
    );

    client
        .send(&ClientMessage::CloseKeyboard(CloseKeyboard {
            session_id: "s1".into(),
            reason: CloseRequestReason::FieldClosed,
        }))
        .unwrap();
    assert!(matches!(
        next_event(&client),
        ServerMessage::KeyboardClosed(_)
    ));
    w.until("Generic mode", |w| {
        w.rig.app.controller().remote_field().is_none()
    });

    // Park a non-private composition, then reopen the field with private mode
    // on: the composition is dropped instead of appearing in private mode.
    open(&client, "s1b", "secret-box", FieldHint::Chat, "");
    w.until("s1b to open", |w| {
        w.rig
            .app
            .controller()
            .remote_field()
            .is_some_and(|f| f.session_id == "s1b")
    });
    w.type_keys("ame");
    w.until("parked draft", |w| w.preedit() == "あめ");
    w.click(Target::Close);
    match next_event(&client) {
        ServerMessage::KeyboardClosed(c) => assert!(c.has_draft),
        other => panic!("{other:?}"),
    }
    w.until("Generic mode after s1b", |w| {
        w.rig.app.controller().remote_field().is_none()
    });
    w.rig.app.open().unwrap();
    w.rig.tick();

    // Opening a field while private mode is already on keeps initial_text off
    // the preview and engine, and unacknowledged secret commits never become a
    // draft.
    w.click(Target::Menu);
    w.click(Target::MenuItem(0));
    w.click(Target::Menu);
    assert!(w.view().private);

    open(&client, "s2", "secret-box", FieldHint::Chat, "savedpw");
    w.until("s2 to open", |w| {
        w.rig
            .app
            .controller()
            .remote_field()
            .is_some_and(|f| f.session_id == "s2")
    });
    sync_server(&client, &mut w);
    assert_eq!(w.preedit(), "");
    assert_eq!(w.view().preview.context, "");
    assert_eq!(
        w.rig
            .app
            .controller()
            .remote_field()
            .unwrap()
            .preceding_text,
        ""
    );
    w.type_keys("xy");
    let _ = next_commit(&client);
    let _ = next_commit(&client);
    client
        .send(&ClientMessage::CloseKeyboard(CloseKeyboard {
            session_id: "s2".into(),
            reason: CloseRequestReason::FieldClosed,
        }))
        .unwrap();
    match next_event(&client) {
        ServerMessage::KeyboardClosed(c) => assert!(!c.has_draft),
        other => panic!("{other:?}"),
    }
    w.until("Generic mode after s2", |w| {
        w.rig.app.controller().remote_field().is_none()
    });

    // Reopening the same field non-privately shows no retry notice for "xy".
    w.click(Target::Menu);
    w.click(Target::MenuItem(0));
    w.click(Target::Menu);
    assert!(!w.view().private);
    open(&client, "s3", "secret-box", FieldHint::Chat, "");
    w.until("s3 to open", |w| {
        w.rig
            .app
            .controller()
            .remote_field()
            .is_some_and(|f| f.session_id == "s3")
    });
    sync_server(&client, &mut w);
    assert!(w.view().panel.is_none());
    assert!(
        w.rig
            .app
            .controller()
            .remote_field()
            .unwrap()
            .undelivered
            .is_empty()
    );
    assert!(
        w.engine
            .log
            .lock()
            .unwrap()
            .contexts
            .iter()
            .all(|(before, after)| !before.contains("savedpw") && !after.contains("savedpw"))
    );
}

#[test]
fn blocked_private_text_stays_hidden_after_turning_private_off_in_a_field() {
    let mut w = Wired::with_server();
    let client = w.connect("astarot");

    // Type non-private text first so sending or discarding a later private
    // commit can be checked against the preview and engine context.
    w.type_keys("kyouha \n");
    assert_eq!(w.sent(), "今日は");

    w.click(Target::Menu);
    w.click(Target::MenuItem(0));
    w.click(Target::Menu);
    assert!(w.view().private);

    *w.mode.lock().unwrap() = SinkMode::Block;
    w.type_keys("x");
    assert_eq!(
        w.panel().lines.last().unwrap(),
        "まだ送れていない文字：1文字"
    );

    // An application field opens while the Generic-mode notice waits; the user
    // turns private mode off there and returns to Generic mode.
    open(&client, "s1", "chat", FieldHint::Chat, "");
    w.until("the field to open", |w| {
        w.rig.app.controller().remote_field().is_some()
    });
    w.click(Target::Menu);
    w.click(Target::MenuItem(0));
    w.click(Target::Menu);
    assert!(!w.view().private);

    client
        .send(&ClientMessage::CloseKeyboard(CloseKeyboard {
            session_id: "s1".into(),
            reason: CloseRequestReason::FieldClosed,
        }))
        .unwrap();
    assert!(matches!(
        next_event(&client),
        ServerMessage::KeyboardClosed(_)
    ));
    w.until("Generic mode", |w| {
        w.rig.app.controller().remote_field().is_none()
    });

    // The waiting secret is still shown only as a character count, and sending
    // it again neither shows it in the preview nor exposes it.
    let p = w.panel();
    assert_eq!(p.lines.last().unwrap(), "まだ送れていない文字：1文字");
    assert!(p.lines.iter().all(|l| !l.contains('x')));

    // Still blocked on retry: the waiting text stays hidden and out of preview.
    *w.mode.lock().unwrap() = SinkMode::BlockAfter(0);
    w.click(Target::PanelButton(0));
    let p = w.panel();
    assert_eq!(p.lines.last().unwrap(), "まだ送れていない文字：1文字");
    assert!(p.lines.iter().all(|l| !l.contains('x')));

    *w.mode.lock().unwrap() = SinkMode::Deliver;
    w.click(Target::PanelButton(0));
    assert!(w.view().panel.is_none());
    assert_eq!(w.sent(), "今日はx");
    assert_eq!(w.view().preview.context, "");

    // Discarding a blocked private commit after turning private off clears the
    // private waiting flag so subsequent non-private blocked text displays
    // normally again.
    w.click(Target::Menu);
    w.click(Target::MenuItem(0));
    w.click(Target::Menu);
    *w.mode.lock().unwrap() = SinkMode::Block;
    w.type_keys(" ");
    open(&client, "s2", "chat", FieldHint::Chat, "");
    w.until("s2 to open", |w| {
        w.rig
            .app
            .controller()
            .remote_field()
            .is_some_and(|f| f.session_id == "s2")
    });
    w.click(Target::Menu);
    w.click(Target::MenuItem(0));
    w.click(Target::Menu);
    client
        .send(&ClientMessage::CloseKeyboard(CloseKeyboard {
            session_id: "s2".into(),
            reason: CloseRequestReason::FieldClosed,
        }))
        .unwrap();
    assert!(matches!(
        next_event(&client),
        ServerMessage::KeyboardClosed(_)
    ));
    w.until("Generic mode after s2", |w| {
        w.rig.app.controller().remote_field().is_none()
    });
    assert_eq!(
        w.panel().lines.last().unwrap(),
        "まだ送れていない文字：1文字"
    );
    *w.mode.lock().unwrap() = SinkMode::Deliver;
    w.click(Target::PanelButton(1));
    assert!(w.view().panel.is_none());
    // Subsequent non-private blocked text displays normally again.
    *w.mode.lock().unwrap() = SinkMode::Block;
    w.type_keys("ok ");
    assert_eq!(w.panel().lines.last().unwrap(), "まだ送れていない文字：ok");
}

#[test]
fn multiline_remote_field_shows_only_the_current_line_in_preview() {
    let mut w = Wired::with_server();
    let client = w.connect("astarot");
    open(
        &client,
        "s1",
        "notes",
        FieldHint::Multiline,
        "1行目\r\n2行目",
    );
    w.until("multiline field to open", |w| {
        w.rig
            .app
            .controller()
            .remote_field()
            .is_some_and(|f| f.session_id == "s1")
    });
    assert_eq!(w.view().preview.context, "2行目");

    // Enter in a multiline field inserts a newline and starts an empty preview line.
    w.type_keys("\n");
    let c = match next_event(&client) {
        ServerMessage::Commit(c) => c,
        other => panic!("expected commit, got {other:?}"),
    };
    assert_eq!(c.text, "\n");
    assert!(!c.submit_field);
    ack(&client, &c, true);
    w.until("preview clears after newline", |w| {
        w.view().preview.context.is_empty()
    });

    // Typing on the new line shows only that line in the preview bar.
    w.type_keys("ok ");
    let c = match next_event(&client) {
        ServerMessage::Commit(c) => c,
        other => panic!("expected commit, got {other:?}"),
    };
    assert_eq!(c.text, "ok ");
    ack(&client, &c, true);
    w.until("preview shows new line only", |w| {
        w.view().preview.context == "ok "
    });

    // Backspacing across the newline returns the previous line to the preview.
    let bs = w.rig.kind(KeyKind::Backspace);
    for _ in 0..4 {
        w.click(bs);
        let c = match next_event(&client) {
            ServerMessage::Commit(c) => c,
            other => panic!("expected commit, got {other:?}"),
        };
        ack(&client, &c, true);
    }
    w.until("preview returns to line 2", |w| {
        w.view().preview.context == "2行目"
    });
}

#[test]
fn remote_commit_ack_updates_preview_context() {
    let mut w = Wired::with_server();
    let client = w.connect("astarot");
    open(&client, "s1", "chat", FieldHint::Chat, "hello ");
    w.until("chat field to open", |w| {
        w.rig
            .app
            .controller()
            .remote_field()
            .is_some_and(|f| f.session_id == "s1")
    });
    assert_eq!(w.view().preview.context, "hello ");

    // Refused commit with `updated_text` restores the real field text in the
    // preview instead of keeping the rejected text.
    w.type_keys("world ");
    let c = next_commit(&client);
    assert_eq!(c.text, "world ");
    w.until("optimistic preview shows world", |w| {
        w.view().preview.context == "hello world "
    });
    client
        .send(&ClientMessage::CommitAck(CommitAck {
            session_id: c.session_id.clone(),
            commit_id: c.commit_id,
            accepted: false,
            updated_text: Some("hello ".into()),
            updated_cursor_pos: Some(6),
        }))
        .unwrap();
    w.until("refusal notice to appear", |w| w.view().panel.is_some());
    w.click(Target::PanelButton(1));
    assert!(w.view().panel.is_none());
    w.until("preview reverts to field text from ack", |w| {
        w.view().preview.context == "hello "
    });

    // Accepted commit with truncated/multiline `updated_text` updates the
    // preview to the last line before the updated cursor.
    w.type_keys("world ");
    let c = next_commit(&client);
    assert_eq!(c.text, "world ");
    client
        .send(&ClientMessage::CommitAck(CommitAck {
            session_id: c.session_id.clone(),
            commit_id: c.commit_id,
            accepted: true,
            updated_text: Some("line1\r\nhello wo".into()),
            updated_cursor_pos: Some(15),
        }))
        .unwrap();
    w.until("preview reflects truncated last line from ack", |w| {
        w.view().preview.context == "hello wo"
    });

    // Password fields never show `updated_text` in the preview.
    client
        .send(&ClientMessage::CloseKeyboard(CloseKeyboard {
            session_id: "s1".into(),
            reason: CloseRequestReason::FieldClosed,
        }))
        .unwrap();
    assert!(matches!(
        next_event(&client),
        ServerMessage::KeyboardClosed(_)
    ));
    open(&client, "s2", "secret", FieldHint::Password, "");
    w.until("password field to open", |w| {
        w.rig
            .app
            .controller()
            .remote_field()
            .is_some_and(|f| f.session_id == "s2")
    });
    w.type_keys("a");
    let c = next_commit(&client);
    client
        .send(&ClientMessage::CommitAck(CommitAck {
            session_id: c.session_id.clone(),
            commit_id: c.commit_id,
            accepted: true,
            updated_text: Some("secret".into()),
            updated_cursor_pos: Some(6),
        }))
        .unwrap();
    sync_server(&client, &mut w);
    assert_eq!(w.view().preview.context, "");
}

#[test]
fn reverse_refusals_keep_the_notice_and_retry_in_typing_order() {
    let mut w = Wired::with_server();
    let client = w.connect("astarot");
    open(&client, "s1", "chat", FieldHint::AsciiOnly, "");
    w.until("the field to open", |w| {
        w.rig.app.controller().remote_field().is_some()
    });
    w.type_keys("abc");
    let typed = [
        next_commit(&client),
        next_commit(&client),
        next_commit(&client),
    ];
    for commit in typed.iter().rev() {
        ack(&client, commit, false);
    }
    w.until("all three refusals", |w| {
        w.rig
            .app
            .controller()
            .remote_field()
            .unwrap()
            .undelivered
            .len()
            == 3
    });
    let notice = w.panel().lines.last().unwrap().clone();
    w.click(Target::PanelButton(0));
    let retry = (0..3)
        .map(|_| next_commit(&client).text)
        .collect::<String>();
    assert_eq!(
        (notice.as_str(), retry.as_str()),
        ("まだ送れていない文字：abc", "abc")
    );
}

fn wait_for_client_frames(client: &ProtocolClient<LocalStream>) {
    client
        .send(&ClientMessage::Ping(Ping { ts_ms: 123 }))
        .unwrap();
    assert!(matches!(
        next_event(client),
        ServerMessage::Pong(Ping { ts_ms: 123 })
    ));
}

#[test]
fn stale_notice_buttons_leave_the_current_retry_list_for_a_fresh_press() {
    use trimasel_conversion::{Key, KeyStroke};
    use trimasel_ui::Layout;
    for (switch, held) in [(false, false), (true, false), (false, true)] {
        for button in [0, 1] {
            let mut w = Wired::with_server();
            let client = w.connect("astarot");
            let host = w.runtime.as_ref().unwrap().host();
            if switch {
                open(&client, "prior", "other", FieldHint::AsciiOnly, "");
                assert!(host.key(KeyStroke::plain(Key::Char('a'))));
                let prior = next_commit(&client);
                ack(&client, &prior, false);
                wait_for_client_frames(&client);
                assert!(host.dismiss());
                assert!(
                    matches!(next_event(&client),ServerMessage::KeyboardClosed(k) if k.has_draft)
                );
            }
            open(&client, "s1", "chat", FieldHint::AsciiOnly, "");
            assert!(host.key(KeyStroke::plain(Key::Char('a'))));
            let a = next_commit(&client);
            if !switch {
                assert!(host.key(KeyStroke::plain(Key::Char('b'))));
            }
            let b = (!switch).then(|| next_commit(&client));
            ack(&client, &a, false);
            w.until("notice a", |w| {
                w.rig
                    .app
                    .controller()
                    .remote_field()
                    .is_some_and(|f| f.session_id == "s1" && f.undelivered == ["a"])
            });
            assert_eq!(w.panel().lines.last().unwrap(), "まだ送れていない文字：a");
            if held {
                w.rig.aim(Hand::Right, Target::PanelButton(button));
                w.rig.trigger(Hand::Right, 1.0);
            }
            if let Some(b) = b {
                ack(&client, &b, false);
                wait_for_client_frames(&client);
            } else {
                assert!(host.dismiss());
                assert!(
                    matches!(next_event(&client),ServerMessage::KeyboardClosed(k) if k.has_draft)
                );
                open(&client, "s2", "other", FieldHint::AsciiOnly, "");
            }
            let expected = if switch { "a" } else { "ab" };
            if held {
                w.until("updated notice while held", |w| {
                    w.rig
                        .app
                        .controller()
                        .remote_field()
                        .unwrap()
                        .undelivered
                        .concat()
                        == expected
                });
                w.rig.trigger(Hand::Right, 0.0);
            } else {
                // Activate the displayed button before the next frame drains host events.
                w.rig.app.controller_mut().activate(
                    &Layout::standard(),
                    Target::PanelButton(button),
                    Instant::now(),
                );
            }
            // A marker on the same host queue bounds the retry without a timeout.
            let sent = || {
                assert!(host.key(KeyStroke::plain(Key::Char('z'))));
                let mut resent = String::new();
                loop {
                    let c = next_commit(&client);
                    ack(&client, &c, true);
                    if c.text == "z" {
                        break;
                    }
                    resent.push_str(&c.text);
                }
                wait_for_client_frames(&client);
                resent
            };
            assert_eq!(sent(), "", "switch={switch} held={held} button={button}");
            w.rig.tick();
            assert_eq!(
                w.panel().lines.last().unwrap(),
                &format!("まだ送れていない文字：{expected}")
            );
            assert_eq!(
                w.rig.app.controller().remote_field().unwrap().session_id,
                if switch { "s2" } else { "s1" }
            );
            w.click(Target::PanelButton(0));
            assert_eq!(sent(), expected);
            w.rig.tick();
            assert!(w.view().panel.is_none());
        }
    }
}

#[test]
fn late_acceptance_cancels_discard_and_keeps_the_remaining_notice() {
    use trimasel_conversion::{Key, KeyStroke};
    use trimasel_ui::Layout;
    let mut w = Wired::with_server();
    let client = w.connect("astarot");
    let host = w.runtime.as_ref().unwrap().host();
    open(&client, "old", "chat", FieldHint::AsciiOnly, "");
    for ch in ['a', 'b'] {
        assert!(host.key(KeyStroke::plain(Key::Char(ch))));
    }
    let a = next_commit(&client);
    let b = next_commit(&client);
    assert!(host.dismiss());
    assert!(matches!(next_event(&client),ServerMessage::KeyboardClosed(k) if k.has_draft));
    open(&client, "new", "chat", FieldHint::AsciiOnly, "");
    w.until("the restored notice", |w| w.view().panel.is_some());
    assert_eq!(w.panel().lines.last().unwrap(), "まだ送れていない文字：ab");
    ack(&client, &a, true);
    wait_for_client_frames(&client);
    w.rig.app.controller_mut().activate(
        &Layout::standard(),
        Target::PanelButton(1),
        Instant::now(),
    );
    assert!(host.key(KeyStroke::plain(Key::Char('z'))));
    assert_eq!(next_commit(&client).text, "z");
    w.rig.tick();
    assert_eq!(w.panel().lines.last().unwrap(), "まだ送れていない文字：b");
    w.click(Target::PanelButton(0));
    assert_eq!(next_commit(&client).text, b.text);
}

#[test]
fn a_key_pressed_in_another_field_requires_a_fresh_press() {
    for another_client in [false, true] {
        for update_while_held in [false, true] {
            for backspace in [false, true] {
                let mut w = Wired::with_server();
                if another_client {
                    w.rig.app.close().unwrap();
                }
                let first = w.connect("astarot");
                open(&first, "s1", "chat", FieldHint::AsciiOnly, "left");
                w.until("first field", |w| {
                    w.rig.app.controller().remote_field().is_some()
                });
                let key = if backspace {
                    w.rig.kind(KeyKind::Backspace)
                } else {
                    w.rig.key('a')
                };
                w.rig.aim(Hand::Right, key);
                w.rig.trigger(Hand::Right, 1.0);

                // A new connection can reuse both identifiers.
                let other = another_client.then(|| w.connect("other"));
                let dest = other.as_ref().unwrap_or(&first);
                if !another_client {
                    assert!(w.runtime.as_ref().unwrap().host().dismiss());
                    assert!(matches!(
                        next_event(&first),
                        ServerMessage::KeyboardClosed(_)
                    ));
                }
                open(
                    dest,
                    if another_client { "s1" } else { "s2" },
                    "chat",
                    FieldHint::AsciiOnly,
                    "xyz",
                );
                wait_for_client_frames(dest);
                let updated = |w: &Wired| {
                    w.rig
                        .app
                        .controller()
                        .remote_field()
                        .is_some_and(|f| f.preceding_text == "xyz")
                };
                if update_while_held {
                    w.until("new field while held", updated);
                }
                w.rig.trigger(Hand::Right, 0.0);
                w.until("new field after release", updated);

                // A different key bounds the old release on the same queue.
                w.rig.click(Hand::Right, w.rig.key('z'));
                let marker = next_commit(dest);
                assert_eq!(marker.text, "z");
                ack(dest, &marker, true);
                wait_for_client_frames(dest);
                w.rig.click(Hand::Right, key);
                assert_eq!(next_commit(dest).text, if backspace { "xyz" } else { "a" });
            }
        }
    }
}

#[test]
fn field_open_cancels_a_held_review_and_keeps_the_text_for_later() {
    let mut w = Wired::with_server();
    let (tx, rx) = std::sync::mpsc::channel();
    w.rig.app.controller_mut().set_review_queue(rx, true);
    tx.send("確認用".into()).unwrap();
    w.rig.tick();
    assert!(w.panel().lines.iter().any(|line| line.contains("確認用")));
    let hand = Hand::ALL[0];
    w.rig.aim(hand, Target::PanelButton(0));
    w.rig.trigger(hand, 1.0);
    let client = w.connect("field");
    open(&client, "s1", "chat", FieldHint::Chat, "hello");
    w.until("field", |w| w.rig.app.controller().remote_field().is_some());
    assert!(w.view().panel.is_none());
    w.rig.trigger(hand, 0.0);
    assert_eq!(w.view().preview.context, "hello");
    drop(client);
    w.until("review", |w| w.view().panel.is_some());
    assert_eq!(w.sent(), "");
    w.click(Target::PanelButton(0));
    assert_eq!(w.sent(), "確認用");
}

#[test]
fn holding_disabled_insert_across_discard_cannot_send_the_next_review() {
    for hand in Hand::ALL {
        let mut w = Wired::new();
        let (tx, rx) = std::sync::mpsc::channel();
        w.rig.app.controller_mut().set_review_queue(rx, true);
        tx.send("確認用\n".into()).unwrap();
        tx.send("確認用".into()).unwrap();
        w.rig.tick();

        let insert = Target::PanelButton(0);
        assert!(!w.panel().buttons[0].enabled);
        w.rig.aim(hand, insert);
        w.rig.trigger(hand, 1.0);
        w.rig.click(hand.other(), Target::PanelButton(1));
        let next = w.panel();
        assert!(next.buttons[0].enabled);
        w.rig.trigger(hand, 0.0);
        assert_eq!(w.sent(), "");
        assert_eq!(w.panel(), next);

        w.rig.click(hand, insert);
        assert_eq!(w.sent(), "確認用");
        assert!(w.view().panel.is_none());
    }
}

#[test]
fn review_choices_from_both_hands_apply_only_to_the_visible_message() {
    for first in Hand::ALL {
        let other = first.other();
        let mut w = Wired::new();
        let (tx, rx) = std::sync::mpsc::channel();
        w.rig.app.controller_mut().set_review_queue(rx, true);
        // Consecutive messages can look identical even though each needs a fresh choice.
        for text in ["最初", "同じ文", "同じ文"] {
            tx.send(text.into()).unwrap();
        }
        w.rig.tick();
        let insert = Target::PanelButton(0);
        let discard = Target::PanelButton(1);
        let original = w.panel();
        w.rig.aim(first, insert);
        w.rig.trigger(first, 1.0);
        w.rig.aim(other, discard);
        w.rig.trigger(other, 1.0);
        w.rig.backend().set_trigger(first, 0.0);
        w.rig.trigger(other, 0.0);
        assert_eq!(w.sent(), "");
        assert_eq!(w.panel(), original);

        w.rig.click(other, discard);
        let repeated = w.panel();
        assert_eq!(repeated.lines, ["同じ文"]);
        w.rig.aim(other, insert);
        w.rig.trigger(other, 1.0);
        w.rig.click(first, insert);
        assert_eq!(w.sent(), "同じ文");
        w.rig.trigger(other, 0.0);
        assert_eq!(w.sent(), "同じ文");
        assert_eq!(w.panel(), repeated);

        w.rig.click(other, insert);
        assert_eq!(w.sent(), "同じ文同じ文");
        assert!(w.view().panel.is_none());
    }
}

#[test]
fn conversion_survives_grip_drag_and_recenter_from_the_other_hand() {
    use trimasel_vr::{Pose, Vec3};

    let mut w = Wired::new();
    w.type_keys("hello ame ");
    let draft = w.preedit();
    let choices = w.candidates();
    let index = choices.iter().position(|s| s == "飴").unwrap();
    let keyboard = w.rig.app.keyboard_overlay();
    let original = w.rig.backend().overlay(keyboard).pose.unwrap().position();

    for hand in Hand::ALL {
        w.rig.aim(hand, Target::DragBar);
        w.rig.backend().set_grip(hand, true);
        w.rig.tick();
        let aim = &mut w.rig.backend().frame.controllers[hand.index()].aim;
        *aim = Some(Pose::translation(Vec3::new(0.15, 0.0, 0.0)).then(&aim.unwrap()));
        w.rig.tick();
        w.rig.backend().set_grip(hand, false);
        w.rig.tick();
        let moved = w.rig.backend().overlay(keyboard).pose.unwrap().position();
        assert!((moved - original).length() > 0.1);

        w.rig.click(hand.other(), Target::Recenter);
        let reset = w.rig.backend().overlay(keyboard).pose.unwrap().position();
        assert!((reset - original).length() < 1e-3);
        assert_eq!(w.preedit(), draft);
        assert_eq!(w.candidates(), choices);
        assert_eq!(w.sent(), "hello ");
    }
    w.rig.click(Hand::Right, Target::Candidate(index));
    assert_eq!(w.sent(), "hello 飴");
    assert!(w.preedit().is_empty());
}

#[test]
fn opposite_hand_reopens_conversion_without_picking_a_candidate() {
    let mut w = Wired::new();
    w.type_keys("hello ame ");
    let draft = w.preedit();
    let choices = w.candidates();
    let index = choices.iter().position(|s| s == "飴").unwrap();
    assert_eq!(w.sent(), "hello ");
    w.rig.click(Hand::Left, Target::Close);
    assert!(!w.rig.app.is_visible());
    w.rig.tick();

    let launcher = w.rig.app.launcher_overlay();
    let pose = w.rig.backend().overlay(launcher).pose.unwrap();
    w.rig.backend().frame.controllers[Hand::Right.index()].aim = Some(
        trimasel_vr::Pose::translation(pose.position() + pose.z_axis() * 0.3),
    );
    assert!(w.rig.backend().aim_at(Hand::Right, launcher, [0.5, 0.5]));
    w.rig.trigger(Hand::Right, 0.0);
    w.rig.trigger(Hand::Right, 1.0);
    assert!(w.rig.app.is_visible());

    // The launcher pull ends over a real candidate. Only a new pull can choose it.
    w.rig.aim(Hand::Right, Target::Candidate(index));
    w.rig.trigger(Hand::Right, 0.0);
    assert!(w.view().draft_kept);
    assert_eq!(w.preedit(), draft);
    assert_eq!(w.candidates(), choices);
    assert_eq!(w.sent(), "hello ");
    w.rig.click(Hand::Right, Target::Candidate(index));
    assert_eq!(w.sent(), "hello 飴");
    assert!(w.preedit().is_empty());
}

#[test]
fn dashboard_cancels_both_candidate_and_enter_without_losing_conversion() {
    for hand in Hand::ALL {
        let mut w = Wired::new();
        w.type_keys("hello ame ");
        let draft = w.preedit();
        let choices = w.candidates();
        let candidate = Target::Candidate(choices.iter().position(|s| s == "飴").unwrap());
        let enter = w.rig.kind(KeyKind::Enter);
        w.rig.aim(hand, candidate);
        w.rig.trigger(hand, 1.0);
        w.rig.aim(hand.other(), enter);
        w.rig.trigger(hand.other(), 1.0);
        assert_eq!(w.view().pressed[hand.index()], Some(candidate));
        assert_eq!(w.view().pressed[hand.other().index()], Some(enter));

        w.rig.backend().frame.dashboard_visible = true;
        w.rig.tick();
        assert_eq!(w.view().pressed, [None, None]);
        w.rig.backend().frame.dashboard_visible = false;
        w.rig.tick();
        w.rig.trigger(hand, 0.0);
        w.rig.trigger(hand.other(), 0.0);
        assert_eq!(w.sent(), "hello ");
        assert_eq!(w.preedit(), draft);
        assert_eq!(w.candidates(), choices);

        w.rig.click(hand, candidate);
        assert_eq!(w.sent(), "hello 飴");
        assert!(w.preedit().is_empty());
    }
}

#[test]
fn palette_commits_once_to_each_destination_and_returns_to_abc() {
    use trimasel_ui::layout::{PALETTE, Palette};
    let mut w = Wired::with_server();
    let symbols = w.rig.kind(KeyKind::Symbols);
    w.click(symbols);
    assert_eq!(w.view().palette, Palette::Available);
    w.click(Target::OpenPalette);
    assert_eq!(w.view().palette, Palette::Open);
    for (i, label) in PALETTE.iter().enumerate() {
        w.click(Target::PaletteCell(i));
        assert_eq!(
            w.rig.sink().last(),
            Some(&SinkEvent::Text(label.to_string()))
        );
        assert_eq!(w.rig.sink().len(), i + 1);
    }
    w.click(Target::PaletteCell(PALETTE.len()));
    assert_eq!(w.view().layer, trimasel_ui::Layer::Letters);
    assert_eq!(w.sent(), PALETTE.concat());

    let client = w.connect("astarot");
    open(&client, "palette", "chat", FieldHint::Chat, "");
    w.until("field open", |w| {
        w.rig.app.controller().remote_field().is_some()
    });
    w.click(symbols);
    w.click(Target::OpenPalette);
    for (i, label) in PALETTE.iter().enumerate() {
        w.click(Target::PaletteCell(i));
        let commit = next_commit(&client);
        assert_eq!(commit.text, *label);
        assert!(!commit.submit_field);
        ack(&client, &commit, true);
    }
    w.click(Target::PaletteCell(PALETTE.len()));
    assert_eq!(w.view().layer, trimasel_ui::Layer::Letters);
    w.type_keys("ame \n");
    assert_eq!(next_commit(&client).text, "雨");
    assert_eq!(w.sent(), PALETTE.concat());
}

#[test]
fn palette_stays_hidden_during_composition_and_in_restricted_fields() {
    use trimasel_ui::layout::Palette;
    let mut w = Wired::with_server();
    w.type_keys("ame");
    let draft = w.preedit();
    assert!(!draft.is_empty());
    let symbols = w.rig.kind(KeyKind::Symbols);
    w.click(symbols);
    assert_eq!(w.view().palette, Palette::Hidden);
    w.click(Target::OpenPalette);
    assert_eq!(w.preedit(), draft);
    assert!(w.sent().is_empty());
    for hint in [FieldHint::Password, FieldHint::AsciiOnly] {
        let client = w.connect("astarot");
        open(&client, "limited", "test", hint, "");
        w.until("field open", |w| {
            w.rig.app.controller().remote_field().is_some()
        });
        assert_eq!(w.view().layer, trimasel_ui::Layer::Symbols);
        assert_eq!(w.view().palette, Palette::Hidden);
        drop(client);
        w.until("field closed", |w| {
            w.rig.app.controller().remote_field().is_none()
        });
    }
}

#[test]
fn palette_retries_only_the_missing_part_of_a_face() {
    let mut w = Wired::new();
    w.click(w.rig.kind(KeyKind::Symbols));
    w.click(Target::OpenPalette);
    *w.mode.lock().unwrap() = SinkMode::BlockAfter(2);
    let i = trimasel_ui::layout::PALETTE
        .iter()
        .position(|s| *s == "(・_・)")
        .unwrap();
    w.click(Target::PaletteCell(i));
    assert_eq!(w.sent(), "(・");
    assert_eq!(w.rig.app.controller().undelivered(), "_・)");
    *w.mode.lock().unwrap() = SinkMode::Deliver;
    w.click(Target::PanelButton(0));
    assert_eq!(w.sent(), "(・_・)");
    assert!(w.view().panel.is_none());
}

#[test]
fn palette_server_rechecks_a_draft_before_the_overlay_receives_it() {
    use trimasel_conversion::Key;
    let mut w = Wired::with_server();
    let client = w.connect("astarot");
    open(&client, "busy", "chat", FieldHint::Chat, "");
    w.until("field open", |w| {
        w.rig.app.controller().remote_field().is_some()
    });
    let host = w.runtime.as_ref().unwrap().host();
    let opening = &w.rig.app.controller().remote_field().unwrap().opening;
    // Queue the choice behind a key without giving the overlay a frame.
    assert!(host.key(Key::Char('a').into()));
    assert!(host.send_for_field(opening, trimasel_protocol::HostCommand::InsertLiteral("「")));
    assert!(host.key(Key::Enter.into()));
    assert_eq!(next_commit(&client).text, "あ");
}

#[path = "integration/phrases.rs"]
mod phrases;
