//! Everything here runs with a made-up Mac and a made-up clock. No test asks macOS for anything.
use crate::capture::{Watch, ANSWER, CHECK_EVERY, CHECK_LATE, FIRST_PICTURE, ROUNDING};
use crate::*;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::thread;

const PICTURE: i64 = 0;
const SAME: i64 = 1;
const DARK: i64 = 2;
const PAUSED: i64 = 3;
const FIRST: i64 = 4;
const STOPPED: i64 = 5;
const START: u64 = 100 * SEC;

/// The only app that this version may capture.
const APP: &str = "com.apple.TextEdit";
const PROGRAM: &str = "/System/Applications/TextEdit.app/Contents/MacOS/TextEdit";

/// Apps that may not be captured, and why.
const STRANGERS: [(End, &str, &str); 9] = [
    // Another app that nothing speaks against.
    (End::NotAllowed, "com.example.notes", "/Applications/Notes"),
    // Only the identifier fits, also when just the case of the path differs.
    (End::NotAllowed, APP, "/Applications/TextEdit"),
    (
        End::NotAllowed,
        APP,
        "/System/Applications/TextEdit.app/Contents/MacOS/textedit",
    ),
    // Only the program fits.
    (End::NotAllowed, "com.example.notes", PROGRAM),
    (End::NotAllowed, "com.apple.textedit", PROGRAM),
    // Nobody knows which app it is.
    (End::TargetUnknown, "", PROGRAM),
    (End::TargetUnknown, APP, ""),
    // Never captured.
    (End::Excluded, "com.apple.Passwords", PROGRAM),
    (End::Excluded, APP, "/System/Library/TextEdit"),
];

fn target() -> Target {
    Target {
        pid: 7,
        started: 11,
        bundle_id: APP.into(),
        window_id: 42,
        generation: 3,
    }
}

fn owner() -> Owner {
    Owner {
        pid: 7,
        started: 11,
        bundle_id: APP.into(),
        program: PROGRAM.into(),
        ours: false,
        shared: true,
        title: Some("Draft".into()),
        size: Some((800.0, 600.0)),
    }
}

/// What the made-up macOS does, and how often it was asked.
struct Set {
    time: Time,
    supported: bool,
    permitted: bool,
    owner: Result<Owner, End>,
    begin: Result<(), End>,
    /// Sent as a picture during the start, before its answer.
    early: Option<Paper>,
    /// The title in the list of ScreenCaptureKit.
    listed: &'static str,
    /// How long the answers about the permission and the window and the start take.
    permission_takes: u64,
    answer_takes: u64,
    start_takes: u64,
    /// Happens once, while the question about the window is out.
    meanwhile: Option<Box<dyn FnOnce() + Send>>,
    /// The same for the question about the permission.
    during_permission: Option<Box<dyn FnOnce() + Send>>,
    panics: bool,
    answered: bool,
    ended: Option<bool>,
    sinks: Vec<Sink<Paper>>,
    asked: usize,
    begun: usize,
    ends: usize,
    threads: Vec<thread::ThreadId>,
}

impl Set {
    /// Time passes on all clocks.
    fn pass(&mut self, ns: u64) {
        self.time.uptime += ns;
        self.time.wall_ms += ns as f64 / 1e6;
    }
    /// Another app has the window now. Everything else about it stays.
    fn belongs_to(&mut self, id: &str, program: &str) {
        let owner = self.owner.as_mut().unwrap();
        owner.bundle_id = id.into();
        owner.program = program.into();
    }
}

struct Fake {
    set: Arc<Mutex<Set>>,
    papers: Arc<AtomicUsize>,
}

/// A picture with this name panics when it goes away.
const BREAKS: u32 = 666;

/// A picture that knows how many of its kind exist.
struct Paper(u32, Arc<AtomicUsize>);

impl Drop for Paper {
    fn drop(&mut self) {
        self.1.fetch_sub(1, SeqCst);
        assert!(self.0 != BREAKS || thread::panicking(), "made-up panic");
    }
}

/// Not `Send`, like the real one: it could not even be built if it left its thread.
struct Job(Arc<Mutex<Set>>, std::marker::PhantomData<*const ()>);

impl Running for Job {
    fn answered(&self) -> bool {
        self.0.lock().unwrap().answered
    }
    fn end(&self) {
        let mut set = self.0.lock().unwrap();
        set.ends += 1;
        set.threads.push(thread::current().id());
    }
    fn ended(&self) -> Option<bool> {
        self.0.lock().unwrap().ended
    }
}

impl Source for Fake {
    type Picture = Paper;
    type Running = Job;
    fn now(&self) -> Time {
        self.set.lock().unwrap().time
    }
    fn supported(&self) -> bool {
        self.set.lock().unwrap().supported
    }
    fn permitted(&self) -> bool {
        let mut set = self.set.lock().unwrap();
        set.threads.push(thread::current().id());
        let takes = set.permission_takes;
        set.pass(takes);
        let (answer, happens) = (set.permitted, set.during_permission.take());
        drop(set);
        if let Some(happens) = happens {
            happens();
        }
        answer
    }
    fn owner(&self, window_id: u32) -> Result<Owner, End> {
        assert_eq!(window_id, 42);
        let mut set = self.set.lock().unwrap();
        set.asked += 1;
        set.threads.push(thread::current().id());
        let takes = set.answer_takes;
        set.pass(takes);
        let (answer, meanwhile) = (set.owner.clone(), set.meanwhile.take());
        drop(set);
        if let Some(happens) = meanwhile {
            happens();
        }
        answer
    }
    fn begin(&self, t: &Target, title: &Title, _: Mode, sink: Sink<Paper>) -> Result<Job, End> {
        assert!(*t == target());
        let mut set = self.set.lock().unwrap();
        set.begun += 1;
        set.threads.push(thread::current().id());
        let takes = set.start_takes;
        set.pass(takes);
        let (listed, panics) = (title.is(set.listed), set.panics);
        let result = if listed {
            set.begin
        } else {
            Err(End::TargetUnknown)
        };
        if let Some(paper) = set.early.take() {
            let (now, at) = (set.time, Some(set.time.uptime));
            sink.notice(now, Some(PICTURE), at, || Some((80, 60, paper)));
        }
        set.sinks.push(sink);
        drop(set);
        assert!(!panics, "made-up panic");
        result.map(|()| Job(self.set.clone(), std::marker::PhantomData))
    }
}

/// One capture whose watch the test moves by hand.
struct Desk {
    mac: Arc<Fake>,
    stop: Arc<Stop>,
    capture: Capture<Fake>,
    watch: Watch<Fake>,
}

fn mac() -> Arc<Fake> {
    let time = Time {
        uptime: START,
        slept: 5 * SEC,
        wall_ms: 1_000_000.0,
    };
    let set = Set {
        time,
        supported: true,
        permitted: true,
        owner: Ok(owner()),
        begin: Ok(()),
        early: None,
        listed: "Draft",
        permission_takes: 0,
        answer_takes: 0,
        start_takes: 0,
        meanwhile: None,
        during_permission: None,
        panics: false,
        answered: true,
        ended: Some(true),
        sinks: Vec::new(),
        asked: 0,
        begun: 0,
        ends: 0,
        threads: Vec::new(),
    };
    Arc::new(Fake {
        set: Arc::new(Mutex::new(set)),
        papers: Arc::default(),
    })
}

fn desk_on(mac: Arc<Fake>, stop: Arc<Stop>, mode: Mode) -> Desk {
    desk_linked_to("Draft", mac, stop, mode)
}

fn desk_linked_to(title: &str, mac: Arc<Fake>, stop: Arc<Stop>, mode: Mode) -> Desk {
    let title = Title::new(title.into()).unwrap();
    let (capture, watch) = Capture::parts(mac.clone(), stop.clone(), target(), title, mode);
    Desk {
        mac,
        stop,
        capture,
        watch: watch(),
    }
}

/// Not begun yet.
fn desk() -> Desk {
    desk_on(mac(), Arc::default(), Mode::Stream)
}

/// Begun, with picture 1 taken in but not looked at.
fn live() -> Desk {
    let mut d = desk();
    assert!(d.watch.step());
    d.picture(1);
    d
}

impl Desk {
    fn set<R>(&self, f: impl FnOnce(&mut Set) -> R) -> R {
        f(&mut self.mac.set.lock().unwrap())
    }
    fn at(&self) -> u64 {
        self.set(|s| s.time.uptime)
    }
    fn wait(&self, ns: u64) {
        self.set(|s| s.pass(ns));
    }
    /// Time passes and the watch looks as often as in real life.
    fn run(&mut self, ns: u64) {
        for _ in 0..ns / (SEC / 20) {
            self.wait(SEC / 20);
            self.watch.step();
        }
    }
    fn paper(&self, name: u32) -> Paper {
        self.mac.papers.fetch_add(1, SeqCst);
        Paper(name, self.mac.papers.clone())
    }
    fn papers(&self) -> usize {
        self.mac.papers.load(SeqCst)
    }
    fn send(&self, status: Option<i64>, at: Option<u64>, size: (usize, usize), name: u32) {
        let (sink, now) = self.set(|s| (s.sinks[0].clone(), s.time));
        sink.notice(now, status, at, || Some((size.0, size.1, self.paper(name))));
    }
    fn picture(&self, name: u32) {
        self.send(Some(PICTURE), Some(self.at()), (80, 60), name);
    }
    fn same(&self) {
        self.send(Some(SAME), Some(self.at()), (80, 60), 0);
    }
    /// The name of the picture that was handed over, and the news.
    fn look(&mut self) -> (Option<u32>, News) {
        let mut name = None;
        let news = self.capture.look(|f| name = Some(f.picture.0));
        (name, news)
    }
    fn tag(&mut self) -> Tag {
        let mut tag = None;
        self.capture.look(|f| tag = Some(f.tag.clone()));
        tag.expect("a new picture")
    }
    /// Ended for this reason: no picture is kept or handed over, also not a late one.
    fn assert_over(&mut self, end: End) {
        assert_eq!(self.look(), (None, News::End(end)));
        self.wait(SEC / 100);
        if self.set(|s| !s.sinks.is_empty()) {
            self.picture(99);
            self.same();
        }
        assert_eq!(self.look(), (None, News::End(end)));
        assert_eq!(self.papers(), 0);
        assert_eq!(self.capture.state(), end.state());
        assert!(!self.capture.is_observable());
    }
}

#[test]
fn a_picture_says_which_window_capture_and_moment_it_shows() {
    let mut d = live();
    let shown = d.at();
    d.wait(SEC / 10);
    let mut seen = None;
    let news = d
        .capture
        .look(|f| seen = Some((f.tag.clone(), f.width, f.height)));
    let (tag, width, height) = seen.unwrap();
    assert_eq!((width, height, tag.number), (80, 60, 1));
    assert_eq!((tag.target.clone(), tag.shown), (target(), shown));
    // 100 ms old on the clock of the page.
    assert_eq!(news, News::Frame { at_ms: 1_000_000.0 });
    assert_eq!(d.look(), (None, News::Nothing));
    assert!(d.capture.is_current(&tag));
}

#[test]
fn only_the_newest_picture_is_kept() {
    let mut d = live();
    for name in 2..=30 {
        d.wait(SEC / 100);
        d.picture(name);
        assert_eq!(d.papers(), 1);
    }
    assert_eq!(d.look().0, Some(30));
    assert_eq!(d.look().0, None);
}

#[test]
fn an_unchanged_window_stays_live_with_the_same_picture() {
    let mut d = live();
    let tag = d.tag();
    for _ in 0..20 {
        d.run(SEC / 2);
        d.same();
        let News::Still { at_ms } = d.look().1 else {
            panic!("no news");
        };
        assert_eq!(at_ms, d.set(|s| s.time.wall_ms));
        assert_eq!(d.capture.state(), State::Live);
    }
    // The picture keeps the time when it was taken.
    assert!(tag.shown == START && d.capture.is_current(&tag));
}

#[test]
fn without_news_a_picture_is_not_live() {
    let mut d = live();
    let tag = d.tag();
    d.run(LIVE - SEC / 20);
    assert!(d.capture.is_observable() && d.capture.is_current(&tag));
    d.run(SEC / 20);
    assert_eq!(d.capture.state(), State::Frozen);
    assert!(!d.capture.is_observable() && !d.capture.is_current(&tag));
    d.same();
    assert_eq!(d.capture.state(), State::Live);
}

#[test]
fn a_picture_that_comes_late_is_as_old_as_what_it_shows() {
    let mut d = live();
    d.run(3 * SEC);
    d.send(Some(PICTURE), Some(d.at() - LIVE), (80, 60), 2);
    assert_eq!(d.capture.state(), State::Frozen);
    let now = d.set(|s| s.time.wall_ms);
    let at_ms = now - LIVE as f64 / 1e6;
    assert_eq!(d.look(), (Some(2), News::Frame { at_ms }));
}

#[test]
fn every_status_of_macos_has_its_meaning() {
    for (status, alive) in [
        (Some(PICTURE), true),
        (Some(SAME), true),
        (Some(FIRST), true),
        (Some(DARK), false),
        (Some(PAUSED), false),
        (Some(STOPPED), false),
        (Some(6), false),
        (Some(-1), false),
        (None, false),
    ] {
        let d = live();
        d.wait(SEC / 10);
        d.send(status, Some(d.at()), (80, 60), 2);
        assert_eq!(d.capture.is_observable(), alive, "{status:?}");
    }
}

#[test]
fn after_a_gap_only_a_new_picture_is_live() {
    let mut d = live();
    let tag = d.tag();
    d.wait(SEC / 10);
    d.send(Some(DARK), Some(d.at()), (80, 60), 0);
    d.wait(SEC / 10);
    d.same();
    assert_eq!(d.look(), (None, News::Nothing));
    assert!(!d.capture.is_current(&tag));
    assert_eq!(d.capture.state(), State::Frozen);
    d.wait(SEC / 10);
    d.picture(2);
    assert_eq!(d.look().0, Some(2));
    assert_eq!(d.capture.state(), State::Live);
}

#[test]
fn a_picture_that_cannot_be_used_makes_the_kept_one_old() {
    let now = START + SEC;
    for at in [None, Some(START), Some(START - 1), Some(now + ROUNDING + 1)] {
        let mut d = live();
        d.look();
        d.wait(SEC);
        d.send(Some(PICTURE), at, (80, 60), 2);
        assert_eq!(d.capture.state(), State::Frozen, "{at:?}");
        assert_eq!(d.look(), (None, News::Nothing), "{at:?}");
    }
    let mut d = live();
    d.look();
    d.wait(SEC);
    let (sink, time) = d.set(|s| (s.sinks[0].clone(), s.time));
    sink.notice(time, Some(PICTURE), Some(time.uptime), || None);
    assert_eq!(d.look(), (None, News::Nothing));
    assert_eq!(d.capture.state(), State::Frozen);
}

#[test]
fn still_the_same_needs_a_picture_and_a_newer_time() {
    let mut d = desk();
    d.watch.step();
    d.same();
    assert_eq!(d.capture.state(), State::Ready);
    assert_eq!(d.look(), (None, News::Nothing));
    let mut d = live();
    d.look();
    for at in [None, Some(START), Some(START + ROUNDING + 1)] {
        d.send(Some(SAME), at, (80, 60), 0);
        assert_eq!(d.look(), (None, News::Nothing), "{at:?}");
    }
}

#[test]
fn a_picture_that_is_too_large_ends_the_capture() {
    for size in [(LONGEST_SIDE + 1, 60), (80, LONGEST_SIDE + 1), (0, 60)] {
        let mut d = live();
        d.wait(SEC / 10);
        d.send(Some(PICTURE), Some(d.at()), size, 2);
        d.assert_over(End::Failed);
    }
    let mut d = live();
    d.wait(SEC / 10);
    d.send(Some(PICTURE), Some(d.at()), (LONGEST_SIDE, 60), 2);
    assert_eq!(d.look().0, Some(2));
}

#[test]
fn the_size_has_a_limit_and_keeps_its_shape() {
    assert_eq!(picture_size(800.0, 600.0, 2.0), Some((1600, 1200)));
    assert_eq!(picture_size(1920.0, 1080.0, 2.0), Some((1920, 1080)));
    assert_eq!(picture_size(600.0, 3000.0, 2.0), Some((384, 1920)));
    assert_eq!(picture_size(9000.0, 1.0, 1.0), Some((1920, 1)));
    for bad in [0.0, -5.0, f64::NAN, f64::INFINITY] {
        assert_eq!(picture_size(bad, 600.0, 2.0), None);
        assert_eq!(picture_size(800.0, bad, 2.0), None);
        assert_eq!(picture_size(800.0, 600.0, bad), None);
    }
}

#[test]
fn few_pictures_wait_and_they_come_at_a_chosen_pace() {
    let (queue, pace) = (QUEUE, PICTURES_PER_SECOND);
    assert!((1..=8).contains(&queue), "{queue}");
    assert!((1..=30).contains(&pace), "{pace}");
}

#[test]
fn nothing_is_asked_or_started_without_permission_or_support() {
    let mut d = desk();
    d.set(|s| s.permitted = false);
    assert!(!d.watch.step());
    d.assert_over(End::NoPermission);
    assert_eq!(d.set(|s| (s.asked, s.begun)), (0, 0));
    assert!(d.capture.is_settled());
    let mut d = desk();
    d.set(|s| s.supported = false);
    assert!(!d.watch.step());
    d.assert_over(End::Unsupported);
    assert_eq!(d.set(|s| (s.threads.len(), s.begun)), (0, 0));
}

#[test]
fn a_stop_or_cancellation_before_the_start_starts_nothing() {
    let mut d = desk();
    d.stop.request();
    assert!(!d.watch.step());
    d.assert_over(End::Stopped);
    assert_eq!(d.set(|s| s.begun), 0);
    let mut d = desk();
    d.capture.cancel();
    assert!(!d.watch.step());
    d.assert_over(End::Cancelled);
    assert_eq!(d.set(|s| s.begun), 0);
}

#[test]
fn an_excluded_or_unknown_app_is_never_started() {
    type Change = fn(&mut Owner);
    let cases: [(End, Change); 17] = [
        (End::Excluded, |o| o.ours = true),
        (End::Excluded, |o| {
            o.bundle_id = "com.mandarange.hypersky".into()
        }),
        (End::Excluded, |o| {
            o.bundle_id = "COM.Mandarange.HyperSky".into()
        }),
        (End::Excluded, |o| {
            o.bundle_id = "com.apple.Passwords".into()
        }),
        (End::Excluded, |o| {
            o.bundle_id = "com.apple.passwords".into()
        }),
        (End::Excluded, |o| {
            o.bundle_id = "com.apple.keychainaccess".into()
        }),
        (End::Excluded, |o| {
            o.program = "/System/Library/CoreServices/loginwindow.app/Contents/MacOS/x".into()
        }),
        (End::Excluded, |o| o.program = "/system/library/x".into()),
        (End::Excluded, |o| {
            o.program = "/System/Cryptexes/App/usr/libexec/AuthenticationServicesAgent".into()
        }),
        (End::Excluded, |o| {
            o.program = "/System/Volumes/Preboot/Cryptexes/App/System/Library/x".into()
        }),
        (End::Excluded, |o| {
            o.bundle_id = "com.apple.finder".into();
            o.program = "/Applications/Finder.app/Contents/MacOS/Finder".into();
        }),
        (End::TargetUnknown, |o| o.bundle_id.clear()),
        (End::TargetUnknown, |o| o.program.clear()),
        (End::TargetUnknown, |o| o.program = "TextEdit".into()),
        (End::NotShared, |o| o.shared = false),
        (End::TargetChanged, |o| o.pid = 8),
        (End::TargetChanged, |o| o.started = 12),
    ];
    for (i, (end, change)) in cases.into_iter().enumerate() {
        let mut d = desk();
        d.set(|s| change(s.owner.as_mut().unwrap()));
        assert!(!d.watch.step());
        assert_eq!(d.set(|s| s.begun), 0, "case {i}");
        assert_eq!(d.look().1, News::End(end), "case {i}");
        d.assert_over(end);
    }
    // An app that may be captured, but the window was linked while another one had it.
    for id in ["com.example.x", "com.apple.textedit"] {
        let mut of = target();
        of.bundle_id = id.into();
        assert_eq!(owner().check(&of), Err(End::TargetChanged), "{id}");
    }
}

#[test]
fn only_an_allowed_app_is_started() {
    for (i, (end, id, program)) in STRANGERS.into_iter().enumerate() {
        let mut d = desk();
        d.set(|s| s.belongs_to(id, program));
        assert!(!d.watch.step(), "case {i}");
        assert_eq!(d.set(|s| (s.asked, s.begun)), (1, 0), "case {i}");
        d.assert_over(end);
        assert!(d.capture.is_settled(), "case {i}");
        // Also when the window was linked to this very app.
        let (mut who, mut of) = (owner(), target());
        who.bundle_id = id.into();
        who.program = program.into();
        of.bundle_id = id.into();
        assert_eq!(who.check(&of), Err(end), "case {i}");
    }
    let mut d = desk();
    assert!(d.watch.step());
    assert_eq!(d.set(|s| s.begun), 1);
}

#[test]
fn a_capture_ends_when_its_window_belongs_to_an_app_that_is_not_allowed() {
    for (i, (end, id, program)) in STRANGERS.into_iter().enumerate() {
        let mut d = live();
        d.run(CHECK_EVERY);
        assert!(d.capture.is_observable(), "case {i}");
        d.set(|s| s.belongs_to(id, program));
        d.run(CHECK_EVERY);
        assert_eq!(d.set(|s| (s.begun, s.ends)), (1, 1), "case {i}");
        // Neither the picture that was waiting nor one that comes now.
        d.assert_over(end);
        // It stays over when the allowed app is back.
        d.set(|s| s.belongs_to(APP, PROGRAM));
        d.run(10 * SEC);
        assert_eq!(d.set(|s| (s.begun, s.ends)), (1, 1), "case {i}");
        d.assert_over(end);
    }
}

/// The table of the security rules. `os-control` has the same one for inputs.
#[test]
fn a_capture_follows_the_same_rule_as_an_input() {
    let app = "com.apple.a";
    let refused = [
        (app, "/System/Library/CoreServices/loginwindow.app/x"),
        (app, "/System/iOSSupport/System/Library/x"),
        (app, "/System/Volumes/Preboot/Cryptexes/App/usr/libexec/x"),
        (
            app,
            "/System/Volumes/Preboot/Cryptexes/OS/System/Applications/x",
        ),
        (
            app,
            "/System/Volumes/Preboot/Cryptexes/Incoming/App/System/Applications/x",
        ),
        (app, "/System/Volumes/Update/x"),
        (app, "/System/LibraryX/Notes"),
        (app, "/system/library/x"),
        (app, "/usr/libexec/x"),
        (app, "/usr/localx/x"),
        (app, "/bin/x"),
        (app, "/sbin/x"),
        (app, "/Library/Apple/System/Library/x"),
        (
            "com.apple.Passwords.MenuBarExtra",
            "/System/Applications/Passwords.app/x",
        ),
        ("com.apple.finder", "/System/Applications/Finder.app/x"),
        // An app that may only be watched gets no exception for its place.
        ("com.apple.Terminal", "/System/Library/x"),
    ];
    let finder = "/System/Library/CoreServices/Finder.app/Contents/MacOS/Finder";
    // Only the list of allowed apps keeps these out.
    let others = [
        (app, "/Applications/Notes.app/x"),
        (app, "/System/Applications/Notes.app/x"),
        (
            app,
            "/System/Volumes/Preboot/Cryptexes/App/System/Applications/Safari.app/x",
        ),
        (
            app,
            "/System/Cryptexes/App/System/Applications/Safari.app/x",
        ),
        ("com.apple.finder", finder),
        (app, "/SystemX/x"),
        (app, "/usr/local/x"),
        (app, "/Library/AppleX/x"),
        ("com.apple.PasswordsX", "/Applications/x"),
        // Never an input, but a window that the user chose may be watched.
        ("com.apple.systempreferences", "/System/Applications/x"),
        ("com.apple.Terminal", "/System/Applications/x"),
        ("com.apple.ScriptEditor2", "/System/Applications/x"),
        ("com.apple.Automator", "/System/Applications/x"),
        ("com.apple.shortcuts", "/System/Applications/x"),
    ];
    for (end, apps) in [
        (End::Excluded, &refused[..]),
        (End::NotAllowed, &others[..]),
    ] {
        for (id, program) in apps {
            let mut d = desk();
            d.set(|s| s.belongs_to(id, program));
            assert!(!d.watch.step(), "{id} {program}");
            assert_eq!(d.set(|s| s.begun), 0, "{id} {program}");
            d.assert_over(end);
        }
    }
}

#[test]
fn a_window_that_is_gone_or_not_readable_is_not_started() {
    for end in [End::TargetChanged, End::TargetUnknown] {
        let mut d = desk();
        d.set(|s| s.owner = Err(end));
        assert!(!d.watch.step());
        d.assert_over(end);
        assert_eq!(d.set(|s| s.begun), 0);
    }
    // No window, or two that look alike, in the list of ScreenCaptureKit. Nothing else is tried.
    let mut d = desk();
    d.set(|s| s.begin = Err(End::TargetUnknown));
    assert!(!d.watch.step());
    d.assert_over(End::TargetUnknown);
    assert_eq!(d.set(|s| s.begun), 1);
}

#[test]
fn a_window_without_a_readable_title_is_not_linked() {
    assert!(Title::new(String::new()).is_none());
    let title = Title::new("Draft".into()).unwrap();
    assert!(title.is("Draft") && !title.is("draft") && !title.is(""));
}

#[test]
fn a_window_with_another_title_than_the_linked_one_is_not_started() {
    // The list of ScreenCaptureKit still has the linked title. One of the two is not enough.
    for title in [Some("Draft 2"), Some("draft"), Some(""), None] {
        let mut d = desk();
        d.set(|s| s.owner.as_mut().unwrap().title = title.map(Into::into));
        assert!(!d.watch.step(), "{title:?}");
        assert_eq!(d.set(|s| s.begun), 0, "{title:?}");
        d.assert_over(End::TargetUnknown);
        assert!(d.capture.is_settled(), "{title:?}");
    }
}

#[test]
fn a_stop_ends_the_stream_and_drops_the_picture() {
    let mut d = live();
    d.stop.request();
    d.assert_over(End::Stopped); // Before the watch has noticed.
    d.watch.step();
    assert_eq!(d.set(|s| s.ends), 1);
    d.run(SEC);
    assert_eq!(d.set(|s| (s.begun, s.ends)), (1, 1));
    assert!(d.capture.is_settled());
}

#[test]
fn a_late_picture_after_the_stop_is_not_even_kept() {
    // Nobody looked since the stop, so this is the first moment that anything could notice it.
    let d = live();
    d.stop.request();
    d.wait(SEC / 10);
    d.picture(2);
    assert_eq!(d.papers(), 0);
}

#[test]
fn a_cancellation_ends_only_its_own_capture() {
    let stop = Arc::<Stop>::default();
    let mut a = desk_on(mac(), stop.clone(), Mode::Stream);
    let mut b = desk_on(mac(), stop, Mode::Stream);
    for d in [&mut a, &mut b] {
        d.watch.step();
        d.picture(1);
    }
    a.capture.cancel();
    assert_eq!(a.papers(), 0);
    a.assert_over(End::Cancelled);
    a.run(SEC);
    assert_eq!(a.set(|s| s.ends), 1);
    assert_eq!(b.look().0, Some(1));
    assert_eq!(b.set(|s| s.ends), 0);
}

#[test]
fn letting_go_of_a_capture_ends_it() {
    let Desk {
        mac,
        capture,
        mut watch,
        ..
    } = live();
    drop(capture);
    assert_eq!(mac.papers.load(SeqCst), 0);
    watch.step();
    assert_eq!(mac.set.lock().unwrap().ends, 1);
}

#[test]
fn trouble_while_it_runs_ends_the_stream() {
    type Change = fn(&mut Set);
    let cases: [(End, Change); 6] = [
        (End::PermissionLost, |s| s.permitted = false),
        (End::TargetChanged, |s| s.owner = Err(End::TargetChanged)),
        (End::TargetUnknown, |s| s.owner = Err(End::TargetUnknown)),
        (End::TargetChanged, |s| {
            s.owner.as_mut().unwrap().started = 12
        }),
        (End::NotShared, |s| s.owner.as_mut().unwrap().shared = false),
        (End::Excluded, |s| {
            s.owner.as_mut().unwrap().program = "/System/Library/x".into()
        }),
    ];
    for (end, change) in cases {
        let mut d = live();
        d.set(change);
        d.run(CHECK_EVERY);
        assert_eq!(d.set(|s| s.ends), 1, "{end:?}");
        d.assert_over(end);
        // Nothing starts again by itself, also when all is well again.
        d.set(|s| {
            s.permitted = true;
            s.owner = Ok(owner());
        });
        d.run(10 * SEC);
        assert_eq!(d.set(|s| (s.begun, s.ends)), (1, 1), "{end:?}");
        d.assert_over(end);
    }
}

#[test]
fn a_new_title_or_size_makes_every_older_picture_worthless() {
    type Change = fn(&mut Owner);
    // Whether it is still the window that was linked.
    let cases: [(bool, Change); 4] = [
        (false, |o| o.title = Some("Draft 2".into())),
        (false, |o| o.title = Some(String::new())),
        (true, |o| o.size = Some((801.0, 600.0))),
        (true, |o| o.size = Some((800.0, 599.0))),
    ];
    for (i, (linked, change)) in cases.into_iter().enumerate() {
        let mut d = live();
        let tag = d.tag();
        d.run(CHECK_EVERY);
        assert!(d.capture.is_current(&tag), "case {i}");
        d.set(|s| change(s.owner.as_mut().unwrap()));
        d.run(CHECK_EVERY);
        assert!(!d.capture.is_current(&tag), "case {i}");
        assert_eq!(d.set(|s| (s.begun, s.ends)), (1, 1), "case {i}");
        d.assert_over(End::WindowChanged);
        // A new capture may show it with its new size, but not with a new title.
        let mut new = desk_on(d.mac.clone(), d.stop.clone(), Mode::Stream);
        assert_eq!(new.watch.step(), linked, "case {i}");
        if linked {
            new.run(CHECK_EVERY);
            assert_eq!(new.capture.state(), State::Ready, "case {i}");
        } else {
            assert_eq!(new.set(|s| s.begun), 1, "case {i}");
            new.assert_over(End::TargetUnknown);
        }
    }
    // Linked anew with the new title.
    let mac = mac();
    {
        let mut set = mac.set.lock().unwrap();
        set.owner.as_mut().unwrap().title = Some("Draft 2".into());
        set.listed = "Draft 2";
    }
    let mut new = desk_linked_to("Draft 2", mac, Arc::default(), Mode::Stream);
    assert!(new.watch.step());
    new.run(CHECK_EVERY);
    assert_eq!(new.capture.state(), State::Ready);
}

#[test]
fn a_title_or_size_that_nobody_can_read_is_no_good_check() {
    let cases: [fn(&mut Owner); 2] = [|o| o.title = None, |o| o.size = None];
    for hide in cases {
        let mut d = desk();
        d.set(|s| hide(s.owner.as_mut().unwrap()));
        assert!(!d.watch.step());
        d.assert_over(End::TargetUnknown);
        assert_eq!(d.set(|s| s.begun), 0);
        // While it runs, the permission may be gone. For a moment that is like a slow answer.
        let mut d = live();
        d.set(|s| hide(s.owner.as_mut().unwrap()));
        d.run(CHECK_LATE - SEC / 10);
        assert_eq!(d.capture.end(), None);
        d.set(|s| s.owner = Ok(owner()));
        d.run(CHECK_LATE - SEC / 10);
        assert_eq!(d.capture.end(), None);
        d.set(|s| hide(s.owner.as_mut().unwrap()));
        d.run(CHECK_LATE);
        d.assert_over(End::CheckLate);
    }
}

/// Live, and the last of its checks was the first one that could not read everything.
fn unread(hide: fn(&mut Owner)) -> Desk {
    let mut d = live();
    d.run(CHECK_EVERY - SEC / 20);
    d.set(|s| hide(s.owner.as_mut().unwrap()));
    assert!(d.capture.is_observable());
    let asked = d.set(|s| s.asked);
    d.run(SEC / 20);
    assert_eq!(d.set(|s| s.asked), asked + 1);
    // Nothing may be entered, but this is no end, so nothing is reported that would lock everything.
    assert!(!d.capture.is_observable());
    assert_eq!((d.capture.state(), d.capture.end()), (State::Live, None));
    d
}

#[test]
fn one_check_that_cannot_read_everything_blocks_input_until_the_next_good_one() {
    let cases: [fn(&mut Owner); 3] = [
        |o| o.title = None,
        |o| o.size = None,
        |o| (o.title, o.size) = (None, None),
    ];
    for hide in cases {
        // The same again: it is over by itself.
        let mut d = unread(hide);
        d.set(|s| s.owner = Ok(owner()));
        assert!(!d.capture.is_observable()); // Nobody has read it yet.
        d.run(SEC / 20);
        assert!(d.capture.is_observable());
        assert_eq!((d.capture.end(), d.set(|s| s.ends)), (None, 0));

        // Only a part of it is not enough, and a new picture does not help.
        let mut d = unread(hide);
        for part in [cases[0], cases[1]] {
            d.set(|s| s.owner = Ok(owner()));
            d.set(|s| part(s.owner.as_mut().unwrap()));
            d.run(SEC / 20);
            d.picture(2);
            assert!(!d.capture.is_observable());
            assert_eq!(d.capture.end(), None);
        }

        // Something else.
        let others: [fn(&mut Owner); 3] = [
            |o| o.title = Some("Draft 2".into()),
            |o| o.title = Some(String::new()),
            |o| o.size = Some((801.0, 600.0)),
        ];
        for other in others {
            let mut d = unread(hide);
            d.set(|s| s.owner = Ok(owner()));
            d.set(|s| other(s.owner.as_mut().unwrap()));
            d.run(SEC / 20);
            assert_eq!(d.set(|s| s.ends), 1);
            d.assert_over(End::WindowChanged);
        }

        // It stays like this: counted from the last good check, not from the first bad one.
        let mut d = unread(hide);
        d.run(CHECK_LATE - CHECK_EVERY - SEC / 20);
        d.picture(2);
        assert!(!d.capture.is_observable());
        assert_eq!(d.capture.end(), None);
        d.run(SEC / 20);
        assert_eq!(d.set(|s| s.ends), 1);
        d.assert_over(End::CheckLate);
    }
}

#[test]
fn a_picture_supports_no_approval_until_everything_can_be_read_again() {
    let cases: [fn(&mut Owner); 2] = [|o| o.title = None, |o| o.size = None];
    for hide in cases {
        for another in [false, true] {
            let mut d = unread(hide);
            let mut tag = d.tag();
            assert!(!d.capture.is_observable() && !d.capture.is_current(&tag));
            if another {
                d.picture(2);
                tag = d.tag();
                assert_eq!(tag.number, 2);
                assert!(!d.capture.is_observable() && !d.capture.is_current(&tag));
            }
            // The same title and size as before, and the picture is still the newest one.
            d.set(|s| s.owner = Ok(owner()));
            assert!(!d.capture.is_observable() && !d.capture.is_current(&tag));
            d.run(SEC / 20);
            assert!(d.capture.is_observable() && d.capture.is_current(&tag));
        }
    }
}

#[test]
fn a_handle_knows_the_end_without_the_capture_and_without_the_watch() {
    fn shared<T: Send + Sync + 'static>(_: &T) {}
    let mut d = desk();
    let handle = d.capture.handle();
    shared(&handle);
    d.watch.step();
    assert_eq!((handle.had_picture(), handle.end()), (false, None));
    d.picture(1);
    assert_eq!((handle.had_picture(), handle.end()), (true, None));
    // The watch hangs and nobody looks at pictures.
    d.wait(CHECK_LATE);
    assert_eq!(handle.end(), Some(End::CheckLate));
    assert!(handle.had_picture() && !handle.is_settled());

    let d = live();
    d.set(|s| s.ended = None);
    let (handle, other) = (d.capture.handle(), d.capture.handle());
    drop(other); // Only the capture itself ends it.
    assert_eq!(handle.end(), None);
    let Desk {
        mac,
        capture,
        mut watch,
        ..
    } = d;
    drop(capture);
    assert_eq!(handle.end(), Some(End::Cancelled));
    watch.step();
    watch.step();
    assert!(!handle.is_settled());
    mac.set.lock().unwrap().ended = Some(true);
    watch.step();
    assert!(handle.is_settled());
}

#[test]
fn a_check_that_hangs_ends_the_delivery() {
    let mut d = live();
    d.look();
    d.wait(CHECK_LATE - 1);
    d.same();
    assert_eq!(d.capture.state(), State::Live);
    d.wait(1);
    // The watch did not come back from its question. The other side still notices.
    d.assert_over(End::CheckLate);
}

#[test]
fn a_good_answer_that_comes_too_late_is_no_check() {
    // It makes no difference whether somebody looked at the state while the question was out.
    for looked in [false, true] {
        let mut d = live();
        d.look();
        d.wait(CHECK_EVERY);
        let handle = d.capture.handle();
        d.set(|s| {
            s.answer_takes = CHECK_LATE - CHECK_EVERY;
            s.meanwhile = Some(Box::new(move || {
                if looked {
                    handle.state();
                }
            }));
        });
        d.watch.step();
        assert_eq!(d.set(|s| s.ends), 1, "looked: {looked}");
        d.assert_over(End::CheckLate);
    }
}

#[test]
fn a_late_answer_is_late_whatever_it_says() {
    let cases: [fn(&mut Set); 6] = [
        |_| {},
        |s| s.permitted = false,
        |s| s.owner = Err(End::TargetChanged),
        |s| s.owner.as_mut().unwrap().title = Some("Draft 2".into()),
        |s| s.owner.as_mut().unwrap().size = Some((801.0, 600.0)),
        |s| s.owner.as_mut().unwrap().title = None,
    ];
    for (i, change) in cases.into_iter().enumerate() {
        let mut d = live();
        d.wait(CHECK_EVERY);
        d.set(change);
        d.set(|s| s.permission_takes = CHECK_LATE - CHECK_EVERY);
        d.watch.step();
        assert_eq!(d.set(|s| s.ends), 1, "case {i}");
        d.assert_over(End::CheckLate);
    }
}

#[test]
fn a_slow_answer_in_time_counts_from_before_the_question() {
    let mut d = live();
    d.wait(CHECK_EVERY);
    d.set(|s| s.answer_takes = CHECK_LATE - CHECK_EVERY - 1);
    d.watch.step();
    assert_eq!(d.capture.end(), None);
    // From here on the watch hangs.
    d.wait(CHECK_EVERY);
    assert_eq!(d.capture.end(), None);
    d.wait(1);
    d.assert_over(End::CheckLate);
}

#[test]
fn the_time_of_a_slow_start_counts_too() {
    let mut d = desk();
    d.set(|s| s.start_takes = CHECK_LATE - 1);
    assert!(d.watch.step());
    assert_eq!(d.capture.end(), None);
    let mut d = desk();
    d.set(|s| s.start_takes = CHECK_LATE);
    d.watch.step();
    assert_eq!(d.capture.end(), Some(End::CheckLate));
    d.watch.step();
    assert_eq!(d.set(|s| (s.begun, s.ends)), (1, 1));
}

#[test]
fn sleep_during_the_start_is_the_reason_that_stays() {
    let mut d = desk();
    let set = d.mac.set.clone();
    let sleeps = move || set.lock().unwrap().time.slept += SEC;
    d.set(|s| s.during_permission = Some(Box::new(sleeps)));
    assert!(d.watch.step());
    assert_eq!(d.set(|s| s.begun), 1);
    // A cancellation looks at no clock. So the start itself has to notice that the Mac slept.
    d.capture.cancel();
    assert_eq!(d.capture.end(), Some(End::Slept));
    d.assert_over(End::Slept);
}

#[test]
fn a_good_answer_does_not_reopen_what_ended_meanwhile() {
    for end in [End::Stopped, End::Cancelled, End::Slept] {
        let mut d = live();
        d.look();
        d.wait(CHECK_EVERY);
        let (stop, handle, set) = (d.stop.clone(), d.capture.handle(), d.mac.set.clone());
        let happens = move || match end {
            End::Stopped => {
                stop.request();
            }
            End::Cancelled => handle.cancel(),
            _ => set.lock().unwrap().time.slept += SEC,
        };
        d.set(|s| s.meanwhile = Some(Box::new(happens)));
        d.watch.step();
        assert_eq!(d.set(|s| s.ends), 1, "{end:?}");
        d.assert_over(end);
    }
}

#[test]
fn a_slow_question_leaves_macos_its_time_to_confirm_the_end() {
    let mut d = live();
    d.wait(CHECK_EVERY);
    d.set(|s| {
        s.owner = Err(End::TargetChanged);
        s.answer_takes = 2 * ANSWER;
        s.ended = None;
    });
    d.watch.step();
    assert_eq!(d.set(|s| s.ends), 1);
    d.run(ANSWER / 2);
    assert!(!d.capture.is_settled());
    d.set(|s| s.ended = Some(true));
    d.run(SEC / 20);
    assert!(d.capture.is_settled());
}

#[test]
fn an_error_of_macos_has_its_meaning_and_is_never_tried_again() {
    for (code, end) in [
        (-3801, End::PermissionLost),
        (-3817, End::EndedOutside),
        (-3821, End::EndedOutside),
        (-3802, End::Failed),
        (-3815, End::Failed),
        (1, End::Failed),
    ] {
        assert_eq!(End::of_error(code), end);
        let mut d = live();
        let sink = d.set(|s| s.sinks[0].clone());
        sink.gone(End::of_error(code));
        d.assert_over(end);
        d.run(10 * SEC);
        assert_eq!(d.set(|s| (s.begun, s.ends)), (1, 0), "{code}");
        assert!(d.capture.is_settled());
    }
}

#[test]
fn the_page_gets_one_of_its_own_states() {
    use State::*;
    for (end, state) in [
        (End::Stopped, Lost),
        (End::Cancelled, Lost),
        (End::Done, Lost),
        (End::NoPermission, NoPermission),
        (End::PermissionLost, NoPermission),
        (End::CheckLate, Lost),
        (End::Unsupported, Unsupported),
        (End::Excluded, Unsupported),
        (End::NotAllowed, Unsupported),
        (End::NotShared, Unsupported),
        (End::TargetChanged, Lost),
        (End::TargetUnknown, Lost),
        (End::WindowChanged, Lost),
        (End::EndedOutside, Lost),
        (End::Slept, Lost),
        (End::ClockChanged, Lost),
        (End::Failed, Lost),
    ] {
        assert_eq!(end.state(), state, "{end:?}");
    }
}

#[test]
fn an_old_stream_has_no_way_into_a_new_one() {
    let mut old = live();
    let tag = old.tag();
    let mut new = desk_on(old.mac.clone(), old.stop.clone(), Mode::Stream);
    old.capture.cancel();
    new.watch.step();
    old.wait(SEC / 10);
    old.picture(2); // `sinks[0]` is the one of the old stream.
    assert_eq!(new.capture.state(), State::Ready);
    assert_eq!(new.look(), (None, News::Nothing));
    let (sink, now) = new.set(|s| (s.sinks[1].clone(), s.time));
    sink.notice(now, Some(PICTURE), Some(now.uptime), || {
        Some((80, 60, new.paper(3)))
    });
    let fresh = new.tag();
    assert!(fresh.generation > tag.generation);
    assert!(new.capture.is_current(&fresh));
    // A tag that differs in one thing only.
    for change in [
        |t: &mut Tag| t.generation -= 1,
        |t: &mut Tag| t.number += 1,
        |t: &mut Tag| t.target.generation += 1,
        |t: &mut Tag| t.target.window_id += 1,
    ] {
        let mut other = fresh.clone();
        change(&mut other);
        assert!(!new.capture.is_current(&other));
    }
}

#[test]
fn a_picture_that_was_replaced_is_not_current() {
    let mut d = live();
    let tag = d.tag();
    d.wait(SEC / 10);
    d.picture(2);
    assert!(!d.capture.is_current(&tag));
}

#[test]
fn sleep_and_a_clock_that_goes_back_end_the_capture() {
    let mut d = live();
    d.look();
    d.set(|s| s.time.slept += SEC);
    d.assert_over(End::Slept);
    let mut d = live();
    d.look();
    d.wait(SEC / 10);
    d.picture(2);
    d.set(|s| s.time.wall_ms -= 3_600_000.0);
    d.assert_over(End::ClockChanged);
}

#[test]
fn the_time_for_the_page_always_grows() {
    let mut d = live();
    let News::Frame { at_ms: first } = d.look().1 else {
        panic!("no picture");
    };
    d.wait(SEC / 100);
    d.picture(2);
    d.set(|s| s.time.wall_ms -= 30.0);
    let (name, News::Frame { at_ms }) = d.look() else {
        panic!("no picture");
    };
    assert!(name == Some(2) && at_ms > first && at_ms < first + 1.0);
}

#[test]
fn a_stop_while_a_picture_is_drawn_takes_it_back() {
    let mut d = live();
    let stop = d.stop.clone();
    let news = d.capture.look(|_| {
        stop.request();
    });
    assert_eq!(news, News::End(End::Stopped));
    assert_eq!(d.papers(), 0);
}

#[test]
fn a_capture_without_any_picture_fails_after_a_while() {
    let mut d = desk();
    d.watch.step();
    d.run(FIRST_PICTURE - SEC / 20);
    assert_eq!(d.capture.state(), State::Ready);
    d.run(SEC / 20);
    d.assert_over(End::Failed);
    assert_eq!(d.set(|s| s.ends), 1);
}

#[test]
fn the_end_waits_for_the_answer_to_the_start() {
    let mut d = desk();
    d.set(|s| s.answered = false);
    d.watch.step();
    d.capture.cancel();
    d.run(SEC);
    assert_eq!(d.set(|s| s.ends), 0);
    d.set(|s| s.answered = true);
    d.run(SEC / 10);
    assert_eq!(d.set(|s| s.ends), 1);
    // No answer at all: after a while the end is asked for anyway.
    let mut d = desk();
    d.set(|s| s.answered = false);
    d.watch.step();
    d.capture.cancel();
    d.run(ANSWER + SEC / 10);
    assert_eq!(d.set(|s| s.ends), 1);
}

#[test]
fn a_late_check_waits_for_the_answer_to_the_start_too() {
    for answer in [true, false] {
        let mut d = desk();
        d.set(|s| (s.answered, s.ended) = (false, None));
        assert!(d.watch.step());
        d.wait(CHECK_EVERY);
        d.set(|s| s.answer_takes = CHECK_LATE - CHECK_EVERY);
        assert!(d.watch.step());
        assert_eq!(d.capture.end(), Some(End::CheckLate));
        // The time to answer is counted from after the slow question.
        d.run(if answer { SEC } else { ANSWER - SEC / 20 });
        assert_eq!(d.set(|s| (s.begun, s.ends)), (1, 0));
        d.set(|s| s.answered = answer);
        d.run(SEC / 20);
        assert_eq!(d.set(|s| (s.begun, s.ends)), (1, 1));
        assert!(!d.capture.is_settled());
        if answer {
            d.set(|s| s.ended = Some(true));
            d.run(SEC / 20);
            assert!(d.capture.is_settled());
        } else {
            d.run(2 * ANSWER);
            assert!(!d.watch.step() && !d.capture.is_settled());
        }
        assert_eq!(d.set(|s| s.ends), 1);
        d.assert_over(End::CheckLate);
    }
}

#[test]
fn an_end_counts_only_when_macos_confirmed_it() {
    for ended in [None, Some(false)] {
        let mut d = live();
        d.set(|s| s.ended = ended);
        d.capture.cancel();
        d.run(2 * ANSWER);
        assert!(!d.watch.step(), "the watch gives up");
        assert!(!d.capture.is_settled(), "{ended:?}");
        assert_eq!(d.set(|s| s.ends), 1);
    }
    let mut d = live();
    d.set(|s| s.ended = None);
    d.capture.cancel();
    d.run(SEC / 2);
    assert!(!d.capture.is_settled());
    d.set(|s| s.ended = Some(true));
    d.run(SEC / 20);
    assert!(d.capture.is_settled());
}

#[test]
fn a_single_picture_ends_its_capture() {
    let mut d = desk_on(mac(), Arc::default(), Mode::Once);
    d.watch.step();
    d.picture(1);
    d.wait(SEC / 100);
    d.picture(2);
    assert_eq!(d.look().0, Some(1));
    d.assert_over(End::Done);
    d.run(SEC);
    assert!(d.capture.is_settled());
    assert_eq!(d.set(|s| (s.begun, s.ends)), (1, 1));
}

#[test]
fn a_panic_leaves_nothing_open() {
    let mac = mac();
    mac.set.lock().unwrap().panics = true;
    let title = Title::new("Draft".into()).unwrap();
    let (mut capture, watch) = Capture::parts(mac, Arc::default(), target(), title, Mode::Stream);
    // The watch lives in its own thread, like the real one.
    let died = thread::spawn(move || watch().step()).join().is_err();
    assert!(died);
    assert_eq!(capture.look(|_| ()), News::End(End::Failed));
    assert!(!capture.is_settled());
}

/// Ends that say nothing about the permission.
const OTHER_ENDS: [End; 6] = [
    End::Cancelled,
    End::Stopped,
    End::Slept,
    End::Done,
    End::WindowChanged,
    End::EndedOutside,
];

/// Ends a running capture for this reason, from somewhere else.
fn ends_it(d: &Desk, end: End) -> Box<dyn FnOnce() + Send> {
    let (stop, handle, set) = (d.stop.clone(), d.capture.handle(), d.mac.set.clone());
    let sink = d.set(|s| s.sinks[0].clone());
    Box::new(move || match end {
        End::Stopped => {
            stop.request();
        }
        End::Cancelled => handle.cancel(),
        End::Slept => set.lock().unwrap().time.slept += SEC,
        // Some of these come from the capture or the watch itself. Here only the reason is put in.
        _ => sink.gone(end),
    })
}

#[test]
fn a_lost_permission_is_kept_whatever_ended_the_capture_first() {
    for end in OTHER_ENDS {
        let mut d = live();
        d.wait(CHECK_EVERY);
        let happens = ends_it(&d, end);
        d.set(|s| {
            s.permitted = false;
            s.during_permission = Some(happens);
        });
        d.watch.step();
        let known = Some(End::PermissionLost);
        assert_eq!(d.capture.permission_trouble(), known, "{end:?}");
        d.run(10 * SEC);
        assert_eq!(d.capture.permission_trouble(), known, "{end:?}");
        assert!(d.capture.is_settled());
        d.assert_over(end);
    }
}

#[test]
fn a_question_that_is_out_too_long_is_late_whatever_ended_the_capture_first() {
    for end in OTHER_ENDS {
        for (about_window, asked) in [(false, false), (false, true), (true, false), (true, true)] {
            let mut d = live();
            d.wait(CHECK_EVERY);
            let (happens, handle) = (ends_it(&d, end), d.capture.handle());
            let set = d.mac.set.clone();
            let hangs = move || {
                happens();
                set.lock().unwrap().pass(CHECK_LATE - CHECK_EVERY - 1);
                assert!(!asked || handle.permission_trouble().is_none());
                set.lock().unwrap().pass(1);
                // There is no answer yet, and maybe never. Whoever asks knows it from the clock.
                assert!(!asked || handle.permission_trouble() == Some(End::CheckLate));
                assert!(!handle.is_settled());
            };
            d.set(|s| {
                if about_window {
                    s.meanwhile = Some(Box::new(hangs));
                } else {
                    s.during_permission = Some(Box::new(hangs));
                }
            });
            d.watch.step(); // The answer is yes, but too late.
            assert_eq!(d.capture.permission_trouble(), Some(End::CheckLate));
            d.assert_over(end);
        }
    }
}

#[test]
fn a_good_answer_in_time_leaves_nothing_to_tell() {
    for end in OTHER_ENDS {
        let mut d = live();
        d.wait(CHECK_EVERY);
        let happens = ends_it(&d, end);
        d.set(|s| {
            s.answer_takes = CHECK_LATE - CHECK_EVERY - 1;
            s.during_permission = Some(happens);
        });
        d.watch.step();
        assert_eq!(d.capture.permission_trouble(), None, "{end:?}");
        d.run(10 * SEC);
        assert_eq!(d.capture.permission_trouble(), None, "{end:?}");
        d.assert_over(end);
    }
}

#[test]
fn time_after_an_end_is_not_late_when_nothing_was_asked() {
    for end in OTHER_ENDS {
        let mut d = live();
        d.run(SEC); // Some good checks.
        assert!(d.set(|s| s.asked) > 1);
        ends_it(&d, end)();
        d.wait(10 * SEC); // The watch did not even look yet.
        assert_eq!(d.capture.permission_trouble(), None, "{end:?}");
        d.run(10 * SEC);
        assert_eq!(d.capture.permission_trouble(), None, "{end:?}");
        d.assert_over(end);
    }
}

#[test]
fn a_single_picture_that_was_handed_over_still_tells_about_the_permission() {
    for (permitted, takes, known) in [
        (false, 0, Some(End::PermissionLost)),
        (true, CHECK_LATE - CHECK_EVERY, Some(End::CheckLate)),
        (true, 0, None),
    ] {
        let mut d = desk_on(mac(), Arc::default(), Mode::Once);
        d.watch.step();
        d.picture(1);
        d.wait(CHECK_EVERY);
        let Desk {
            mac,
            mut capture,
            mut watch,
            ..
        } = d;
        let (handle, its_set) = (capture.handle(), mac.set.clone());
        let looks = move || {
            assert!(matches!(capture.look(|_| ()), News::Frame { .. }));
            its_set.lock().unwrap().pass(takes);
        };
        {
            let mut set = mac.set.lock().unwrap();
            set.permitted = permitted;
            set.during_permission = Some(Box::new(looks));
        }
        watch.step();
        assert_eq!(handle.end(), Some(End::Done));
        assert_eq!(handle.permission_trouble(), known);
    }
}

#[test]
fn what_opening_learns_about_the_permission_stays_after_a_cancellation() {
    type Change = fn(&mut Set);
    let cases: [(Change, End); 3] = [
        (|s| s.permitted = false, End::NoPermission),
        (|s| s.owner = Err(End::PermissionLost), End::PermissionLost),
        (|s| s.begin = Err(End::PermissionLost), End::PermissionLost),
    ];
    for (change, known) in cases {
        for cancelled in [false, true] {
            let mut d = desk();
            d.set(change);
            if cancelled {
                let handle = d.capture.handle();
                d.set(|s| s.during_permission = Some(Box::new(move || handle.cancel())));
            }
            d.watch.step();
            assert!(d.capture.is_settled());
            let first = if cancelled { End::Cancelled } else { known };
            assert_eq!(d.capture.end(), Some(first));
            assert_eq!(d.capture.permission_trouble(), Some(known));
        }
    }
    // Only slow: that is not late, because nothing ran yet.
    let mut d = desk();
    let handle = d.capture.handle();
    d.set(|s| {
        s.answer_takes = 5 * CHECK_LATE;
        s.during_permission = Some(Box::new(move || handle.cancel()));
    });
    d.watch.step();
    d.run(10 * SEC);
    assert_eq!(d.capture.end(), Some(End::Cancelled));
    assert_eq!(d.capture.permission_trouble(), None);
}

#[test]
fn a_stream_that_macos_ends_without_permission_tells_it_after_every_other_end() {
    for end in OTHER_ENDS {
        let d = live();
        let sink = d.set(|s| s.sinks[0].clone());
        ends_it(&d, end)();
        assert_eq!(d.capture.end(), Some(end));
        assert_eq!(d.capture.permission_trouble(), None);
        sink.gone(End::of_error(-3801));
        assert_eq!(d.capture.end(), Some(end));
        assert_eq!(d.capture.permission_trouble(), Some(End::PermissionLost));
        // The first one stays.
        sink.gone(End::NoPermission);
        assert_eq!(d.capture.permission_trouble(), Some(End::PermissionLost));
    }
}

#[test]
fn only_three_ends_are_about_the_permission_and_none_leaves_anything_open() {
    let about = [End::NoPermission, End::PermissionLost, End::CheckLate];
    let others = [
        End::Unsupported,
        End::Excluded,
        End::NotAllowed,
        End::NotShared,
        End::TargetChanged,
        End::TargetUnknown,
        End::ClockChanged,
        End::Failed,
    ];
    for end in about.into_iter().chain(others).chain(OTHER_ENDS) {
        let mut d = live();
        let tag = d.tag();
        assert_eq!(d.capture.permission_trouble(), None);
        d.set(|s| s.sinks[0].clone()).gone(end);
        let known = about.contains(&end).then_some(end);
        assert_eq!(d.capture.permission_trouble(), known, "{end:?}");
        assert!(!d.capture.is_observable() && !d.capture.is_current(&tag));
    }
    // The watch hangs somewhere else. Then this is the first end, and it is told without asking for `end`.
    let d = live();
    d.wait(CHECK_LATE);
    assert_eq!(d.capture.permission_trouble(), Some(End::CheckLate));
}

#[test]
fn a_question_that_dies_is_late_too() {
    let d = live();
    d.wait(CHECK_EVERY);
    let dies: fn() = || panic!("made-up panic");
    d.set(|s| s.during_permission = Some(Box::new(dies)));
    let Desk {
        mac,
        capture,
        mut watch,
        ..
    } = d;
    let step = std::panic::AssertUnwindSafe(|| watch.step());
    assert!(std::panic::catch_unwind(step).is_err());
    drop(watch);
    assert_eq!(capture.end(), Some(End::Failed));
    let pass = |ns| mac.set.lock().unwrap().pass(ns);
    pass(CHECK_LATE - CHECK_EVERY - 1);
    assert_eq!(capture.permission_trouble(), None);
    pass(1);
    assert_eq!(capture.permission_trouble(), Some(End::CheckLate));
    assert!(!capture.is_settled());
}

#[test]
fn what_an_end_says_about_the_permission_can_be_read_as_soon_as_there_is_an_end() {
    for known in [End::NoPermission, End::PermissionLost, End::CheckLate] {
        let mut d = desk();
        let early = d.paper(BREAKS);
        d.set(|s| {
            s.early = Some(early);
            s.begin = Err(known);
        });
        // An end lets go of the picture after it was written down. This one panics there, so nothing
        // that would come later happens any more.
        let step = std::panic::AssertUnwindSafe(|| d.watch.step());
        assert!(std::panic::catch_unwind(step).is_err());
        assert_eq!(d.papers(), 0);
        assert!(!d.capture.is_settled());
        assert_eq!(d.capture.permission_trouble(), Some(known));
        assert_eq!(d.capture.end(), Some(known));
    }
}

#[test]
fn the_first_thing_known_about_the_permission_stays_in_every_order() {
    let about = [End::NoPermission, End::PermissionLost, End::CheckLate];
    for first in about {
        for later in about.into_iter().filter(|end| *end != first) {
            for cancelled in [false, true] {
                let d = live();
                let sink = d.set(|s| s.sinks[0].clone());
                if cancelled {
                    d.capture.cancel();
                }
                let end = if cancelled { End::Cancelled } else { first };
                sink.gone(first);
                assert_eq!(d.capture.permission_trouble(), Some(first));
                sink.gone(later);
                for _ in 0..3 {
                    assert_eq!(d.capture.permission_trouble(), Some(first), "{later:?}");
                    assert_eq!(d.capture.end(), Some(end), "{later:?}");
                    d.wait(CHECK_LATE);
                }
            }
        }
    }
    // The same without anything put in: the answer is no, and it is too late as well. What became known
    // first depends only on whether somebody looked while the question was out.
    for (looked, known) in [(false, End::PermissionLost), (true, End::CheckLate)] {
        let mut d = live();
        d.wait(CHECK_EVERY);
        let handle = d.capture.handle();
        d.set(|s| {
            s.permitted = false;
            s.permission_takes = CHECK_LATE - CHECK_EVERY;
            s.during_permission = Some(Box::new(move || {
                assert!(!looked || handle.permission_trouble() == Some(End::CheckLate));
            }));
        });
        d.watch.step();
        for _ in 0..3 {
            assert_eq!(d.capture.permission_trouble(), Some(known));
            assert_eq!(d.capture.end(), Some(End::CheckLate));
            d.run(SEC);
        }
    }
}

#[test]
fn macos_is_never_asked_on_the_thread_of_the_caller() {
    let (mac, stop) = (mac(), Arc::<Stop>::default());
    let title = Title::new("Draft".into()).unwrap();
    let capture = Capture::open(mac.clone(), stop.clone(), target(), title, Mode::Stream);
    let until = |done: &dyn Fn() -> bool| {
        let tries = AtomicU64::new(0);
        while !done() {
            assert!(tries.fetch_add(1, SeqCst) < 1000, "took too long");
            thread::sleep(std::time::Duration::from_millis(10));
        }
    };
    until(&|| mac.set.lock().unwrap().begun == 1);
    stop.request();
    until(&|| capture.is_settled());
    let set = mac.set.lock().unwrap();
    assert_eq!(set.ends, 1);
    let first = set.threads[0];
    assert!(first != thread::current().id() && set.threads.iter().all(|t| *t == first));
}
