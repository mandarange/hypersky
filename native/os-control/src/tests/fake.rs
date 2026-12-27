//! A Mac that exists only in memory. Its clock moves only when a test says so, and nothing in here makes a
//! call into macOS.
use super::locks;
use crate::control::Point;
use crate::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Debug;
use std::mem::take;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::Duration;

/// Real time, and far more than anything in here takes. What needs longer hangs.
const HANGS: Duration = Duration::from_secs(20);
/// How long a look for something takes that may have come in the meantime.
const POLL: Duration = Duration::from_millis(5);

// What every window of the fake has.
pub const SWITCH: u64 = 1;
pub const FIELD: u64 = 2;
pub const RADIO: u64 = 3;
/// Only after [`World::add_body`].
pub const BODY: u64 = 4;

/// The one app that this version may touch. The rules make no exception for tests, so every window of the fake
/// belongs to it, each one to another run.
///
/// Only the letters of its name and its path are used here. The real app was never opened, and nothing in these
/// tests was checked with it.
pub const TEXT_EDIT: (&str, &str) = (
    "com.apple.TextEdit",
    "/System/Applications/TextEdit.app/Contents/MacOS/TextEdit",
);

pub const ON: Action = Action::Press { on: true };
pub const OFF: Action = Action::Press { on: false };
pub const WHOLE: Shown = Shown {
    complete: true,
    warned: true,
    removed: 0,
};

pub fn fill(text: &str) -> Action {
    Action::Fill {
        text: Text::new(text),
    }
}

/// Element `what` of window `n`.
pub fn id(n: u32, what: u64) -> ElementId {
    ElementId(u64::from(n) * 10 + what)
}

/// Every call that reached the fake, in the order in which it came.
#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    Trusted,
    Identify(i32),
    Read(u32),
    Look(ElementId),
    Touched(u64),
    Composed(ElementId, u64),
    SecureInput,
    Send(ElementId, Input),
    // The record on the disk.
    Ours,
    Begin,
    End(Mark),
}

/// Where a test can step in, in the thread that talks to the fake.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum At {
    Trusted,
    Identify,
    Read,
    Look,
    Touched,
    Composed,
    SecureInput,
    /// The input has reached the fake and has had no effect yet.
    Send,
    /// It has had its effect, and the call is not back yet.
    Sent,
    Slot,
    Checked,
    Dispatch,
    /// The outcome is clear, and it is not written down yet.
    Result,
    Ours,
    /// The start mark is not on the disk yet.
    Begin,
    /// It is there, and the call is not back yet.
    Begun,
    /// The end is not on the disk yet.
    End,
    /// It is there, and the call is not back yet.
    Ended,
    /// Whether an observation may leave is clear, and nobody has the answer yet.
    Answers,
    /// Somebody who waits for an answer is about to look at the time. Only this one is in the thread that waits.
    Waits,
    /// Somebody who asks for the stop has looked at the time, and not at the stop yet. Only this one is in the
    /// thread that asks.
    Asks,
}

pub type Plan = Box<dyn FnOnce() + Send>;
/// What the thread that receives the stop has to do, and who waits for the end of it.
type Beat = (Order, Sender<()>);
pub type Effect = fn(&mut World, ElementId, &Input);
/// What becomes of a true answer about the person at the Mac.
pub type Answer = fn(Heard) -> Result<Heard, OsError>;

pub struct World {
    pub now: Option<u64>,
    pub sleeps: Option<u64>,
    pub trusted: Option<bool>,
    pub owners: Vec<Owner>,
    pub windows: Vec<WindowRef>,
    /// `windows` in here is filled in when somebody looks.
    pub looks: Vec<(ElementId, Look)>,
    /// What a reading says about the words of an element, if it is not what [`World::words_of`] says anyway.
    pub words: Vec<(ElementId, Option<Text>)>,
    /// What macOS says about the secure input right before the first element of a reading and right after the
    /// last one, if it is not what [`World::protects`] says at any time.
    pub around: Option<[Option<bool>; 2]>,
    pub truncated: bool,
    /// The answer to every reading and every look.
    pub error: Option<OsError>,
    /// What an input does.
    pub effect: Effect,
    /// The answer to an input, whatever it did.
    pub refusal: Option<OsError>,
    /// An effect that shows later.
    pub due: Option<(u64, ElementId, Input)>,
    /// The latest time at which the person at the Mac pressed something.
    pub touched_at: Option<u64>,
    /// The latest time at which a letter was put together.
    pub composed_at: Option<u64>,
    pub touched: Answer,
    pub composed: Answer,
    /// The place that receives the stop is not heard while time passes.
    pub silent: bool,
    /// The record on the disk: every mark that began, with its end if it has one.
    pub marks: Vec<Option<Mark>>,
    /// The maker of the record is not sure of it. That stays, and nothing more is written.
    pub unsure: bool,
    /// How often the record answered that it is not sure.
    pub failed: usize,
    /// Where a thread came by with one of our locks in its hands. Nothing that was planned happens after that.
    pub locked: Vec<At>,
    pub calls: Vec<Call>,
    /// The names of all threads that made a call.
    pub threads: Vec<String>,
    /// How often the thread for macOS has asked for the time.
    pub asked: usize,
    hits: HashMap<At, usize>,
    plans: Vec<(At, usize, Plan)>,
}

impl World {
    pub fn look(&mut self, wanted: ElementId) -> &mut Look {
        let found = self.looks.iter_mut().find(|(id, _)| *id == wanted);
        &mut found.expect("no such element").1
    }

    pub fn field(&mut self, wanted: ElementId) -> &mut Field {
        match &mut self.look(wanted).content {
            Content::Field(field) => field,
            _ => panic!("not a field"),
        }
    }

    pub fn body(&mut self, wanted: ElementId) -> &mut Body {
        match &mut self.look(wanted).content {
            Content::Body(body) => body,
            _ => panic!("not a body"),
        }
    }

    /// Element `wanted` shows these words from now on, or nobody can read them.
    pub fn show(&mut self, wanted: ElementId, words: Option<&str>) {
        self.words.retain(|(id, _)| *id != wanted);
        self.words.push((wanted, words.map(Text::new)));
    }

    /// Something that nothing goes into shows no words, and that was read. Of everything else a reading does
    /// not tell any, also not of a body that was not read as one.
    fn words_of(&self, wanted: ElementId, look: &Look) -> Option<Text> {
        if let Some((_, words)) = self.words.iter().find(|(id, _)| *id == wanted) {
            return words.clone();
        }
        let shows = look.content == Content::Other && look.role != Some(Role::TextBody);
        shows.then(|| Text::new(""))
    }

    /// Whether macOS protects what is typed, as the question about it alone tells it.
    fn protects(&self) -> Option<bool> {
        self.looks[0].1.secure_input
    }

    /// The same as a reading tells it: off only if it was off both times.
    fn protected(&self) -> Option<bool> {
        match self.around {
            None => self.protects(),
            Some([Some(false), Some(false)]) => Some(false),
            Some(times) if times.contains(&Some(true)) => Some(true),
            Some(_) => None,
        }
    }

    /// Gives window `n` one more text body: empty, plain, and at rest.
    pub fn add_body(&mut self, n: u32, what: u64, name: &str) {
        let field = self.field(id(n, FIELD)).clone();
        let mut look = self.look(id(n, FIELD)).clone();
        look.role = Some(Role::TextBody);
        look.name = Some(Text::new(name));
        look.place = Some(Rect {
            x: 5.0,
            y: what as f64 * 30.0,
            width: 100.0,
            height: 20.0,
        });
        look.content = Content::Body(Body {
            field,
            plain: Some(true),
            saves: Some(false),
            whole: Some(true),
            bodies: None,
        });
        self.looks.push((id(n, what), look));

        let bodies: Vec<&mut Body> = self
            .looks
            .iter_mut()
            .filter(|(id, _)| id.0 / 10 == u64::from(n))
            .filter_map(|(_, look)| match &mut look.content {
                Content::Body(body) => Some(body),
                _ => None,
            })
            .collect();
        let count = bodies.len();
        for body in bodies {
            body.bodies = Some(count);
        }
    }

    pub fn each(&mut self, change: impl Fn(&mut Look)) {
        self.looks.iter_mut().for_each(|(_, look)| change(look));
    }

    pub fn apply(&mut self, id: ElementId, input: &Input) {
        match (&mut self.look(id).content, input) {
            (Content::Switch { on }, Input::Press { on: wanted }) => *on = Some(*wanted),
            (Content::Field(field), Input::Fill { text })
            | (Content::Body(Body { field, .. }), Input::FillBody { text }) => {
                let count = units(text.as_data());
                field.text = Some(text.clone());
                field.count = Some(count);
                field.selection = Some((count, 0));
            }
            _ => panic!("this input does not fit this element"),
        }
    }

    /// Writes a start mark (`None`) or an end into the record. A start needs that no mark is open, and an end
    /// needs an open one.
    fn mark(&mut self, line: Option<Mark>) {
        let open = self.marks.last() == Some(&None);
        self.unsure |= open == line.is_none();
        if self.unsure {
            return;
        }
        if open {
            self.marks.pop();
        }
        self.marks.push(line);
    }

    fn sure(&mut self) -> Result<(), NotSure> {
        if self.unsure {
            self.failed += 1;
            Err(NotSure)
        } else {
            Ok(())
        }
    }

    fn fitting(&self, wanted: &WindowRef) -> Vec<WindowRef> {
        let fits = |w: &&WindowRef| (w.pid, w.window_id) == (wanted.pid, wanted.window_id);
        self.windows.iter().filter(fits).cloned().collect()
    }
}

/// The input does what it should, at once.
pub fn works(world: &mut World, id: ElementId, input: &Input) {
    world.apply(id, input);
}

/// macOS says that it worked, and nothing happens.
pub fn nothing(_: &mut World, _: ElementId, _: &Input) {}

/// Breaks the thread that runs this as a panic does, but without a word. What the output of a test says is only
/// what went wrong in the test itself.
pub fn break_on_purpose<T>() -> T {
    resume_unwind(Box::new("on purpose"))
}

pub struct Fake {
    world: Mutex<World>,
    beater: Mutex<Option<Sender<Beat>>>,
    /// The test is over.
    gone: AtomicBool,
}

/// For the thread that plays the one that receives the stop.
enum Order {
    Beat,
    /// A sign of life from another thread.
    BeatElsewhere,
    StopAll,
    Quit,
}

impl Fake {
    pub fn new() -> Self {
        let mut world = World {
            now: Some(1_000_000),
            sleeps: Some(0),
            trusted: Some(true),
            owners: Vec::new(),
            windows: Vec::new(),
            looks: Vec::new(),
            words: Vec::new(),
            around: None,
            truncated: false,
            error: None,
            effect: works,
            refusal: None,
            due: None,
            touched_at: None,
            composed_at: None,
            touched: Ok,
            composed: Ok,
            silent: false,
            marks: Vec::new(),
            unsure: false,
            failed: 0,
            locked: Vec::new(),
            calls: Vec::new(),
            threads: Vec::new(),
            asked: 0,
            hits: HashMap::new(),
            plans: Vec::new(),
        };
        for n in 1..=5 {
            let owner = Owner {
                pid: 100 + n as i32,
                started: 7,
                bundle_id: TEXT_EDIT.0.into(),
                program: TEXT_EDIT.1.into(),
                ours: false,
            };
            world.windows.push(WindowRef {
                pid: owner.pid,
                started: owner.started,
                bundle_id: owner.bundle_id.clone(),
                window_id: n,
                generation: 1,
            });
            let switch = Content::Switch { on: Some(false) };
            let field = Content::Field(Field {
                secret: Some(false),
                settable: Some(true),
                composing: Some(false),
                reacts: Some(false),
                text: Some(Text::new("")),
                count: Some(0),
                selection: Some((0, 0)),
            });
            for (what, role, name, content) in [
                (SWITCH, Role::CheckBox, "Sync", switch.clone()),
                (FIELD, Role::TextField, "Title", field),
                (RADIO, Role::RadioButton, "Weekly", switch),
            ] {
                let look = Look {
                    windows: Vec::new(),
                    element_pid: Some(owner.pid),
                    frame: Some(Rect {
                        x: 10.0,
                        y: 20.0,
                        width: 300.0,
                        height: 200.0,
                    }),
                    front: Some(true),
                    covered: Some(false),
                    role: Some(role),
                    name: Some(Text::new(name)),
                    place: Some(Rect {
                        x: 5.0,
                        y: what as f64 * 30.0,
                        width: 100.0,
                        height: 20.0,
                    }),
                    enabled: Some(true),
                    content,
                    secure_input: Some(false),
                    locked: Some(false),
                    user: User {
                        last: Some(900_000),
                        events: Some(40),
                        held: Some(false),
                    },
                };
                world.looks.push((id(n, what), look));
            }
            world.owners.push(owner);
        }
        Self {
            world: Mutex::new(world),
            beater: Mutex::new(None),
            gone: AtomicBool::new(false),
        }
    }

    pub fn world(&self) -> MutexGuard<'_, World> {
        self.world.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn window(&self, n: u32) -> WindowRef {
        let world = self.world();
        let found = world.windows.iter().find(|w| w.window_id == n);
        found.expect("no such window").clone()
    }

    /// Runs `plan` when `at` is reached for the `nth` time from now on.
    pub fn at(&self, at: At, nth: usize, plan: impl FnOnce() + Send + 'static) {
        let mut world = self.world();
        let hits = world.hits.get(&at).copied().unwrap_or(0) + nth;
        world.plans.push((at, hits, Box::new(plan)));
    }

    /// Holds the thread at this point until the test opens it.
    ///
    /// What the test sees in the meantime is judged only after [`Held::open`]. If the time ran out before that,
    /// nobody knows what it saw.
    pub fn gate(&self, at: At, nth: usize) -> Held {
        self.gate_for(HANGS, at, nth)
    }

    /// As [`Fake::gate`], but the thread is held no longer than `limit`.
    fn gate_for(&self, limit: Duration, at: At, nth: usize) -> Held {
        let (tell, reached) = channel();
        let (open, wait) = channel::<()>();
        let opened = Arc::new(OnceLock::new());
        let first = opened.clone();
        self.at(at, nth, move || {
            let _ = tell.send(());
            if wait.recv_timeout(limit) == Err(RecvTimeoutError::Timeout) {
                // Only noted: the code under test would take a panic in here for a broken thread.
                let _ = first.set(false);
            }
        });
        Held {
            reached,
            open,
            opened,
        }
    }

    pub fn hits(&self, at: At) -> usize {
        self.world().hits.get(&at).copied().unwrap_or(0)
    }

    fn reach(&self, at: At) {
        let plan = {
            let mut world = self.world();
            // A plan may need the very lock that this thread holds. So nothing runs any more, and whoever waits
            // for one of them hears at once that it is gone.
            if locks::held() > 0 {
                world.locked.push(at);
                let gone = take(&mut world.plans);
                drop(world);
                drop(gone);
                return;
            }
            let hits = world.hits.entry(at).or_insert(0);
            *hits += 1;
            let hits = *hits;
            let due = world.plans.iter().position(|p| (p.0, p.1) == (at, hits));
            due.map(|due| world.plans.remove(due).2)
        };
        if let Some(plan) = plan {
            plan();
        }
    }

    fn call(&self, call: Call, at: At) {
        let name = thread::current().name().unwrap_or("?").to_string();
        {
            let mut world = self.world();
            world.calls.push(call);
            if !world.threads.contains(&name) {
                world.threads.push(name);
            }
        }
        self.reach(at);
    }

    /// Time passes, and the place that receives the stop is not heard.
    pub fn jump(&self, ms: u64) {
        let mut world = self.world();
        world.now = world.now.map(|now| now + ms);
    }

    /// Time passes as it does when all is well.
    pub fn later(&self, ms: u64) {
        let mut left = ms;
        while left > 0 {
            let step = left.min(400);
            self.jump(step);
            let silent = self.world().silent;
            if !silent {
                self.beat();
            }
            left -= step;
        }
    }

    /// The person at the Mac presses something.
    pub fn touch(&self) {
        let mut world = self.world();
        let now = world.now;
        world.touched_at = now;
        world.each(|look| {
            look.user.last = now;
            look.user.events = look.user.events.map(|events| events + 1);
        });
    }

    pub fn beat(&self) {
        self.order(Order::Beat);
    }

    pub fn beat_elsewhere(&self) {
        self.order(Order::BeatElsewhere);
    }

    /// In the thread that receives the stop. It is over when this returns.
    pub fn stop_all(&self) {
        self.order(Order::StopAll);
    }

    fn order(&self, order: Order) {
        let beater = self
            .beater
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let (done, wait) = channel();
        let beater = beater.expect("nobody receives the stop");
        // Either the test is over and something that it had planned still runs in another thread, or it has failed
        // already. Then this has nothing to add.
        let nothing_to_add = thread::panicking() || !matches!(order, Order::Quit);
        let sent = beater.send((order, done)).is_ok();
        let answer = wait.recv_timeout(HANGS);
        let gone = self.gone.load(Ordering::SeqCst) && nothing_to_add;
        if gone && answer == Err(RecvTimeoutError::Disconnected) {
            return;
        }
        assert!(sent, "nobody receives the stop");
        answer.expect("the place that receives the stop hangs");
    }
}

/// What came first.
#[derive(Debug, PartialEq)]
enum First {
    /// The job came to the point where the test holds it.
    Here,
    /// The job had its answer and had not been there.
    Answer,
    /// Somebody got there with a lock.
    Gone,
}

pub struct Held {
    reached: Receiver<()>,
    open: Sender<()>,
    /// Whether the test opened it before its time was over. Whoever comes first writes it.
    opened: Arc<OnceLock<bool>>,
}

impl Held {
    /// Waits for `job`, which has to come here before it has its answer. If it has the answer and never came, the
    /// test says which of the two was first instead of waiting until its time is over.
    #[track_caller]
    pub fn wait_for<T>(&self, job: &Later<T>) {
        self.wait_unless(|| job.is_over());
    }

    /// The same for whatever has to come here before `over`.
    #[track_caller]
    pub fn wait_unless(&self, over: impl Fn() -> bool) {
        let first = (0..HANGS.as_millis() / POLL.as_millis()).find_map(|_| {
            // Asked before the look at this point: whoever comes here does so before the answer.
            let over = over();
            match self.reached.recv_timeout(POLL) {
                Ok(()) => Some(First::Here),
                Err(RecvTimeoutError::Disconnected) => Some(First::Gone),
                Err(RecvTimeoutError::Timeout) => over.then_some(First::Answer),
            }
        });
        // Neither of them: that says nothing about the code under test.
        assert_eq!(first.expect("never got there"), First::Here);
    }

    /// The same while `held` holds whoever waits for the answer. That thread must not be needed for getting here:
    /// if this point is only reached after it was let go, the test says so.
    #[track_caller]
    pub fn wait_beside(&self, held: &Held, over: impl Fn() -> bool) {
        let alone = soon(|| self.reached.try_recv().is_ok());
        if !alone {
            let _ = held.open.send(());
            self.wait_unless(over);
        }
        assert!(alone);
    }

    /// Lets the thread go on. Fails if it did so by itself before: what the test saw is worth nothing then.
    #[track_caller]
    pub fn open(self) {
        assert!(
            self.in_time(),
            "the stop point ran out of time before the test opened it"
        );
    }

    /// Lets the thread go on, and tells whether it was held until now. One place decides who was first. Sending
    /// alone says nothing: it succeeds as long as the other side is there, also when its time is over.
    fn in_time(self) -> bool {
        let opened = *self.opened.get_or_init(|| true);
        let _ = self.open.send(());
        opened
    }
}

/// It keeps the promises that [`Os`] asks for, however a test breaks the Mac.
pub struct FakeOs(pub Arc<Fake>);

impl Os for FakeOs {
    fn trusted(&mut self) -> Option<bool> {
        self.0.call(Call::Trusted, At::Trusted);
        let world = self.0.world();
        world.trusted
    }

    fn identify(&mut self, pid: i32) -> Option<Owner> {
        self.0.call(Call::Identify(pid), At::Identify);
        let world = self.0.world();
        world.owners.iter().find(|owner| owner.pid == pid).cloned()
    }

    fn read(&mut self, window: &WindowRef) -> Result<Reading, OsError> {
        self.0.call(Call::Read(window.window_id), At::Read);
        let world = self.0.world();
        if let Some(error) = world.error {
            return Err(error);
        }
        let here = world
            .looks
            .iter()
            .filter(|(id, _)| id.0 / 10 == u64::from(window.window_id));
        let mut truncated = world.truncated;
        let mut elements = Vec::new();
        for (id, look) in here {
            // A role or a name that nobody could read has no place in the list, and the list says so.
            let (Some(role), Some(name)) = (look.role, look.name.clone()) else {
                truncated = true;
                continue;
            };
            elements.push(Found {
                element: Element {
                    id: *id,
                    role,
                    name,
                    content: look.content.clone(),
                    enabled: look.enabled,
                    cut: false,
                },
                words: world.words_of(*id, look),
            });
        }
        Ok(Reading {
            windows: world.fitting(window),
            secure_input: world.protected(),
            elements,
            truncated,
        })
    }

    fn look(&mut self, window: &WindowRef, element: ElementId) -> Result<Look, OsError> {
        self.0.call(Call::Look(element), At::Look);
        let mut world = self.0.world();
        if let Some(error) = world.error {
            return Err(error);
        }
        if world
            .due
            .as_ref()
            .is_some_and(|due| world.now >= Some(due.0))
        {
            if let Some((_, id, input)) = world.due.take() {
                world.apply(id, &input);
            }
        }
        let windows = world.fitting(window);
        Ok(Look {
            windows,
            ..world.look(element).clone()
        })
    }

    fn secure_input(&mut self) -> Option<bool> {
        self.0.call(Call::SecureInput, At::SecureInput);
        let world = self.0.world();
        world.protects()
    }

    fn touched(&mut self, since: u64) -> Result<Heard, OsError> {
        self.0.call(Call::Touched(since), At::Touched);
        let world = self.0.world();
        (world.touched)(Heard {
            from: since,
            until: world.now.unwrap_or(0),
            happened: Some(world.touched_at > Some(since)),
        })
    }

    fn composed(&mut self, element: ElementId, since: u64) -> Result<Heard, OsError> {
        self.0.call(Call::Composed(element, since), At::Composed);
        let world = self.0.world();
        (world.composed)(Heard {
            from: since,
            until: world.now.unwrap_or(0),
            happened: Some(world.composed_at >= Some(since)),
        })
    }

    fn send(&mut self, element: ElementId, input: &Input) -> Result<(), OsError> {
        self.0.call(Call::Send(element, input.clone()), At::Send);
        let refusal = {
            let mut world = self.0.world();
            let effect = world.effect;
            effect(&mut world, element, input);
            world.refusal
        };
        self.0.reach(At::Sent);
        refusal.map_or(Ok(()), Err)
    }
}

/// The record of the one input, in memory instead of on a disk. It follows the rules that [`Gate`] sets for its
/// maker. A test makes it fail with [`World::unsure`]: before a line nothing is written, and after a line the
/// line is there and the answer is `NotSure` all the same.
///
/// Rule 7 is about files. There are none in here, so no test shows it. Rules 8 and 9 are about the start of the
/// app: `opening.rs` has a fake for that.
pub struct FakeGate(pub Arc<Fake>);

impl Gate for FakeGate {
    fn still_ours(&mut self) -> Result<(), NotSure> {
        self.0.call(Call::Ours, At::Ours);
        self.0.world().sure()
    }

    fn begin(&mut self) -> Result<(), NotSure> {
        self.0.call(Call::Begin, At::Begin);
        self.0.world().mark(None);
        self.0.reach(At::Begun);
        self.0.world().sure()
    }

    fn end(&mut self, mark: Mark) -> Result<(), NotSure> {
        self.0.call(Call::End(mark), At::End);
        self.0.world().mark(Some(mark));
        self.0.reach(At::Ended);
        self.0.world().sure()
    }
}

impl Host for Fake {
    fn now(&self) -> Option<u64> {
        let mut world = self.world();
        if thread::current().name() == Some("os-control") {
            world.asked += 1;
        }
        world.now
    }

    fn sleeps(&self) -> Option<u64> {
        self.world().sleeps
    }

    fn pause(&self, ms: u64) {
        self.later(ms);
    }
}

/// Whether this becomes true while the other threads go on.
pub fn soon(done: impl Fn() -> bool) -> bool {
    (0..1_000).any(|_| {
        let done = done();
        if !done {
            thread::sleep(Duration::from_millis(5));
        }
        done
    })
}

/// What a step of a test brings that has to work. If it does not, the test compares the reason.
#[track_caller]
pub fn good<T, E: Debug + PartialEq>(answer: Result<T, E>, what: &str) -> T {
    let (value, error) = match answer {
        Ok(value) => (Some(value), None),
        Err(error) => (None, Some(error)),
    };
    assert_eq!(error, None, "{what}");
    value.expect("neither a value nor an error")
}

/// Somebody asks for the time, and right after that the clock changes. So one that goes back is behind this answer
/// alone, and not behind anything that was measured before.
pub fn asked_before(fake: &Fake, control: &Control, change: fn(&mut World)) {
    fake.jump(1);
    assert_eq!(control.stop_state(), StopState::Running);
    change(&mut fake.world());
}

/// Something that runs in a thread of its own.
pub struct Later<T> {
    wait: Receiver<T>,
    /// The answer, if somebody has looked for it already.
    here: RefCell<Option<T>>,
}

impl<T> Later<T> {
    pub fn get(self) -> T {
        let answer = self.here.into_inner();
        answer.unwrap_or_else(|| self.wait.recv_timeout(HANGS).expect("nothing came back"))
    }

    /// Whether the answer is there. It stays there.
    pub fn is_over(&self) -> bool {
        let mut here = self.here.borrow_mut();
        if here.is_none() {
            *here = self.wait.try_recv().ok();
        }
        here.is_some()
    }

    /// For an answer that must be there although a call is still held. If the test knows already that it is not
    /// `over`, nobody waits for it.
    pub fn early(self, over: bool) -> Early<T> {
        let there = over && soon(|| self.is_over());
        Early { there, job: self }
    }
}

/// See [`Later::early`].
pub struct Early<T> {
    there: bool,
    job: Later<T>,
}

impl<T> Early<T> {
    /// Whether it was there while the call was still held.
    pub fn there(&self) -> bool {
        self.there
    }

    /// To be asked for when the call was let go. `None` says that the answer came only after that. If it does not
    /// come then either, something hangs, and that says nothing about the order of the two.
    pub fn get(self) -> Option<T> {
        let answer = self.job.get();
        self.there.then_some(answer)
    }
}

/// What a test sees of a stop, also while a call is still held. It is judged after that.
pub struct Locked {
    requested: bool,
    reason: Option<Reason>,
    /// The inputs and all calls, before and after a new task was tried.
    before: (usize, usize),
    refused: Early<Result<TaskId, Reason>>,
    after: (usize, usize),
}

impl Locked {
    /// Everything has stopped, for this reason and for good: not even a new task gets anywhere.
    #[track_caller]
    pub fn assert(self, reason: Reason) {
        assert!(self.requested);
        assert_eq!(self.reason, Some(reason));
        assert!(self.refused.get().is_some_and(|added| added.is_err()));
        assert_eq!(self.after, self.before);
    }
}

pub fn start<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Later<T> {
    let (done, wait) = channel();
    thread::spawn(move || {
        let _ = done.send(work());
    });
    Later {
        wait,
        here: RefCell::new(None),
    }
}

/// A capture that exists only here.
pub struct FakeScreen {
    pub observable: AtomicBool,
    pub settled: AtomicBool,
    pub cancelled: AtomicUsize,
    /// Runs once, when somebody asks whether the capture is over.
    pub asked: Mutex<Option<Plan>>,
}

impl Screen for FakeScreen {
    fn is_observable(&self) -> bool {
        self.observable.load(Ordering::SeqCst)
    }

    fn is_settled(&self) -> bool {
        let plan = self.asked.lock().unwrap().take();
        if let Some(plan) = plan {
            plan();
        }
        self.settled.load(Ordering::SeqCst)
    }

    fn cancel(&self) {
        self.cancelled.fetch_add(1, Ordering::SeqCst);
    }
}

pub fn screen() -> Arc<FakeScreen> {
    Arc::new(FakeScreen {
        observable: AtomicBool::new(true),
        settled: AtomicBool::new(false),
        cancelled: AtomicUsize::new(0),
        asked: Mutex::new(None),
    })
}

/// A [`Control`] on top of the fake.
pub struct Rig {
    pub control: Arc<Control>,
    pub fake: Arc<Fake>,
    pub stop: Arc<Stop>,
    reports: Mutex<Receiver<Report>>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.fake.gone.store(true, Ordering::SeqCst);
        self.fake.order(Order::Quit);
    }
}

impl Rig {
    pub fn new() -> Self {
        let rig = Self::unheard();
        rig.fake.beat();
        rig
    }

    /// The place that receives the stop was not heard yet.
    pub fn unheard() -> Self {
        let fake = Arc::new(Fake::new());
        let stop = Arc::new(Stop::default());
        let (os, gate) = (FakeOs(fake.clone()), FakeGate(fake.clone()));
        let started = Control::start(stop.clone(), fake.clone(), gate, move || os);
        Self::around(started.expect("no thread"), fake, stop)
    }

    /// The same for a [`Control`] that was started in another way.
    pub fn around(
        (control, place, reports): (Control, StopPlace, Receiver<Report>),
        fake: Arc<Fake>,
        stop: Arc<Stop>,
    ) -> Self {
        let here = fake.clone();
        control.hold(Box::new(move |point| {
            here.reach(match point {
                Point::AfterSlot => At::Slot,
                Point::AfterChecks => At::Checked,
                Point::BeforeDispatch => At::Dispatch,
                Point::BeforeResult => At::Result,
                Point::BeforeLooking => At::Waits,
                Point::AfterLooking => At::Asks,
                Point::BeforeAnswer => At::Answers,
            });
        }));
        let (beater, orders) = channel::<Beat>();
        thread::spawn(move || {
            for (order, done) in orders {
                match order {
                    Order::Beat => place.beat(),
                    Order::BeatElsewhere => thread::scope(|scope| {
                        scope.spawn(|| place.beat());
                    }),
                    Order::StopAll => place.stop_all(),
                    Order::Quit => {}
                }
                let _ = done.send(());
                if matches!(order, Order::Quit) {
                    break;
                }
            }
        });
        *fake.beater.lock().unwrap() = Some(beater);
        Self {
            control: Arc::new(control),
            fake,
            stop,
            reports: Mutex::new(reports),
        }
    }

    /// Changes the Mac.
    pub fn set<T>(&self, change: impl FnOnce(&mut World) -> T) -> T {
        change(&mut self.fake.world())
    }

    /// Changes the Mac when `at` is reached for the `nth` time from now on.
    pub fn set_at(&self, at: At, nth: usize, change: impl FnOnce(&mut World) + Send + 'static) {
        let fake = self.fake.clone();
        self.fake.at(at, nth, move || change(&mut fake.world()));
    }

    /// Makes window `n` belong to another app.
    pub fn as_app(&self, n: u32, bundle_id: &str, program: &str, ours: bool) {
        self.set(|world| {
            let at = n as usize - 1;
            world.windows[at].bundle_id = bundle_id.into();
            let owner = &mut world.owners[at];
            (owner.bundle_id, owner.program, owner.ours) = (bundle_id.into(), program.into(), ours);
        });
    }

    /// In a thread of its own.
    pub fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Control) -> T + Send + 'static,
    ) -> Later<T> {
        let control = self.control.clone();
        start(move || work(&control))
    }

    pub fn adding(&self, windows: &[u32], uses_screen: bool) -> Later<Result<TaskId, Reason>> {
        let windows = windows.iter().map(|n| self.fake.window(*n)).collect();
        self.run(move |control| {
            let added = control.add(windows, uses_screen);
            added.map_err(|refused| refused.reason)
        })
    }

    pub fn add(&self, windows: &[u32], uses_screen: bool) -> Result<TaskId, Reason> {
        self.adding(windows, uses_screen).get()
    }

    #[track_caller]
    pub fn task(&self, windows: &[u32]) -> TaskId {
        good(self.add(windows, false), "not accepted")
    }

    pub fn observing(&self, task: TaskId, n: u32) -> Later<Result<Observation, Reason>> {
        let window = self.fake.window(n);
        self.run(move |control| control.observe(task, &window))
    }

    pub fn observe(&self, task: TaskId, n: u32) -> Result<Observation, Reason> {
        self.observing(task, n).get()
    }

    /// Reads the window and picks an element from what was read.
    #[track_caller]
    pub fn step(&self, task: TaskId, n: u32, what: u64, action: Action) -> Step {
        let seen = good(self.observe(task, n), "not read");
        Step {
            task,
            observation: seen.number,
            element: id(n, what),
            action,
        }
    }

    pub fn asking(&self, task: TaskId, observation: u64) -> Later<bool> {
        self.run(move |control| control.may_send(task, observation))
    }

    /// Whether this observation may leave the Mac.
    pub fn may_send(&self, task: TaskId, observation: u64) -> bool {
        self.asking(task, observation).get()
    }

    pub fn proposing(&self, step: &Step) -> Later<Result<Proposal, Reason>> {
        let step = step.clone();
        self.run(move |control| control.propose(&step))
    }

    pub fn propose(&self, step: &Step) -> Result<Proposal, Reason> {
        self.proposing(step).get()
    }

    /// Shows an approval for each of these steps, and the person at the Mac allows all of them with one press.
    /// They belong to different tasks: a task has one proposal at most.
    #[track_caller]
    pub fn agree(&self, steps: &[&Step]) -> Vec<ApprovalId> {
        let ids: Vec<ProposalId> = steps
            .iter()
            .map(|step| good(self.propose(step), "not proposed").id)
            .collect();
        for id in &ids {
            good(self.control.displayed(*id), "not shown");
        }
        self.fake.touch();
        let now = self.now();
        let approve = |id| good(self.control.approve(id, WHOLE, now), "not approved");
        ids.into_iter().map(approve).collect()
    }

    pub fn now(&self) -> u64 {
        self.set(|world| world.now).expect("no time")
    }

    /// Shows an approval for this step.
    #[track_caller]
    pub fn shown(&self, step: &Step) -> ProposalId {
        let id = good(self.propose(step), "not proposed").id;
        good(self.control.displayed(id), "not shown");
        id
    }

    /// The person at the Mac takes a moment and lets go of the button. This happens until their answer arrives.
    #[track_caller]
    pub fn answered(&self, step: &Step, meanwhile: impl FnOnce(&Fake)) -> ApprovalId {
        let id = self.shown(step);
        self.fake.later(200);
        self.fake.touch();
        let released = self.now();
        meanwhile(&self.fake);
        let approved = self.control.approve(id, WHOLE, released);
        good(approved, "not approved")
    }

    /// Everything up to the input, and the person at the Mac was quiet for long enough.
    #[track_caller]
    pub fn approved(&self, task: TaskId, n: u32, what: u64, action: Action) -> (Step, ApprovalId) {
        let step = self.step(task, n, what, action);
        let approval = self.agree(&[&step]).remove(0);
        self.fake.later(IDLE + 1);
        (step, approval)
    }

    pub fn performing(&self, step: &Step, approval: ApprovalId) -> Later<Outcome> {
        let step = step.clone();
        self.run(move |control| control.perform(&step, approval))
    }

    pub fn perform(&self, step: &Step, approval: ApprovalId) -> Outcome {
        self.performing(step, approval).get()
    }

    /// Gets this step approved and hands it over while the person at the Mac is not quiet yet. So it waits in
    /// the line and goes as soon as time passes ([`Fake::later`]), and its task may ask for the next approval.
    /// All of this is one moment of the clock, so no press comes after the approval of another step.
    ///
    /// That it waits is the only thing that is told then, without a reason. Whatever went out before belongs to
    /// the same task.
    #[track_caller]
    pub fn handed(&self, step: &Step) -> Later<Outcome> {
        let approval = self.agree(&[step]).remove(0);
        self.reports();
        let sent = self.sent() as u32;
        let waiting = self.performing(step, approval);
        let told: Vec<_> = self
            .until_or(step.task, Phase::WaitingTurn, || waiting.is_over())
            .into_iter()
            .map(|r| (r.task, r.phase, r.reason, r.sent, r.ended))
            .collect();
        assert_eq!(told, [(step.task, Phase::WaitingTurn, None, sent, false)]);
        waiting
    }

    /// One whole input into the switch of window `n`.
    #[track_caller]
    pub fn press(&self, task: TaskId, n: u32) -> Outcome {
        let (step, approval) = self.approved(task, n, SWITCH, ON);
        self.perform(&step, approval)
    }

    pub fn capture(
        &self,
        task: TaskId,
        n: u32,
        purpose: Purpose,
    ) -> Result<Arc<FakeScreen>, Reason> {
        let screen = screen();
        let started: Arc<dyn Screen> = screen.clone();
        let window = self.fake.window(n);
        self.control
            .watch(task, &window, purpose, move || started)
            .map(|()| screen)
    }

    pub fn watch(&self, task: TaskId, n: u32) -> Result<Arc<FakeScreen>, Reason> {
        self.capture(task, n, Purpose::Inputs)
    }

    pub fn picture(&self, task: TaskId, n: u32) -> Result<Arc<FakeScreen>, Reason> {
        self.capture(task, n, Purpose::Picture)
    }

    /// Inputs that reached the fake.
    pub fn sent(&self) -> usize {
        self.set(|world| {
            world
                .calls
                .iter()
                .filter(|call| matches!(call, Call::Send(..)))
                .count()
        })
    }

    /// Calls of any kind that reached the fake.
    pub fn calls(&self) -> usize {
        self.set(|world| world.calls.len())
    }

    /// How often the place for an input was taken.
    pub fn slots(&self) -> usize {
        self.fake.hits(At::Slot)
    }

    /// Everything that was reported since the last time.
    pub fn reports(&self) -> Vec<Report> {
        self.reports.lock().unwrap().try_iter().collect()
    }

    /// The last thing that was reported about this task since the last time.
    pub fn last(&self, task: TaskId) -> Report {
        let mut mine = self
            .reports()
            .into_iter()
            .filter(|report| report.task == task);
        mine.next_back().expect("nothing was reported")
    }

    /// Waits for the next report of this kind. It returns this one and everything that was told before it.
    pub fn until(&self, task: TaskId, phase: Phase) -> Vec<Report> {
        self.until_or(task, phase, || false)
    }

    /// As [`Rig::until`], but whatever was told is also returned as soon as nothing more can come, because it is
    /// `over`. The test compares it.
    pub fn until_or(&self, task: TaskId, phase: Phase, over: impl Fn() -> bool) -> Vec<Report> {
        let reports = self.reports.lock().unwrap();
        let mut seen = Vec::new();
        for _ in 0..HANGS.as_millis() / POLL.as_millis() {
            let over = over();
            match reports.recv_timeout(POLL) {
                Ok(report) => {
                    seen.push(report);
                    if (report.task, report.phase) == (task, phase) {
                        return seen;
                    }
                }
                Err(_) if over => return seen,
                Err(_) => {}
            }
        }
        panic!("never reported");
    }

    /// Waits until the thread for macOS is done with the job that it was busy with.
    #[track_caller]
    pub fn free(&self) {
        assert!(
            soon(|| self.control.is_free()),
            "the thread for macOS hangs"
        );
    }

    /// Waits until the thread for macOS has looked at the line again and found nothing to do at this time.
    #[track_caller]
    pub fn looked(&self) {
        let asked = self.set(|world| world.asked);
        assert!(
            soon(|| self.set(|world| world.asked) > asked + 1),
            "nobody looks at the line"
        );
    }

    /// Waits until the thread for macOS has nothing to do any more, so that it ends no task by itself. After its
    /// last job it asks for the time twice before it ends what is over, and then once each time it looks at the
    /// line. Nothing changes when a task that is over is cancelled again, but it wakes that thread.
    #[track_caller]
    pub fn rests(&self) {
        let over = self.task(&[5]);
        self.control.cancel(over);
        let asked = self.set(|world| world.asked);
        let looks = || {
            self.control.cancel(over);
            self.set(|world| world.asked) > asked + 2
        };
        assert!(soon(looks), "the thread for macOS is not done");
    }

    /// Whether the stop is complete, as soon as the thread for macOS is done.
    pub fn completes(&self) -> bool {
        soon(|| self.control.stop_state() == StopState::Complete)
    }

    /// Whether the stop stays incomplete, also after hours.
    pub fn never_completes(&self) -> bool {
        (0..10).all(|_| {
            self.fake.jump(3_600_000);
            thread::sleep(Duration::from_millis(5));
            self.control.stop_state() == StopState::Unconfirmed
        })
    }

    /// Everything that the test has planned did happen, and no thread held one of our locks at such a place.
    /// Without this a test that expects the usual result passes although nothing was tried.
    #[track_caller]
    pub fn assert_all_happened(&self) {
        let (left, locked) = self.set(|world| {
            let left: Vec<At> = world.plans.iter().map(|plan| plan.0).collect();
            (left, world.locked.clone())
        });
        assert_eq!((left, locked), (vec![], vec![]));
    }

    /// Looks at the stop and tries a new task. For `over` see [`Later::early`].
    pub fn locked(&self, over: bool) -> Locked {
        Locked {
            requested: self.stop.is_requested(),
            reason: self.control.stop_reason(),
            before: (self.sent(), self.calls()),
            refused: self.adding(&[5], false).early(over),
            after: (self.sent(), self.calls()),
        }
    }

    #[track_caller]
    pub fn assert_locked(&self, reason: Reason) {
        self.locked(true).assert(reason);
    }

    /// Only one task ended: another one still gets its input through.
    #[track_caller]
    pub fn assert_goes_on(&self) {
        assert!(!self.stop.is_requested());
        assert_eq!(self.control.stop_state(), StopState::Running);
        let sent = self.sent();
        let other = self.task(&[5]);
        assert_eq!(self.press(other, 5), Outcome::Confirmed);
        assert_eq!(self.sent(), sent + 1);
    }
}

/// Nobody opened it, and the thread went on all the same. The test has to say so instead of judging anything.
#[test]
fn a_stop_point_that_nobody_opened_in_time_proves_nothing() {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    let gate = rig.fake.gate_for(Duration::ZERO, At::Read, 1);
    assert!(rig.observe(task, 1).is_ok());
    let opened = catch_unwind(AssertUnwindSafe(|| gate.open())).err();
    let text = opened.and_then(|text| text.downcast::<&str>().ok());
    assert!(text.is_some_and(|text| text.contains("ran out of time")));
}

/// The other side is still there in both cases, so sending succeeds in both.
#[test]
fn one_place_decides_whether_a_stop_point_was_opened_in_time() {
    for time_over in [false, true] {
        let (_tell, reached) = channel();
        let (open, wait) = channel();
        let opened = Arc::new(OnceLock::new());
        let held = Held {
            reached,
            open,
            opened: opened.clone(),
        };
        if time_over {
            assert_eq!(opened.set(false), Ok(()));
        }
        assert_eq!(held.in_time(), !time_over);
        assert_eq!(wait.try_recv(), Ok(()));
        // Whoever comes second changes nothing.
        assert!(opened.set(time_over).is_err());
        assert_eq!(opened.get(), Some(&!time_over));
    }
}
