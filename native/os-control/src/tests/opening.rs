//! The start of the app: whether an earlier run is over, what it has left, and only then a [`Gate`] and a
//! [`Control`]. The place and the record that all runs of one Mac share are only in memory here, so nothing of
//! this shows that a real file or a real process does the same.
//!
//! The engine cannot see whether whoever answers keeps the promises of [`EarlierRun`] and [`Place`]. The fake
//! keeps them. Each [`Slip`] breaks one of them, and the same question gets another answer then.
use super::fake::*;
use crate::*;
use std::cell::Cell;
use std::mem::take;
use std::sync::{Arc, Barrier, Mutex, PoisonError};

const OPEN: Line = Line::Whole(None);
const NOT_SENT: Line = Line::Whole(Some(Mark::NotSent));
const CONFIRMED: Line = Line::Whole(Some(Mark::Confirmed));

/// What a run got to: a shortcut, a reading of another app, an approval on the screen, an input.
type Got = [bool; 4];
const ALL: Got = [true; 4];
const NONE: Got = [false; 4];

/// One line of the record on the disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    /// A mark, with its end if it has one.
    Whole(Option<Mark>),
    /// It is cut off.
    Half,
    /// Nobody knows this format.
    Strange,
}

/// What happened when a run started, with the number of that run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Did {
    Asked(u32),
    Read(u32),
    Gate(u32),
    Shortcut(u32),
}

struct State {
    /// The run that has the one place.
    holder: Option<u32>,
    /// Whether anybody can tell who has it.
    known: bool,
    readable: bool,
    lines: Vec<Line>,
    did: Vec<Did>,
    /// The time for the answers is over.
    late: bool,
    /// What happens while somebody makes the answer of this step.
    during: Option<(Did, Happens)>,
    /// How often somebody made what talks to macOS.
    made: u32,
}

/// What changes at one moment.
type Happens = Arc<dyn Fn(&mut State) + Send + Sync>;

impl State {
    /// Takes the place if nobody has it, in one step. `None` if nobody can tell.
    fn take(&mut self, n: u32) -> Option<bool> {
        if !self.known {
            return None;
        }
        Some(*self.holder.get_or_insert(n) == n)
    }

    /// Somebody begins to make the answer of this step.
    fn does(&mut self, did: Did) {
        self.did.push(did);
        if let Some((_, change)) = self.during.clone().filter(|(step, _)| *step == did) {
            change(self);
        }
    }
}

/// What every run of the app shares.
#[derive(Clone)]
struct Mac(Arc<Mutex<State>>);

impl Mac {
    /// Nobody is here, and an earlier run has left one mark with its end.
    fn new() -> Self {
        Self(Arc::new(Mutex::new(State {
            holder: None,
            known: true,
            readable: true,
            lines: vec![CONFIRMED],
            did: Vec::new(),
            late: false,
            during: None,
            made: 0,
        })))
    }

    fn set<T>(&self, change: impl FnOnce(&mut State) -> T) -> T {
        change(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn during(&self, step: Did, change: impl Fn(&mut State) + Send + Sync + 'static) {
        let change: Happens = Arc::new(change);
        self.set(|mac| mac.during = Some((step, change)));
    }

    fn lines(&self) -> Vec<Line> {
        self.set(|mac| mac.lines.clone())
    }

    /// Everything that happened since the last time.
    fn did(&self) -> Vec<Did> {
        self.set(|mac| take(&mut mac.did))
    }

    fn look(&self, n: u32) -> Record<()> {
        self.set(|mac| {
            mac.does(Did::Read(n));
            let unclear = |line: &Line| matches!(line, Line::Half | Line::Strange);
            if !mac.readable || mac.lines.iter().any(unclear) {
                Record::Unclear
            } else if mac.lines.contains(&OPEN) {
                Record::Open
            } else {
                Record::Settled(())
            }
        })
    }

    /// The run is over, however that came. What it has written stays on the disk, and macOS frees its place.
    /// Its marks come into the record of all runs only now: before that nobody else may look anyway.
    fn over(&self, run: Run) {
        let marks = run.fake.world().marks.clone();
        let n = run.n;
        drop(run);
        self.set(|mac| {
            mac.lines.extend(marks.into_iter().map(Line::Whole));
            if mac.holder == Some(n) {
                mac.holder = None;
            }
        });
    }
}

/// How somebody breaks a promise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slip {
    /// Looks whether the place is free, and takes it after that.
    LooksFirst,
    /// Frees the place when it is dropped.
    LetsGo,
    /// Says that earlier runs are over when nobody can tell.
    Guesses,
    /// Asks again when the earlier run is over later.
    AsksAgain,
    /// Reads what earlier runs have left before it asks for the place.
    ReadsFirst,
    /// Takes an open mark away.
    Clears,
    /// Writes an end to an open mark: nothing was sent.
    Closes,
}

/// What happens on this Mac while somebody is between two steps that should have been one.
type Meanwhile = Arc<dyn Fn() + Send + Sync>;

struct Asker {
    mac: Mac,
    n: u32,
    fake: Arc<Fake>,
    slip: Option<Slip>,
    meanwhile: Meanwhile,
}

impl Asker {
    /// Keeps every promise.
    fn new(mac: &Mac, n: u32, fake: &Arc<Fake>) -> Self {
        Self {
            mac: mac.clone(),
            n,
            fake: fake.clone(),
            slip: None,
            meanwhile: Arc::new(|| {}),
        }
    }
}

impl EarlierRun for Asker {
    type Place = Here;

    fn ask(self, _: Once) -> Earlier<Here> {
        let (mac, n) = (&self.mac, self.n);
        let mut early = None;
        if self.slip == Some(Slip::ReadsFirst) {
            early = Some(mac.look(n));
            (self.meanwhile)();
        }
        let ask = || {
            mac.set(|mac| {
                mac.does(Did::Asked(n));
                mac.take(n)
            })
        };
        let took = match self.slip {
            Some(Slip::LooksFirst) => {
                let free = mac.set(|mac| mac.holder.is_none());
                (self.meanwhile)();
                if free {
                    mac.set(|mac| mac.holder = Some(n));
                }
                Some(free)
            }
            Some(Slip::Guesses) => Some(ask().unwrap_or(true)),
            Some(Slip::AsksAgain) if ask() != Some(true) => {
                (self.meanwhile)();
                ask()
            }
            Some(Slip::AsksAgain) => Some(true),
            _ => ask(),
        };
        match took {
            Some(true) => Earlier::Ended(Here {
                mac: self.mac,
                n,
                fake: self.fake,
                slip: self.slip,
                early,
            }),
            Some(false) => Earlier::Alive,
            None => Earlier::Unknown,
        }
    }
}

/// The place, for the run that has it.
struct Here {
    mac: Mac,
    n: u32,
    fake: Arc<Fake>,
    slip: Option<Slip>,
    /// What was read too early.
    early: Option<Record<()>>,
}

impl Place for Here {
    type Gate = FakeGate;

    fn read(mut self) -> Record<FakeGate> {
        let (mac, n) = (self.mac.clone(), self.n);
        match self.slip {
            Some(Slip::Clears) => mac.set(|mac| mac.lines.retain(|line| *line != OPEN)),
            Some(Slip::Closes) => mac.set(|mac| {
                for line in mac.lines.iter_mut().filter(|line| **line == OPEN) {
                    *line = NOT_SENT;
                }
            }),
            _ => {}
        }
        match self.early.take().unwrap_or_else(|| mac.look(n)) {
            Record::Settled(()) => {
                mac.set(|mac| mac.did.push(Did::Gate(n)));
                Record::Settled(FakeGate(self.fake.clone()))
            }
            Record::Open => Record::Open,
            Record::Unclear => Record::Unclear,
        }
    }
}

impl Drop for Here {
    fn drop(&mut self) {
        if self.slip == Some(Slip::LetsGo) {
            self.mac.set(|mac| mac.holder = None);
        }
    }
}

/// One run of the app.
struct Run {
    n: u32,
    fake: Arc<Fake>,
    opened: Result<Rig, Closed>,
}

impl Run {
    fn closed(&self) -> Option<Closed> {
        self.opened.as_ref().err().copied()
    }

    #[track_caller]
    fn rig(&self) -> &Rig {
        self.opened.as_ref().expect("this run is closed")
    }

    /// Goes as far as it gets, with one whole input, and tells how far that was.
    fn gets(&self, did: &[Did]) -> Got {
        let mut shown = false;
        if let Ok(rig) = &self.opened {
            let task = rig.task(&[3]);
            let (step, approval) = rig.approved(task, 3, SWITCH, ON);
            shown = true;
            assert_eq!(rig.perform(&step, approval), Outcome::Confirmed);
        }
        let called = |wanted: fn(&Call) -> bool| self.fake.world().calls.iter().any(wanted);
        [
            did.contains(&Did::Shortcut(self.n)),
            called(|call| matches!(call, Call::Read(_))),
            shown,
            called(|call| matches!(call, Call::Send(..))),
        ]
    }
}

/// The app starts, as run `n`, with a stop that somebody else has as well. Its answer number `late` comes too
/// late, and so does every one after the time is over.
///
/// All tests are one process, and [`Control::open`] asks once in a process. So each run brings its own
/// question here, and [`one_run_asks_once`] is the only test that goes through the real one.
fn launch_on(
    mac: &Mac,
    n: u32,
    slip: Option<Slip>,
    late: Option<u32>,
    meanwhile: Meanwhile,
    stop: Arc<Stop>,
) -> Run {
    let fake = Arc::new(Fake::new());
    let earlier = Asker {
        slip,
        meanwhile,
        ..Asker::new(mac, n, &fake)
    };
    let answers = Cell::new(0);
    let in_time = || {
        answers.set(answers.get() + 1);
        Some(answers.get()) != late && !mac.set(|mac| mac.late)
    };
    let (os, maker) = (FakeOs(fake.clone()), mac.clone());
    let make_os = move || {
        maker.set(|mac| mac.made += 1);
        os
    };
    let once = Once(());
    let opened = Control::open_with(once, earlier, in_time, stop.clone(), fake.clone(), make_os);
    let opened = opened.map(|started| {
        mac.set(|mac| mac.did.push(Did::Shortcut(n)));
        let rig = Rig::around(started, fake.clone(), stop);
        rig.fake.beat();
        rig
    });
    Run { n, fake, opened }
}

fn launch_with(
    mac: &Mac,
    n: u32,
    slip: Option<Slip>,
    late: Option<u32>,
    meanwhile: Meanwhile,
) -> Run {
    launch_on(mac, n, slip, late, meanwhile, Arc::default())
}

/// Run `n` starts, and somebody asks for the stop while the answer of this step is made. The rest of what
/// happens then comes before that.
fn launch_stopped(mac: &Mac, n: u32, step: Did, change: fn(&mut State)) -> Run {
    let stop = Arc::new(Stop::default());
    let asked = stop.clone();
    mac.during(step, move |mac| {
        change(mac);
        asked.request();
    });
    launch_on(mac, n, None, None, Arc::new(|| {}), stop)
}

fn launch_as(mac: &Mac, n: u32, slip: Option<Slip>) -> Run {
    launch_with(mac, n, slip, None, Arc::new(|| {}))
}

fn launch(mac: &Mac, n: u32) -> Run {
    launch_as(mac, n, None)
}

/// This run is over as soon as somebody calls this, and nothing happens after the first time.
fn ends(mac: &Mac, run: Run) -> Meanwhile {
    let (mac, run) = (mac.clone(), Mutex::new(Some(run)));
    Arc::new(move || {
        let run = run.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(run) = run {
            mac.over(run);
        }
    })
}

/// The run sends one input, and from `at` on its record is not sure of itself any more. So it stops for good.
/// Returns how many inputs went out.
#[track_caller]
fn breaks(run: &Run, at: At, before: bool) -> usize {
    let rig = run.rig();
    let task = rig.task(&[1]);
    let (step, approval) = rig.approved(task, 1, SWITCH, ON);
    if before {
        // Too late for the input. The mark is there already and gets its end.
        let fake = rig.fake.clone();
        rig.fake.at(At::Look, 1, move || fake.jump(BUDGET));
    }
    rig.set_at(at, 1, |world| world.unsure = true);
    let outcome = rig.perform(&step, approval);
    let sent = rig.sent();
    let refused = matches!(outcome, Outcome::NotSent(_));
    assert!(refused || outcome == Outcome::Unknown);
    assert_eq!(sent, usize::from(!refused));
    rig.assert_all_happened();
    rig.free();
    rig.assert_locked(Reason::MarkBroken);
    sent
}

/// G13. Only a run after the others gets to an input. Every other one stops at the step that is not certain,
/// and what it found stays as it is.
#[test]
fn every_step_comes_only_after_the_one_before_it() {
    const NOTHING: &[Did] = &[Did::Asked(2)];
    const LOOKED: &[Did] = &[Did::Asked(2), Did::Read(2)];
    const WHOLE_WAY: &[Did] = &[Did::Asked(2), Did::Read(2), Did::Gate(2), Did::Shortcut(2)];
    type Change = fn(&mut State);
    let cases: [(Change, Option<Closed>, &[Did]); 9] = [
        (|_| {}, None, WHOLE_WAY),
        (|mac| mac.lines.clear(), None, WHOLE_WAY),
        (|mac| mac.holder = Some(1), Some(Closed::Alive), NOTHING),
        (|mac| mac.known = false, Some(Closed::Unknown), NOTHING),
        (|mac| mac.lines.push(OPEN), Some(Closed::Open), LOOKED),
        // Also when there is a newer one with its end.
        (|mac| mac.lines.insert(0, OPEN), Some(Closed::Open), LOOKED),
        (
            |mac| mac.lines.push(Line::Half),
            Some(Closed::Unclear),
            LOOKED,
        ),
        (
            |mac| mac.lines.push(Line::Strange),
            Some(Closed::Unclear),
            LOOKED,
        ),
        (|mac| mac.readable = false, Some(Closed::Unclear), LOOKED),
    ];
    for (n, (change, closed, wanted)) in cases.into_iter().enumerate() {
        let mac = Mac::new();
        mac.set(change);
        let before = mac.lines();
        let run = launch(&mac, 2);
        let did = mac.did();
        assert_eq!((n, run.closed()), (n, closed));
        assert_eq!((n, did.as_slice()), (n, wanted));
        assert_eq!((n, run.gets(&did)), (n, [closed.is_none(); 4]));
        assert_eq!((n, mac.lines()), (n, before));
        let made = mac.set(|mac| mac.made);
        assert_eq!((n, made), (n, u32::from(closed.is_none())));
    }
}

/// Two runs start at the same time. Returns how many of them got to an input, and how many were told that the
/// other one is alive and got to nothing.
fn two_at_once(slip: Option<Slip>) -> (usize, usize) {
    let mac = Mac::new();
    let both = Arc::new(Barrier::new(2));
    let runs = [1, 2].map(|n| {
        let (mac, both) = (mac.clone(), both.clone());
        let looked = both.clone();
        start(move || {
            both.wait();
            let meanwhile = Arc::new(move || {
                looked.wait();
            });
            launch_with(&mac, n, slip, None, meanwhile)
        })
    });
    let runs = runs.map(Later::get);
    let did = mac.did();
    let got = runs.map(|run| (run.closed(), run.gets(&did)));
    let count = |wanted: (Option<Closed>, Got)| got.iter().filter(|got| **got == wanted).count();
    (count((None, ALL)), count((Some(Closed::Alive), NONE)))
}

/// OC-168. To look and to take is one step.
#[test]
fn two_runs_at_the_same_time_get_one_place() {
    assert_eq!(two_at_once(None), (1, 1));
    assert_eq!(two_at_once(Some(Slip::LooksFirst)), (2, 0));
}

/// OC-168, OC-202. The place is not used because its answer was late, the stop came with it, it was used up, or
/// the run has stopped and its control is gone. The next run hears all the same that somebody is alive, until
/// the first one is over.
#[test]
fn a_place_that_is_dropped_stays_taken() {
    type First = fn(&Mac, Option<Slip>) -> Run;
    let firsts: [(First, Option<Closed>); 4] = [
        (
            |mac, slip| launch_with(mac, 1, slip, Some(1), Arc::new(|| {})),
            Some(Closed::Unknown),
        ),
        (
            |mac, slip| {
                let stop = Arc::new(Stop::default());
                let asked = stop.clone();
                mac.during(Did::Asked(1), move |_| {
                    asked.request();
                });
                launch_on(mac, 1, slip, None, Arc::new(|| {}), stop)
            },
            Some(Closed::Stopped),
        ),
        (
            |mac, slip| {
                mac.set(|mac| mac.readable = false);
                let run = launch_as(mac, 1, slip);
                mac.set(|mac| mac.readable = true);
                run
            },
            Some(Closed::Unclear),
        ),
        (
            |mac, slip| {
                let mut run = launch_as(mac, 1, slip);
                run.rig().fake.stop_all();
                assert!(run.rig().completes());
                // The control goes away and the run goes on. The reason only takes its place.
                run.opened = Err(Closed::NoThread);
                run
            },
            Some(Closed::NoThread),
        ),
    ];
    for (n, (first, closed)) in firsts.into_iter().enumerate() {
        let mac = Mac::new();
        let run = first(&mac, None);
        assert_eq!((n, run.closed()), (n, closed));
        assert_eq!((n, launch(&mac, 2).closed()), (n, Some(Closed::Alive)));
        mac.over(run);
        assert_eq!((n, launch(&mac, 3).closed()), (n, None));

        let mac = Mac::new();
        let _run = first(&mac, Some(Slip::LetsGo));
        assert_eq!((n, launch(&mac, 2).closed()), (n, None));
    }
}

/// The second run starts while the first one is alive, and then the first one is over. Returns what the second
/// one was told, what it got to and how often it asked.
fn second(slip: Option<Slip>) -> (Option<Closed>, Got, usize) {
    let mac = Mac::new();
    let first = launch(&mac, 1);
    let did = mac.did();
    assert_eq!(first.gets(&did), ALL);
    let meanwhile = ends(&mac, first);
    let run = launch_with(&mac, 2, slip, None, meanwhile.clone());
    meanwhile();
    let did = mac.did();
    let asked = did.iter().filter(|did| **did == Did::Asked(2)).count();
    (run.closed(), run.gets(&did), asked)
}

/// G5, OC-74, OC-169.
#[test]
fn a_run_that_is_told_of_another_one_never_takes_over() {
    assert_eq!(second(None), (Some(Closed::Alive), NONE, 1));
    assert_eq!(second(Some(Slip::AsksAgain)), (None, ALL, 2));
}

/// G5. Whoever is there already does not notice it.
#[test]
fn a_second_run_does_not_disturb_the_first_one() {
    let mac = Mac::new();
    let first = launch(&mac, 1);
    let second = launch(&mac, 2);
    let did = mac.did();
    let told = (second.closed(), second.gets(&did));
    assert_eq!(told, (Some(Closed::Alive), NONE));
    assert_eq!((first.closed(), first.gets(&did)), (None, ALL));
    first.rig().assert_goes_on();
}

/// G13. Nobody can tell whether the first run is alive, and it is.
#[test]
fn not_knowing_is_not_the_same_as_over() {
    let told = |slip| {
        let mac = Mac::new();
        let first = launch(&mac, 1);
        mac.set(|mac| mac.known = false);
        let run = launch_as(&mac, 2, slip);
        let got = run.gets(&mac.did());
        drop(first);
        (run.closed(), got)
    };
    assert_eq!(told(None), (Some(Closed::Unknown), NONE));
    assert_eq!(told(Some(Slip::Guesses)), (None, ALL));
}

/// OC-78, OC-169. What came too late is not used, and nobody tries again. The place is taken all the same.
#[test]
fn an_answer_that_is_late_opens_nothing() {
    let cases: [(u32, Closed, &[Did]); 2] = [
        (1, Closed::Unknown, &[Did::Asked(1)]),
        (
            2,
            Closed::Unclear,
            &[Did::Asked(1), Did::Read(1), Did::Gate(1)],
        ),
    ];
    for (late, closed, wanted) in cases {
        let mac = Mac::new();
        let run = launch_with(&mac, 1, None, Some(late), Arc::new(|| {}));
        let did = mac.did();
        assert_eq!((late, run.closed()), (late, Some(closed)));
        assert_eq!((late, did.as_slice()), (late, wanted));
        assert_eq!((late, run.gets(&did)), (late, NONE));
        assert_eq!(mac.set(|mac| mac.holder), Some(1));
    }
}

/// OC-78, OC-169. The time runs out while somebody still makes the answer. Who looks at the time only before
/// that does not notice it.
#[test]
fn an_answer_that_takes_too_long_opens_nothing() {
    let cases: [(Did, Closed, &[Did]); 2] = [
        (Did::Asked(1), Closed::Unknown, &[Did::Asked(1)]),
        (
            Did::Read(1),
            Closed::Unclear,
            &[Did::Asked(1), Did::Read(1), Did::Gate(1)],
        ),
    ];
    for (step, closed, wanted) in cases {
        let mac = Mac::new();
        mac.during(step, |mac| mac.late = true);
        let run = launch(&mac, 1);
        let did = mac.did();
        assert_eq!((step, run.closed()), (step, Some(closed)));
        assert_eq!((step, did.as_slice()), (step, wanted));
        assert_eq!((step, run.gets(&did)), (step, NONE));
        assert_eq!(mac.set(|mac| mac.holder), Some(1));
    }
}

/// OC-202. Somebody asks for the stop while the app starts: before the question, while its answer is made, or
/// while the record is read. Nothing comes after that, and the stop goes before every other reason.
#[test]
fn a_stop_while_the_app_starts_goes_before_every_other_reason() {
    const ASKED: &[Did] = &[Did::Asked(1)];
    const LOOKED: &[Did] = &[Did::Asked(1), Did::Read(1)];
    const SETTLED: &[Did] = &[Did::Asked(1), Did::Read(1), Did::Gate(1)];
    type Change = fn(&mut State);
    let cases: [(Did, Change, &[Did]); 8] = [
        (Did::Asked(1), |_| {}, ASKED),
        (Did::Asked(1), |mac| mac.holder = Some(2), ASKED),
        (Did::Asked(1), |mac| mac.known = false, ASKED),
        (Did::Asked(1), |mac| mac.late = true, ASKED),
        (Did::Read(1), |_| {}, SETTLED),
        (Did::Read(1), |mac| mac.lines.push(OPEN), LOOKED),
        (Did::Read(1), |mac| mac.readable = false, LOOKED),
        (Did::Read(1), |mac| mac.late = true, SETTLED),
    ];
    for (n, (step, change, wanted)) in cases.into_iter().enumerate() {
        let mac = Mac::new();
        let run = launch_stopped(&mac, 1, step, change);
        let did = mac.did();
        assert_eq!((n, run.closed()), (n, Some(Closed::Stopped)));
        assert_eq!((n, did.as_slice()), (n, wanted));
        assert_eq!((n, run.gets(&did)), (n, NONE));
        assert_eq!((n, mac.set(|mac| mac.made)), (n, 0));
    }

    let (mac, stop) = (Mac::new(), Arc::new(Stop::default()));
    stop.request();
    let run = launch_on(&mac, 1, None, None, Arc::new(|| {}), stop);
    let did = mac.did();
    assert_eq!(run.closed(), Some(Closed::Stopped));
    assert!(did.is_empty());
    assert_eq!(run.gets(&did), NONE);
    // Not even the place was taken.
    assert_eq!(mac.set(|mac| (mac.made, mac.holder)), (0, None));
}

/// OC-202. The screen says only that it was stopped, although the record has a mark without an end. That one
/// stays on the disk, and the next run finds it.
#[test]
fn a_mark_that_the_stop_goes_before_is_found_by_the_next_run() {
    let mac = Mac::new();
    mac.set(|mac| mac.lines.push(OPEN));
    let run = launch_stopped(&mac, 1, Did::Read(1), |_| {});
    assert_eq!(run.closed(), Some(Closed::Stopped));
    mac.over(run);
    assert_eq!(mac.lines(), [CONFIRMED, OPEN]);
    assert_eq!(launch(&mac, 2).closed(), Some(Closed::Open));
}

/// OC-202. The stop comes after the last look, so there is a [`Control`]. No task, no approval and no input
/// gets anywhere, also when the app does not make the call that it owes then.
#[test]
fn a_stop_after_the_last_look_lets_nothing_out() {
    for calls in [true, false] {
        let other = Rig::new();
        let (old, approval) = other.approved(other.task(&[1]), 1, SWITCH, ON);
        let (mac, fake, stop) = (Mac::new(), Arc::new(Fake::new()), Arc::new(Stop::default()));
        let earlier = Asker::new(&mac, 1, &fake);
        let answers = Cell::new(0);
        // It is asked right after the stop was looked at.
        let in_time = || {
            answers.set(answers.get() + 1);
            if answers.get() == 2 {
                stop.request();
            }
            true
        };
        let (once, os) = (Once(()), FakeOs(fake.clone()));
        let opened = Control::open_with(
            once,
            earlier,
            in_time,
            stop.clone(),
            fake.clone(),
            move || os,
        );
        let started = good(opened, "the stop came before the last look");
        assert_eq!(answers.get(), 2);
        let rig = Rig::around(started, fake, stop);
        rig.fake.beat();
        if calls {
            rig.fake.stop_all();
        }
        assert_eq!((calls, rig.add(&[1], false)), (calls, Err(Reason::Stopped)));
        assert_eq!((calls, rig.propose(&old)), (calls, Err(Reason::Stopped)));
        let outcome = rig.perform(&old, approval);
        assert_eq!((calls, outcome), (calls, Outcome::NotSent(Reason::Stopped)));
        assert_eq!((calls, rig.calls()), (calls, 0));
        rig.assert_locked(Reason::Stopped);
    }
}

/// OC-201. The real way in, and no other test in here may take it: the question that it uses up is the one of
/// this whole process. The first call uses it up although nobody was asked, because of the stop. What the later
/// ones would hear is that nobody else is alive.
#[test]
fn one_run_asks_once() {
    let mac = Mac::new();
    let open = |stop: Arc<Stop>| {
        let fake = Arc::new(Fake::new());
        let (earlier, os) = (Asker::new(&mac, 1, &fake), FakeOs(fake.clone()));
        Control::open(earlier, || true, stop, fake, move || os).err()
    };
    let stop = Arc::new(Stop::default());
    stop.request();
    assert_eq!(open(stop), Some(Closed::Stopped));
    for _ in 0..2 {
        assert_eq!(open(Arc::default()), Some(Closed::Again));
    }
    assert!(mac.did().is_empty());
}

/// The first run is alive while the second one starts. It opens a mark and is over before that has an end.
#[test]
fn what_was_read_before_the_place_was_taken_does_not_count() {
    let told = |slip| {
        let mac = Mac::new();
        let first = launch(&mac, 1);
        assert_eq!(breaks(&first, At::Begun, false), 0);
        let meanwhile = ends(&mac, first);
        let run = launch_with(&mac, 2, slip, None, meanwhile.clone());
        meanwhile();
        let got = run.gets(&mac.did());
        assert_eq!(mac.lines(), [CONFIRMED, OPEN]);
        (run.closed(), got)
    };
    assert_eq!(told(None), (Some(Closed::Alive), NONE));
    assert_eq!(told(Some(Slip::ReadsFirst)), (None, ALL));
}

/// G10, OC-79, OC-172. That the first run is over says nothing about its input. Whether that went out or not,
/// no later run opens, and none of them ends the mark or takes it away.
#[test]
fn a_mark_without_an_end_keeps_every_later_run_closed() {
    for (at, sent) in [(At::Begun, 0), (At::End, 1)] {
        let left = |slip| {
            let mac = Mac::new();
            let first = launch(&mac, 1);
            assert_eq!(breaks(&first, at, false), sent);
            mac.over(first);
            assert_eq!(mac.lines(), [CONFIRMED, OPEN]);
            mac.did();
            let told = [2, 3].map(|n| {
                let run = launch_as(&mac, n, slip);
                let got = run.gets(&mac.did());
                let told = (run.closed(), got);
                mac.over(run);
                told
            });
            (told, mac.lines()[1])
        };
        let closed = (Some(Closed::Open), NONE);
        assert_eq!(left(None), ([closed; 2], OPEN));
        let open: (Option<Closed>, Got) = (None, ALL);
        assert_eq!(left(Some(Slip::Clears)), ([open; 2], CONFIRMED));
        assert_eq!(left(Some(Slip::Closes)), ([open; 2], NOT_SENT));
    }
}

/// G10. The same for what nobody can read.
#[test]
fn a_record_that_is_unclear_keeps_every_later_run_closed() {
    for line in [Line::Half, Line::Strange] {
        let mac = Mac::new();
        mac.set(|mac| mac.lines.push(line));
        for n in 1..=3 {
            let run = launch(&mac, n);
            assert_eq!(run.closed(), Some(Closed::Unclear));
            assert_eq!(run.gets(&mac.did()), NONE);
            mac.over(run);
            assert_eq!(mac.lines(), [CONFIRMED, line]);
        }
    }
}

/// G11. The end is on the disk as a whole, and only the answer to that was not certain. The run itself stays
/// stopped. The next one opens, and nothing comes along: no approval, no task and no number of inputs.
#[test]
fn the_next_run_begins_anew_after_whole_ends() {
    for (before, sent, line) in [(true, 0, NOT_SENT), (false, 1, CONFIRMED)] {
        let mac = Mac::new();
        let first = launch(&mac, 1);
        let rig = first.rig();
        let (old, approval) = rig.approved(rig.task(&[2]), 2, SWITCH, ON);
        assert_eq!(breaks(&first, At::Ended, before), sent);
        mac.over(first);
        assert_eq!(mac.lines(), [CONFIRMED, line]);
        mac.did();

        let next = launch(&mac, 2);
        assert_eq!(next.closed(), None);
        let rig = next.rig();
        assert_eq!(rig.control.totals(), Totals::default());
        assert_eq!(rig.calls(), 0);
        assert!(matches!(rig.perform(&old, approval), Outcome::NotSent(_)));
        assert_eq!(rig.sent(), 0);
        assert_eq!(next.gets(&mac.did()), ALL);
        assert_eq!(rig.sent(), 1);
    }
}

/// OC-170. As long as there is nothing real, the app does not know, and that keeps it closed.
#[test]
fn the_app_itself_does_not_know() {
    assert!(matches!(NobodyKnows.ask(Once(())), Earlier::Unknown));
    let (fake, stop) = (Arc::new(Fake::new()), Arc::new(Stop::default()));
    let os = FakeOs(fake.clone());
    let once = Once(());
    let opened = Control::open_with(once, NobodyKnows, || true, stop, fake.clone(), move || os);
    assert_eq!(opened.err(), Some(Closed::Unknown));
    assert!(fake.world().calls.is_empty());
}

/// OC-170. This one reads the source, every file but the tests. What a macro would make of other words is not
/// found like this. Who makes a new file has to add it here: a test in `body.rs` fails until they look.
#[test]
fn outside_of_the_tests_nobody_says_that_earlier_runs_are_over() {
    let files = [
        include_str!("../action.rs"),
        include_str!("../control.rs"),
        include_str!("../exclude.rs"),
        include_str!("../facts.rs"),
        include_str!("../lib.rs"),
        include_str!("../report.rs"),
        include_str!("../text.rs"),
    ];
    let words: Vec<&str> = files.iter().flat_map(|f| f.split_whitespace()).collect();
    let source = words.join(" ");
    let table = [
        // Both are patterns: there somebody else has said it.
        ("Earlier::Ended(place) if in_time() => place,", 1),
        (
            "Earlier::Ended(_) | Earlier::Unknown => return Err(Closed::Unknown),",
            1,
        ),
        ("Earlier::Ended(", 2),
        ("Earlier::Ended)", 0),
        // The third one is the definition.
        ("Ended(", 3),
        ("impl EarlierRun for", 1),
        (
            "impl EarlierRun for NobodyKnows { type Place = Infallible;",
            1,
        ),
        (
            "fn ask(self, _: Once) -> Earlier<Infallible> { Earlier::Unknown }",
            1,
        ),
        // Somebody asks at one place, with the one question of this process. Nothing takes the mark away.
        (".ask(once)", 1),
        ("static ASKED: AtomicBool = AtomicBool::new(false);", 1),
        ("(!ASKED.swap(true, SeqCst)).then_some(Self(()))", 1),
        ("ASKED", 2),
        ("Self(())", 1),
        ("Once::take()", 1),
        // Only the definition.
        ("Once(())", 1),
        // Whoever has no question gets no [`Control`].
        ("Self::open_with(once,", 1),
        ("open_with<O: Os>(", 1),
        ("pub(crate) fn open_with<O: Os>(", 1),
        ("Self::start(", 1),
        ("fn start<O: Os>(", 1),
        ("pub(crate) fn start<O: Os>(", 1),
        ("pub fn start", 0),
    ];
    for (text, times) in table {
        assert_eq!((text, source.matches(text).count()), (text, times));
    }
}
