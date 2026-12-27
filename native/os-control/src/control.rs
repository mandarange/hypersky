//! One line for every call into macOS, one place for an input, one stop for all tasks.
use crate::exclude::{admit, judge, row_of, KnownApp};
use crate::facts::{self, Agreed, Kept, List};
use crate::report::{Scope, Stage};
use crate::{
    Action, Cancel, Closed, Earlier, EarlierRun, Element, ElementId, Gate, Heard, Host, Input,
    Look, Mark, NotSure, Observation, Once, Os, OsError, Outcome, Phase, Place, Purpose, Reason,
    Record, Rect, Refused, Report, Role, Screen, ScreenNews, Shown, Step, Stop, StopState, Text,
    Totals, Way, WindowRef, APPROVAL, BUDGET, CHOICE, CONFIRM, DISPLAY, IDLE, IN_A_ROW, PAUSE,
    SEEN, SETTLE, SIGNAL, STUCK,
};
use hypersky_emergency::Permit;
use std::collections::VecDeque;
use std::convert::Infallible;
use std::mem::take;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, OnceLock, PoisonError};
use std::thread::{self, ThreadId};
use std::time::Duration;

// In the tests a thread also knows whether it holds one of them.
#[cfg(test)]
use crate::tests::locks::{Condvar, Mutex, MutexGuard};
#[cfg(not(test))]
use std::sync::{Condvar, Mutex, MutexGuard};

/// How often somebody who waits looks at the time.
const POLL: Duration = Duration::from_millis(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskId(u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProposalId(u64);

/// Good for one input. It cannot be copied, and using it takes it away, whatever comes of it.
#[derive(Debug)]
pub struct ApprovalId(u64);

/// What the approval has to show.
#[derive(Clone, Debug, PartialEq)]
pub struct Proposal {
    pub id: ProposalId,
    pub task: TaskId,
    pub window: WindowRef,
    /// The row of the list that fits the identifier and the program. The name of the app comes from there.
    pub app: &'static KnownApp,
    pub role: Role,
    pub name: Text,
    /// Where the element is inside its window.
    pub place: Rect,
    pub frame: Rect,
    pub input: Input,
    pub way: Way,
}

/// All tasks of the app. Every method may be called from any thread except the one that receives the stop:
/// `add`, `observe`, `propose` and `perform` wait for an answer.
pub struct Control {
    shared: Arc<Shared>,
}

/// For the thread that really receives the stop, and only for that one.
pub struct StopPlace {
    shared: Arc<Shared>,
}

/// For everybody else who may stop everything. It does what [`StopPlace::stop_all`] does, from any thread, and
/// waits for nobody. After the end of the [`Control`] there is nothing left to stop, and nothing else happens.
///
/// There is no `beat` in here: that somebody can stop us says nothing about whether the place that receives the
/// stop of the person still works.
pub struct StopHandle {
    shared: Arc<Shared>,
}

/// Lock order: `state`, then `time`. No call into [`Os`], [`Gate`] or [`Screen`] and no pause happens under a
/// lock.
/// An input is dispatched under `state`, so every cancel comes either before that or after it.
struct Shared {
    stop: Arc<Stop>,
    host: Arc<dyn Host>,
    /// The first thing that stopped everything.
    why: OnceLock<Reason>,
    time: Mutex<Time>,
    state: Mutex<State>,
    changed: Condvar,
    #[cfg(test)]
    hook: OnceLock<Hook>,
    /// Filling a body is switched on.
    #[cfg(test)]
    bodies: OnceLock<()>,
}

struct Time {
    last: u64,
    sleeps: Option<u64>,
    /// The latest sign of life from the thread that receives the stop. The first one decides which thread.
    beat: Option<(u64, ThreadId)>,
}

struct State {
    /// The last number given out. Tasks, observations, proposals, approvals and inputs share one row of
    /// numbers, so they only ever grow and none stands for two things.
    number: u64,
    /// Only those that are not over.
    tasks: Vec<Task>,
    queue: VecDeque<Job>,
    running: Option<Running>,
    pending: Vec<Pending>,
    screens: Vec<Watched>,
    /// Captures that are being started right now.
    opening: usize,
    /// Permissions that were there at some time in this run.
    trusted: bool,
    screen_confirmed: bool,
    /// The latest input of the person at the Mac that was ever read.
    person: Option<u64>,
    /// Whose turn it was, and how many inputs that task sent in a row.
    row: (TaskId, u32),
    totals: Totals,
    /// The thread that talks to macOS is gone.
    broken: bool,
    reports: Sender<Report>,
}

struct Task {
    id: TaskId,
    /// The windows that the user chose. Nothing adds to them.
    windows: Vec<WindowRef>,
    uses_screen: bool,
    revision: u64,
    sent: u32,
    /// Why the task ends as soon as its input, which may be out already, has a result. The first reason stays.
    cancelled: Option<Reason>,
    /// The latest observation of each window.
    seen: Vec<Seen>,
    /// How many proposals it has asked for. Only the last one can get an approval.
    turns: u64,
    filled: Vec<ElementId>,
    /// Text for a body was dispatched, whatever became of it.
    wrote: bool,
}

struct Seen {
    observation: Observation,
    kept: Kept,
    /// When its reading began, before the first question to macOS. Only this side knows it.
    since: u64,
}

impl Seen {
    /// Whether this step was made from it.
    fn is_for(&self, step: &Step) -> bool {
        self.observation.number == step.observation
    }
}

struct Job {
    task: TaskId,
    work: Work,
    answer: Sender<Answer>,
}

enum Work {
    Enter(Vec<WindowRef>),
    Read(WindowRef),
    /// The number of an observation.
    MaySend(u64),
    Look(Box<Wish>),
    Input(Box<Approved>),
}

enum Answer {
    Entered,
    Seen(Observation),
    Sendable,
    Asked(Box<Proposal>),
    Done(Outcome),
    No(Reason),
}

struct Wish {
    /// How many proposals the task had asked for, with this one.
    turn: u64,
    step: Step,
    /// What the step was made from.
    seen: Observation,
    kept: Kept,
    input: Input,
    role: Role,
    name: Text,
}

struct Pending {
    /// The number of the proposal, and after the approval the number of the approval.
    id: u64,
    step: Step,
    window: WindowRef,
    input: Input,
    look: Look,
    read_at: u64,
    displayed: Option<u64>,
    approved: Option<u64>,
}

struct Approved {
    step: Step,
    window: WindowRef,
    input: Input,
    agreed: Agreed,
}

/// The job that the thread is busy with.
struct Running {
    task: TaskId,
    stage: Stage,
    /// When it began, and for an input that goes out, when it was dispatched.
    since: u64,
    /// Waiting for the answer about the permission.
    asking: bool,
    /// The input was dispatched: it is out or goes out right now, and a cancel comes too late.
    committed: bool,
    sent: bool,
    /// Already answered. What still comes back is thrown away.
    given_up: bool,
    answer: Sender<Answer>,
}

struct Watched {
    task: TaskId,
    window: WindowRef,
    purpose: Purpose,
    screen: Arc<dyn Screen>,
    cancelled: bool,
}

/// Where the tests can hold the thread.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Point {
    AfterSlot,
    AfterChecks,
    BeforeDispatch,
    BeforeResult,
    /// Somebody who waits for an answer is about to look at the time.
    BeforeLooking,
    /// Somebody who asks for the stop has looked at the time, and not at the stop yet.
    AfterLooking,
    /// Whether an observation may leave is clear, and nobody has the answer yet.
    BeforeAnswer,
}

#[cfg(test)]
pub(crate) type Hook = Box<dyn Fn(Point) + Send + Sync>;

/// The answer of the app as long as nothing real looks for earlier runs: nobody knows. There is no place in
/// here, so it can never say that they are over.
pub struct NobodyKnows;

impl EarlierRun for NobodyKnows {
    type Place = Infallible;

    fn ask(self, _: Once) -> Earlier<Infallible> {
        Earlier::Unknown
    }
}

// There is no value of this kind, so none of these ever runs.
impl Place for Infallible {
    type Gate = Infallible;

    fn read(self) -> Record<Infallible> {
        match self {}
    }
}

impl Gate for Infallible {
    fn still_ours(&mut self) -> Result<(), NotSure> {
        match *self {}
    }

    fn begin(&mut self) -> Result<(), NotSure> {
        match *self {}
    }

    fn end(&mut self, _: Mark) -> Result<(), NotSure> {
        match *self {}
    }
}

impl Once {
    /// The one question of this run. Nobody gets a second one, whatever has become of the first, and nothing in
    /// here makes it new.
    fn take() -> Option<Self> {
        static ASKED: AtomicBool = AtomicBool::new(false);
        (!ASKED.swap(true, SeqCst)).then_some(Self(()))
    }
}

impl Control {
    /// The way in when the app starts, and the only one. First the question whether earlier runs are over, then
    /// what they have left, then the one [`Gate`], then the thread for macOS. Each step needs what the one
    /// before it gives, and after the first one that is not certain nothing else happens.
    ///
    /// There is one question for each run of the app, and the first call uses it up. Nobody gets a second one:
    /// not after a refusal, a late answer, a stop or a panic, and not when the [`Control`] is gone. Every later
    /// call is [`Closed::Again`]: it asks nothing, reads nothing and starts no thread.
    ///
    /// The app makes `stop` when it starts, before this. It is looked at three times: before the question,
    /// right after its answer, and right after the record was read. If it was asked for by then, this is
    /// [`Closed::Stopped`], whatever the answer is. What is on the disk stays as it is, and a place that this
    /// run has taken stays taken.
    ///
    /// `in_time` is asked after each of the two answers, once the stop was looked at. It says yes only if the
    /// answer is certainly not too late. How long that is, is not decided here. What a late answer has brought
    /// is not used, and nobody tries to give the place back.
    ///
    /// Both answers may never come, and then this does not return either. Never call it on the main thread.
    ///
    /// Before it returns `Ok`, the app registers no shortcut, reads nothing of another app and shows no
    /// approval. After any [`Closed`] but [`Closed::Again`] it does none of that for the rest of the run. It
    /// looks at `stop` then as well: if it was asked for, the app shows the stop, whatever the reason in here
    /// is. [`Closed::Again`] changes nothing: what the first call has brought stays, above all the
    /// [`StopHandle`], and the first call may not even be over.
    ///
    /// A stop can also come after the last look. So after `Ok` the app does this before anything else, and in
    /// this order: it puts the [`StopHandle`] where its own stop looks for it; when that has returned,
    /// `fence(SeqCst)`; then it looks at `stop`. If it was asked for, the app calls its own stop, which ends in
    /// [`StopHandle::stop_all`]. That stop does its half: if it finds no handle, it calls [`Stop::request`],
    /// then `fence(SeqCst)`, and then looks for the handle once more. If one half is missing, both can miss
    /// each other, and then nobody clears what is left at once.
    ///
    /// `make_os` only puts the value together. It calls nothing of macOS that reads, changes or asks for
    /// anything, because it may still run after a stop, and before this has returned.
    pub fn open<O: Os>(
        earlier: impl EarlierRun,
        in_time: impl Fn() -> bool,
        stop: Arc<Stop>,
        host: Arc<dyn Host>,
        make_os: impl FnOnce() -> O + Send + 'static,
    ) -> Result<(Self, StopPlace, Receiver<Report>), Closed> {
        let once = Once::take().ok_or(Closed::Again)?;
        Self::open_with(once, earlier, in_time, stop, host, make_os)
    }

    /// Everything of [`Control::open`] but where the question comes from. The tests bring their own, because
    /// all of them are one process.
    pub(crate) fn open_with<O: Os>(
        once: Once,
        earlier: impl EarlierRun,
        in_time: impl Fn() -> bool,
        stop: Arc<Stop>,
        host: Arc<dyn Host>,
        make_os: impl FnOnce() -> O + Send + 'static,
    ) -> Result<(Self, StopPlace, Receiver<Report>), Closed> {
        if stop.is_requested() {
            return Err(Closed::Stopped);
        }
        let answer = earlier.ask(once);
        if stop.is_requested() {
            return Err(Closed::Stopped);
        }
        let place = match answer {
            Earlier::Ended(place) if in_time() => place,
            Earlier::Alive => return Err(Closed::Alive),
            Earlier::Ended(_) | Earlier::Unknown => return Err(Closed::Unknown),
        };
        let record = place.read();
        if stop.is_requested() {
            return Err(Closed::Stopped);
        }
        let gate = match record {
            Record::Settled(gate) if in_time() => gate,
            Record::Open => return Err(Closed::Open),
            Record::Settled(_) | Record::Unclear => return Err(Closed::Unclear),
        };
        Self::start(stop, host, gate, make_os).ok_or(Closed::NoThread)
    }

    /// `make_os` runs in the one thread that will ever use what it makes, and `gate` is used there too. `None`
    /// if there is no such thread.
    ///
    /// Until [`StopPlace::beat`] was called for the first time, no task is accepted.
    ///
    /// Outside of the tests only [`Control::open_with`] comes here. Nobody outside of this crate can:
    ///
    /// ```compile_fail
    /// use os_control::*;
    /// use std::sync::Arc;
    ///
    /// fn app<O: Os>(gate: impl Gate, stop: Arc<Stop>, host: Arc<dyn Host>, make_os: fn() -> O) {
    ///     let _ = Control::start(stop, host, gate, make_os);
    /// }
    /// ```
    ///
    /// The same with [`Control::open`] is fine, so nothing else is wrong with it:
    ///
    /// ```
    /// use os_control::*;
    /// use std::sync::Arc;
    ///
    /// fn app<O: Os>(earlier: impl EarlierRun, stop: Arc<Stop>, host: Arc<dyn Host>, make_os: fn() -> O) {
    ///     let _ = Control::open(earlier, || true, stop, host, make_os);
    /// }
    /// ```
    pub(crate) fn start<O: Os>(
        stop: Arc<Stop>,
        host: Arc<dyn Host>,
        mut gate: impl Gate,
        make_os: impl FnOnce() -> O + Send + 'static,
    ) -> Option<(Self, StopPlace, Receiver<Report>)> {
        let (reports, listener) = channel();
        let sleeps = host.sleeps();
        let shared = Arc::new(Shared {
            stop,
            host,
            why: OnceLock::new(),
            time: Mutex::new(Time {
                last: 0,
                sleeps,
                beat: None,
            }),
            state: Mutex::new(State {
                number: 0,
                tasks: Vec::new(),
                queue: VecDeque::new(),
                running: None,
                pending: Vec::new(),
                screens: Vec::new(),
                opening: 0,
                trusted: false,
                screen_confirmed: false,
                person: None,
                row: (TaskId(0), 0),
                totals: Totals::default(),
                broken: false,
                reports,
            }),
            changed: Condvar::new(),
            #[cfg(test)]
            hook: OnceLock::new(),
            #[cfg(test)]
            bodies: OnceLock::new(),
        });
        let worker = shared.clone();
        thread::Builder::new()
            .name("os-control".into())
            .spawn(move || {
                let work = AssertUnwindSafe(|| worker.work(&mut make_os(), &mut gate));
                if catch_unwind(work).is_err() {
                    worker.break_down();
                }
            })
            .ok()?;
        let place = StopPlace {
            shared: shared.clone(),
        };
        Some((Self { shared }, place, listener))
    }

    /// `windows` are the ones that the user chose, and the task never gets another one. `uses_screen` says
    /// that it needs screen recording.
    pub fn add(&self, windows: Vec<WindowRef>, uses_screen: bool) -> Result<TaskId, Refused> {
        let task = {
            let mut state = self.shared.state();
            let task = TaskId(state.count());
            state.tasks.push(Task {
                id: task,
                windows: windows.clone(),
                uses_screen,
                revision: 0,
                sent: 0,
                cancelled: None,
                seen: Vec::new(),
                filled: Vec::new(),
                turns: 0,
                wrote: false,
            });
            task
        };
        let answer = self.shared.ask(task, Stage::Start, |_, _| {
            if windows.is_empty() {
                Err(Reason::NoTarget)
            } else {
                Ok(Work::Enter(windows))
            }
        });
        match answer {
            Answer::Entered => Ok(task),
            other => Err(Refused {
                task,
                reason: other.reason(),
            }),
        }
    }

    /// Starts a capture for a window of the task, also when it is for a single picture. `start` is not even
    /// called if the task may not have it. The capture is cancelled when the task ends or everything stops, and
    /// a stop is not complete before that capture is over.
    ///
    /// `Ok` says that it was started and is counted. It does not say that its picture may be used: the task
    /// can be over by then, and the capture cancelled. Only the capture itself knows whether there is one.
    ///
    /// The latest one of a window for [`Purpose::Inputs`] decides about the inputs into that window. Whether
    /// macOS allows a capture comes later, through [`Control::screen_news`]. One that goes on and is not asked
    /// before an input is a [`Purpose::Picture`] as well.
    ///
    /// No lock of ours is held while `start` runs. Whoever connects a capture may rely on that.
    pub fn watch(
        &self,
        task: TaskId,
        window: &WindowRef,
        purpose: Purpose,
        start: impl FnOnce() -> Arc<dyn Screen>,
    ) -> Result<(), Reason> {
        let shared = &self.shared;
        let allowed = {
            let mut state = shared.state();
            let allowed = shared.alive().and_then(|_| {
                let task = state.task(task)?;
                if task.uses_screen && task.windows.contains(window) {
                    Ok(())
                } else {
                    Err(Reason::OutOfScope)
                }
            });
            if allowed.is_ok() {
                state.opening += 1;
            }
            allowed
        };
        if allowed.is_ok() {
            let screen = start();
            let mut state = shared.state();
            state.opening -= 1;
            state.screens.push(Watched {
                task,
                window: window.clone(),
                purpose,
                screen,
                cancelled: false,
            });
        }
        shared.sweep();
        shared.forget_settled();
        allowed
    }

    /// That the permission was there and the end of every capture have to be passed on, in the order that
    /// [`ScreenNews`] describes. `task` may be over already: the permission is the same one for all.
    pub fn screen_news(&self, task: TaskId, news: ScreenNews) {
        let shared = &self.shared;
        {
            let mut state = shared.state();
            let used = state.tasks.iter().any(|task| task.uses_screen);
            match news {
                // Whoever says it, and nothing ever takes it back.
                ScreenNews::PermissionSeen => state.screen_confirmed = true,
                ScreenNews::PermissionLost if used => shared.halt(Reason::PermissionLost),
                ScreenNews::CheckLate if used => shared.halt(Reason::PermissionLate),
                ScreenNews::NoPermission if used && state.screen_confirmed => {
                    shared.halt(Reason::PermissionLost);
                }
                ScreenNews::NoPermission => {
                    shared.end(&mut state, task, Reason::NoPermission);
                }
                // Nobody needs it any more.
                ScreenNews::PermissionLost | ScreenNews::CheckLate => {}
            }
        }
        shared.sweep();
    }

    /// Reads one window of the task. A proposal can be made from this for less than [`SEEN`].
    pub fn observe(&self, task: TaskId, window: &WindowRef) -> Result<Observation, Reason> {
        let answer = self.shared.ask(task, Stage::Reading, |state, _| {
            if state.task(task)?.windows.contains(window) {
                Ok(Work::Read(window.clone()))
            } else {
                Err(Reason::OutOfScope)
            }
        });
        match answer {
            Answer::Seen(observation) => Ok(observation),
            other => Err(other.reason()),
        }
    }

    /// Whether this observation of the task may leave the Mac right now. The answer is about this moment and is
    /// kept nowhere, so whoever sends asks right before the first byte, and asks again every time.
    ///
    /// `false` is also the answer whenever something is not certain: the number is not the one of the latest
    /// observation of its window, something in the window was not read, macOS does not say whether it protects
    /// what is typed, a call hangs, everything has stopped. Why it is `false` is told nowhere, neither here nor
    /// in a report, and the task goes on.
    ///
    /// Something can still change between this answer and the first byte.
    pub fn may_send(&self, task: TaskId, observation: u64) -> bool {
        let answer = self
            .shared
            .ask(task, Stage::Asking, |_, _| Ok(Work::MaySend(observation)));
        matches!(answer, Answer::Sendable)
    }

    /// Reads the window again, looks at the target and gets an approval ready. Nothing is sent.
    ///
    /// If the list is not the one of the observation any more, there is no proposal. That is [`Reason::Stale`],
    /// and nobody is told what is different.
    ///
    /// The earlier proposals and approvals of the task are gone from here on, whatever comes of this one, and
    /// so is a proposal that another call is still getting ready. What was handed to [`Control::perform`]
    /// before is not one of them any more.
    pub fn propose(&self, step: &Step) -> Result<Proposal, Reason> {
        let answer = self.shared.ask(step.task, Stage::Reading, |state, now| {
            let turn = state.withdraw(step.task)?;
            let body = matches!(step.action, Action::FillBody { .. });
            if body && !self.shared.bodies() {
                return Err(Reason::NotEnabled);
            }
            let input = step.action.input()?;
            let task = state.task(step.task)?;
            task.once(&step.action)?;
            let seen = task.seen.iter().find(|seen| seen.is_for(step));
            let seen = seen.ok_or(Reason::Stale)?;
            if now - seen.since >= SEEN {
                return Err(Reason::Stale);
            }
            let (seen, kept) = (&seen.observation, &seen.kept);
            let element = seen.elements.iter().find(|e| e.id == step.element);
            let element = element.ok_or(Reason::NoTarget)?;
            let same = |e: &&Element| (e.role, &e.name) == (element.role, &element.name);
            if seen.truncated || element.cut || seen.elements.iter().filter(same).count() != 1 {
                return Err(Reason::NotUnique);
            }
            // Also if the others have another name.
            let is_body = |e: &&Element| e.role == Role::TextBody;
            if body && seen.elements.iter().filter(is_body).count() != 1 {
                return Err(Reason::NotUnique);
            }
            if matches!(step.action, Action::Fill { .. }) && task.filled.contains(&step.element) {
                return Err(Reason::OnlyOnce);
            }
            Ok(Work::Look(Box::new(Wish {
                turn,
                step: step.clone(),
                seen: seen.clone(),
                kept: kept.clone(),
                input,
                role: element.role,
                name: element.name.clone(),
            })))
        });
        match answer {
            Answer::Asked(proposal) => Ok(*proposal),
            other => Err(other.reason()),
        }
    }

    /// The approval is on the screen now.
    pub fn displayed(&self, id: ProposalId) -> Result<(), Reason> {
        self.shared.decide(id, |proposal, now, _| {
            if proposal.displayed.is_none() {
                if now - proposal.read_at >= DISPLAY {
                    return Err(Reason::Expired);
                }
                proposal.displayed = Some(now);
            }
            Ok(())
        })
    }

    /// The person at the Mac said yes. That it was really them is for the caller to make sure.
    ///
    /// `released` is when they let go of the button, on the clock of [`Host`]. The approval counts from then and
    /// not from this call. Who does not know that time does not call this and ends the task: the time of the
    /// call never takes its place.
    pub fn approve(
        &self,
        id: ProposalId,
        shown: Shown,
        released: u64,
    ) -> Result<ApprovalId, Reason> {
        self.shared.decide(id, |proposal, now, number| {
            let whole = Shown {
                complete: true,
                warned: true,
                removed: 0,
            };
            let (Some(displayed), true) = (proposal.displayed, shown == whole) else {
                return Err(Reason::NotShown);
            };
            // Until now, and not until the release.
            if now - displayed >= CHOICE {
                return Err(Reason::Expired);
            }
            if !(displayed..=now).contains(&released) {
                return Err(Reason::NotShown);
            }
            proposal.approved = Some(released);
            proposal.id = number;
            Ok(ApprovalId(number))
        })
    }

    /// One approved input. It waits for its turn, looks at everything again, sends once at the most, and comes
    /// back when the result is known or known to be unknown.
    pub fn perform(&self, step: &Step, approval: ApprovalId) -> Outcome {
        let body = matches!(step.action, Action::FillBody { .. });
        let stage = Stage::Approved { body };
        let answer = self.shared.ask(step.task, stage, |state, now| {
            let at = state.pending.iter().position(|p| p.id == approval.0);
            let pending = state.pending.remove(at.ok_or(Reason::NoApproval)?);
            let (Some(displayed), Some(at)) = (pending.displayed, pending.approved) else {
                return Err(Reason::NoApproval);
            };
            if pending.step != *step {
                return Err(Reason::NoApproval);
            }
            if now - at >= APPROVAL {
                return Err(Reason::Expired);
            }
            Ok(Work::Input(Box::new(Approved {
                step: pending.step,
                window: pending.window,
                input: pending.input,
                agreed: Agreed {
                    look: pending.look,
                    displayed,
                    at,
                },
            })))
        });
        match answer {
            Answer::No(reason) => Outcome::NotSent(reason),
            Answer::Done(outcome) => outcome,
            _ => Outcome::Unknown,
        }
    }

    /// Ends one task with everything that belongs to it, also a proposal or an approval that is newer than the
    /// one that somebody had in mind. The others go on. Whoever connects this must not pass on a cancel that
    /// comes late from the window of an earlier approval.
    ///
    /// If it comes before the input is dispatched, nothing goes out. After that the result is still looked for.
    pub fn cancel(&self, task: TaskId) -> Cancel {
        let mut state = self.shared.state();
        let cancel = self.shared.end(&mut state, task, Reason::Cancelled);
        drop(state);
        self.shared.sweep();
        cancel
    }

    /// The task has done what it was for. False if something of it still waits or runs.
    pub fn finish_task(&self, task: TaskId) -> bool {
        let mut state = self.shared.state();
        let busy = state.queue.iter().any(|job| job.task == task)
            || state.running.as_ref().is_some_and(|r| r.task == task);
        let done = !busy && state.task(task).is_ok() && !self.shared.stop.is_requested();
        if done {
            state.report(task, Phase::Finished, None, true);
        }
        drop(state);
        self.shared.sweep();
        done
    }

    /// Time alone never makes a stop complete.
    ///
    /// Whoever asks also finds out what nobody else looks for while nothing is asked of us: a silence, a clock
    /// that cannot be trusted, a sleep, and a call that hangs.
    pub fn stop_state(&self) -> StopState {
        let shared = &self.shared;
        // Asking the captures takes time. A stop that comes meanwhile counts for this answer, and so does a
        // silence that got too long meanwhile.
        shared.forget_settled();
        shared.look_after();
        #[cfg(test)]
        shared.reached(Point::AfterLooking);
        if !shared.stop.is_requested() {
            return StopState::Running;
        }
        shared.forget_settled();
        let state = shared.state();
        let quiet = state.running.is_none()
            && state.queue.is_empty()
            && state.pending.is_empty()
            && state.tasks.is_empty();
        let cut = state.opening == 0 && state.screens.is_empty();
        let known = !state.broken && !shared.stop.unconfirmed();
        if quiet && cut && known && shared.stop.is_requested() {
            StopState::Complete
        } else {
            StopState::Unconfirmed
        }
    }

    /// Stops everything and can do nothing else. The place that receives the stop is still the only one that
    /// gives a sign of life.
    pub fn stop_handle(&self) -> StopHandle {
        StopHandle {
            shared: self.shared.clone(),
        }
    }

    /// The first thing that stopped everything, as far as it was noticed. This only reads:
    /// [`Control::stop_state`] is what looks at the time.
    pub fn stop_reason(&self) -> Option<Reason> {
        self.shared.stop.is_requested().then(|| self.shared.why())
    }

    pub fn totals(&self) -> Totals {
        self.shared.state().totals
    }

    #[cfg(test)]
    pub(crate) fn hold(&self, hook: Hook) {
        assert!(self.shared.hook.set(hook).is_ok());
    }

    /// Switches on filling a body. There is no other way to do it.
    #[cfg(test)]
    pub(crate) fn open_bodies(&self) {
        let _ = self.shared.bodies.set(());
    }

    #[cfg(test)]
    pub(crate) fn is_free(&self) -> bool {
        self.shared.state().running.is_none()
    }

    /// Captures on the list, whether they run or not.
    #[cfg(test)]
    pub(crate) fn captures(&self) -> usize {
        self.shared.state().screens.len()
    }

    /// Proposals and approvals that nobody has used yet, of every task.
    #[cfg(test)]
    pub(crate) fn approvals(&self) -> usize {
        self.shared.state().pending.len()
    }

    /// Turns away the first job of this task that waits.
    #[cfg(test)]
    pub(crate) fn turn_away(&self, task: TaskId, reason: Reason) {
        let mut state = self.shared.state();
        let at = state.queue.iter().position(|job| job.task == task);
        if let Some(job) = at.and_then(|at| state.queue.remove(at)) {
            self.shared.turn_away(&mut state, job, reason);
        }
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        self.shared.halt(Reason::Stopped);
        self.shared.sweep();
    }
}

impl StopPlace {
    /// A sign of life. It has to come from the place where this thread handles its events, never from a timer
    /// or another thread: it says that a stop would be received.
    pub fn beat(&self) {
        self.shared.beat();
        if self.shared.stop.is_requested() {
            self.shared.sweep();
        }
    }

    /// Takes effect before anything else is done, and waits for nobody. The result of an input that is out
    /// already is unknown from then on, unless it was settled before.
    pub fn stop_all(&self) {
        self.shared.halt(Reason::Stopped);
        self.shared.sweep();
    }
}

impl StopHandle {
    pub fn stop_all(&self) {
        self.shared.halt(Reason::Stopped);
        self.shared.sweep();
    }
}

impl Answer {
    fn reason(self) -> Reason {
        match self {
            Self::No(reason) => reason,
            // Somebody answered a question that was not asked.
            _ => Reason::Broken,
        }
    }
}

impl Work {
    fn stage(&self) -> Stage {
        match self {
            Self::Enter(_) => Stage::Start,
            Self::Read(_) | Self::Look(_) => Stage::Reading,
            Self::MaySend(_) => Stage::Asking,
            Self::Input(input) => input.stage(),
        }
    }
}

impl Approved {
    fn stage(&self) -> Stage {
        let body = matches!(self.input, Input::FillBody { .. });
        Stage::Approved { body }
    }
}

impl Task {
    /// A task fills one body, once. It does not matter which one it was, or what became of it.
    fn once(&self, action: &Action) -> Result<(), Reason> {
        if self.wrote && matches!(action, Action::FillBody { .. }) {
            Err(Reason::OnlyOnce)
        } else {
            Ok(())
        }
    }
}

impl State {
    fn count(&mut self) -> u64 {
        self.number += 1;
        self.number
    }

    fn task(&self, id: TaskId) -> Result<&Task, Reason> {
        let task = self.tasks.iter().find(|task| task.id == id);
        task.ok_or(Reason::Ended)
    }

    fn task_mut(&mut self, id: TaskId) -> Result<&mut Task, Reason> {
        let task = self.tasks.iter_mut().find(|task| task.id == id);
        task.ok_or(Reason::Ended)
    }

    /// Takes back everything that was proposed or approved for this task and not handed over yet. The number
    /// is the one of the proposal that takes its place.
    fn withdraw(&mut self, task: TaskId) -> Result<u64, Reason> {
        self.pending.retain(|old| old.step.task != task);
        let task = self.task_mut(task)?;
        task.turns += 1;
        Ok(task.turns)
    }

    /// The task whose input is out, or may be, and has no result yet.
    fn out(&self) -> Option<TaskId> {
        let out = |r: &&Running| r.committed && !r.given_up;
        self.running.as_ref().filter(out).map(|r| r.task)
    }

    /// Tells what the task does now. After its end there is nothing more to tell.
    fn report(&mut self, id: TaskId, phase: Phase, reason: Option<Reason>, ended: bool) {
        let Ok(task) = self.task_mut(id) else {
            return;
        };
        task.revision += 1;
        let report = Report {
            task: id,
            revision: task.revision,
            phase,
            reason,
            sent: task.sent,
            ended,
        };
        if ended {
            self.tasks.retain(|task| task.id != id);
            self.pending.retain(|p| p.step.task != id);
            self.decline(id, Reason::Ended);
        }
        // Nobody has to listen.
        let _ = self.reports.send(report);
    }

    /// Answers what still waits for this task. It never ran.
    fn decline(&mut self, task: TaskId, reason: Reason) {
        let (out, stay) = take(&mut self.queue)
            .into_iter()
            .partition(|job| job.task == task);
        self.queue = stay;
        let out: VecDeque<Job> = out;
        for job in out {
            if matches!(job.work, Work::Input(_)) {
                self.totals.not_sent += 1;
            }
            let _ = job.answer.send(Answer::No(reason));
        }
    }

    /// The next job. An approved input goes first, because its approval gets old, but not before the person at
    /// the Mac was quiet for long enough. Otherwise it is first come, first served.
    fn pick(&mut self, now: u64) -> Option<Job> {
        let ready = |job: &Job| match &job.work {
            Work::Input(input) => now - input.agreed.at > IDLE,
            _ => true,
        };
        let input = |job: &Job| matches!(job.work, Work::Input(_));
        let (last, sent) = self.row;
        let find =
            |fits: &dyn Fn(&Job) -> bool| self.queue.iter().position(|job| ready(job) && fits(job));
        let other = if sent >= IN_A_ROW {
            find(&|job| job.task != last)
        } else {
            None
        };
        let at = other.or_else(|| find(&input)).or_else(|| find(&|_| true))?;
        let job = self.queue.remove(at)?;
        if job.task != last {
            self.row = (job.task, 0);
        }
        if input(&job) {
            self.row.1 += 1;
        }
        Some(job)
    }

    /// After an input, whatever was read in this app before is old, for every task.
    fn forget(&mut self, task: TaskId, pid: i32) {
        for task in &mut self.tasks {
            task.seen.retain(|s| s.observation.window.pid != pid);
        }
        let old = |p: &Pending| p.window.pid == pid;
        let others: Vec<TaskId> = self
            .pending
            .iter()
            .filter(|p| old(p))
            .map(|p| p.step.task)
            .collect();
        self.pending.retain(|p| !old(p));
        for other in others {
            if other != task {
                self.report(other, Phase::Thinking, Some(Reason::Stale), false);
            }
        }
    }

    /// The result of an input that went out.
    fn settle(&mut self, task: TaskId, outcome: Outcome) {
        let (count, unknown) = match outcome {
            Outcome::Confirmed => (&mut self.totals.confirmed, None),
            Outcome::NoEffect => (&mut self.totals.no_effect, Some(Reason::NoEffect)),
            Outcome::Unknown | Outcome::NotSent(_) => {
                (&mut self.totals.unknown, Some(Reason::Unknown))
            }
        };
        *count += 1;
        let cancelled = self.task(task).ok().and_then(|task| task.cancelled);
        if unknown.is_some() {
            self.report(task, Phase::Unknown, unknown, true);
        } else if cancelled.is_some() {
            self.report(task, Phase::Stopped, cancelled, true);
        } else {
            self.report(task, Phase::Finished, None, false);
        }
    }
}

/// Stop, time and waiting.
impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| {
            // Somebody panicked halfway through a change.
            self.halt(Reason::Broken);
            let mut state = poisoned.into_inner();
            state.broken = true;
            state
        })
    }

    /// Stops every task for good. It takes no lock.
    fn halt(&self, reason: Reason) {
        if !self.stop.is_requested() {
            let _ = self.why.set(reason);
        }
        self.stop.request();
    }

    /// What is wrong with our own permission is not the matter of one job. It stops everything right where it
    /// is noticed, because nobody may be waiting for the answer of this job any more.
    fn noticed(&self, reason: Reason) -> Reason {
        if matches!(reason, Reason::PermissionLost | Reason::PermissionLate) {
            self.halt(reason);
        }
        reason
    }

    fn why(&self) -> Reason {
        self.why.get().copied().unwrap_or(Reason::Stopped)
    }

    /// The time. A clock that cannot be read or goes back stops everything, and so does a sleep: nobody knows
    /// what happened in between.
    fn clock(&self) -> Result<u64, Reason> {
        self.tick(&mut self.time())
    }

    fn time(&self) -> MutexGuard<'_, Time> {
        self.time.lock().unwrap_or_else(|poisoned| {
            self.halt(Reason::Broken);
            poisoned.into_inner()
        })
    }

    fn tick(&self, time: &mut Time) -> Result<u64, Reason> {
        let reason = match self.host.now() {
            Some(now) if now >= time.last => {
                time.last = now;
                if time.sleeps.is_some() && self.host.sleeps() == time.sleeps {
                    return Ok(now);
                }
                Reason::Slept
            }
            _ => Reason::Clock,
        };
        self.halt(reason);
        Err(reason)
    }

    /// The time, if the thread that receives the stop was heard from just now. If it fell silent, everything
    /// stops, and it does not go on by itself.
    fn pulse(&self) -> Result<u64, Reason> {
        let mut time = self.time();
        let now = self.tick(&mut time)?;
        match time.beat {
            Some((at, _)) if now - at < SIGNAL => Ok(now),
            Some(_) => {
                self.halt(Reason::SignalLost);
                Err(Reason::SignalLost)
            }
            None => Err(Reason::NoSignal),
        }
    }

    fn beat(&self) {
        let mut time = self.time();
        let Ok(now) = self.tick(&mut time) else {
            return;
        };
        let here = thread::current().id();
        match time.beat {
            None => time.beat = Some((now, here)),
            Some((at, place)) if place == here => {
                if now - at < SIGNAL {
                    time.beat = Some((now, here));
                } else {
                    self.halt(Reason::SignalLost);
                }
            }
            // Another thread says nothing about the one that receives the stop.
            Some(_) => {}
        }
    }

    /// The time, if nothing has stopped us.
    fn alive(&self) -> Result<u64, Reason> {
        let now = self.pulse()?;
        if self.stop.is_requested() {
            Err(self.why())
        } else {
            Ok(now)
        }
    }

    /// Puts a job into the line and waits for the answer. `make` checks and takes what the job needs, and the
    /// job is in the line before anybody else can change something.
    fn ask(
        &self,
        task: TaskId,
        stage: Stage,
        make: impl FnOnce(&mut State, u64) -> Result<Work, Reason>,
    ) -> Answer {
        let (answer, waiting) = channel();
        {
            let mut state = self.state();
            let work = self.alive().and_then(|now| {
                state.task(task)?;
                make(&mut state, now)
            });
            match work {
                Ok(work) => {
                    match stage {
                        Stage::Start | Stage::Asking => {}
                        Stage::Reading => state.report(task, Phase::Reading, None, false),
                        Stage::Approved { .. } => {
                            state.report(task, Phase::WaitingTurn, None, false)
                        }
                    }
                    state.queue.push_back(Job { task, work, answer });
                }
                Err(reason) => {
                    self.refuse(&mut state, task, stage, reason);
                    let _ = answer.send(Answer::No(reason));
                }
            }
        }
        self.sweep();
        loop {
            match waiting.recv_timeout(POLL) {
                Ok(answer) => return answer,
                Err(RecvTimeoutError::Timeout) => {
                    #[cfg(test)]
                    self.reached(Point::BeforeLooking);
                    self.look_after();
                }
                Err(RecvTimeoutError::Disconnected) => {
                    self.halt(Reason::Broken);
                    return Answer::Done(Outcome::Unknown);
                }
            }
        }
    }

    /// Something of a proposal is decided. If it goes wrong, the proposal is gone.
    fn decide<T>(
        &self,
        id: ProposalId,
        change: impl FnOnce(&mut Pending, u64, u64) -> Result<T, Reason>,
    ) -> Result<T, Reason> {
        let mut state = self.state();
        let fits = |p: &Pending| p.id == id.0 && p.approved.is_none();
        let result = match state.pending.iter().position(fits) {
            Some(at) => {
                let number = state.count();
                let result = self
                    .alive()
                    .and_then(|now| change(&mut state.pending[at], now, number));
                if let Err(reason) = &result {
                    let task = state.pending.remove(at).step.task;
                    self.refuse(&mut state, task, Stage::Reading, *reason);
                }
                result
            }
            None => Err(Reason::NoApproval),
        };
        drop(state);
        self.sweep();
        result
    }

    /// Every refusal goes through here: it stops everything, ends the task or only drops this step.
    fn refuse(&self, state: &mut State, task: TaskId, stage: Stage, reason: Reason) {
        let scope = reason.scope(stage);
        if scope == Scope::All {
            self.halt(reason);
        }
        let ended = scope != Scope::Step;
        let phase = match stage {
            Stage::Start => Phase::Unavailable,
            // Whoever asked hears no, and that is all.
            Stage::Asking => return,
            Stage::Reading if !ended => Phase::Thinking,
            Stage::Reading if reason.leaves_unknown() => Phase::Unknown,
            Stage::Reading => Phase::Stopped,
            Stage::Approved { .. } => {
                state.totals.not_sent += 1;
                Phase::Stopped
            }
        };
        // While an input of the task is out, only its result says how the task ends. Whoever asked is told.
        if state.out() != Some(task) {
            state.report(task, phase, Some(reason), ended);
        } else if scope == Scope::Task {
            self.end(state, task, reason);
        }
    }

    /// Ends one task. An input that may be out already is still looked after.
    fn end(&self, state: &mut State, task: TaskId, reason: Reason) -> Cancel {
        state.decline(task, reason);
        state.pending.retain(|p| p.step.task != task);
        let running = state
            .running
            .as_ref()
            .filter(|r| r.task == task && !r.given_up);
        if let Some(running) = running {
            if running.committed {
                if let Ok(task) = state.task_mut(task) {
                    task.cancelled.get_or_insert(reason);
                }
                return Cancel::Checking;
            }
            self.give_up(state, reason);
        }
        state.report(task, Phase::Stopped, Some(reason), true);
        Cancel::Ended
    }

    /// Answers the running job although its call is not back. Nothing was sent, and nothing will be.
    fn give_up(&self, state: &mut State, reason: Reason) {
        let Some(running) = state.running.as_mut().filter(|r| !r.given_up) else {
            return;
        };
        running.given_up = true;
        let (task, stage, answer) = (running.task, running.stage, running.answer.clone());
        self.refuse(state, task, stage, reason);
        let _ = answer.send(Answer::No(reason));
    }

    /// Answers the running input although nobody knows what became of it.
    fn lose(&self, state: &mut State) {
        let Some(running) = state.running.as_mut().filter(|r| !r.given_up) else {
            return;
        };
        running.given_up = true;
        let (task, sent, answer) = (running.task, running.sent, running.answer.clone());
        self.halt(Reason::Unknown);
        if let (false, Ok(task)) = (sent, state.task_mut(task)) {
            task.sent += 1;
        }
        state.settle(task, Outcome::Unknown);
        let _ = answer.send(Answer::Done(Outcome::Unknown));
    }

    /// Time also passes while nothing comes back.
    fn look_after(&self) {
        let mut state = self.state();
        match self.clock() {
            Ok(now) => {
                let _ = self.pulse();
                self.overdue(&mut state, now);
            }
            // Without a clock nobody can say when an input is over.
            Err(_) => {
                if state.running.as_ref().is_some_and(|r| r.committed) {
                    self.lose(&mut state);
                }
            }
        }
        drop(state);
        self.sweep();
    }

    fn overdue(&self, state: &mut State, now: u64) {
        let running = state.running.as_ref().filter(|r| now - r.since >= STUCK);
        if let Some(running) = running {
            if running.committed {
                self.lose(state);
            } else {
                let reason = match (running.asking, state.trusted, running.stage) {
                    (true, true, _) => Reason::PermissionLate,
                    (true, false, _) => Reason::NoPermission,
                    (false, _, Stage::Approved { .. }) => Reason::Late,
                    (false, ..) => Reason::NotRead,
                };
                // Also if the job was given up long ago.
                let reason = self.noticed(reason);
                self.give_up(state, reason);
            }
            // The call may hang for as long as it likes. Nothing gets past it, so nobody waits for it.
            while let Some(job) = state.queue.pop_front() {
                let reason = if matches!(job.work, Work::Input(_)) {
                    Reason::Late
                } else {
                    Reason::NotRead
                };
                self.turn_away(state, job, reason);
            }
        }
        let old = |job: &Job| match &job.work {
            Work::Input(input) => now - input.agreed.at >= APPROVAL,
            _ => false,
        };
        while let Some(at) = state.queue.iter().position(old) {
            if let Some(job) = state.queue.remove(at) {
                self.turn_away(state, job, Reason::Expired);
            }
        }
    }

    /// Refuses a job that is no longer in the line.
    fn turn_away(&self, state: &mut State, job: Job, reason: Reason) {
        self.refuse(state, job.task, job.work.stage(), reason);
        let _ = job.answer.send(Answer::No(reason));
    }

    /// After a stop nothing waits any more, nothing is remembered, and every task ends. Captures end with
    /// their task.
    fn sweep(&self) {
        let mut state = self.state();
        let stopped = self.stop.is_requested();
        if stopped {
            // Only an input that may be out already is still looked after.
            let out = state.out();
            if out.is_none() {
                self.give_up(&mut state, self.why());
            }
            let tasks: Vec<TaskId> = state.tasks.iter().map(|task| task.id).collect();
            for task in tasks {
                state.decline(task, Reason::Stopped);
                if Some(task) != out {
                    state.report(task, Phase::Stopped, Some(Reason::Stopped), true);
                }
            }
            state.pending.clear();
        }
        let State { tasks, screens, .. } = &mut *state;
        let mut cut = Vec::new();
        for watched in screens {
            let needed = !stopped && tasks.iter().any(|task| task.id == watched.task);
            if !needed && !watched.cancelled {
                watched.cancelled = true;
                cut.push(watched.screen.clone());
            }
        }
        drop(state);
        self.changed.notify_all();
        for screen in cut {
            screen.cancel();
        }
    }

    /// A capture that was cut stays on the list until macOS confirms that it no longer runs. One for a picture
    /// leaves it as soon as it is over. One for inputs waits for the end of its task: without it an older one
    /// of the same window would be the latest again.
    fn forget_settled(&self) {
        let screens = self
            .state()
            .screens
            .iter()
            .map(|w| w.screen.clone())
            .collect::<Vec<_>>();
        let settled: Vec<_> = screens
            .into_iter()
            .filter(|screen| screen.is_settled())
            .collect();
        let over = |w: &Watched| {
            (w.cancelled || w.purpose == Purpose::Picture)
                && settled.iter().any(|s| Arc::ptr_eq(s, &w.screen))
        };
        self.state().screens.retain(|w| !over(w));
    }
}

/// The one thread that talks to macOS.
impl Shared {
    fn work(&self, os: &mut impl Os, gate: &mut impl Gate) {
        while let Some((task, work)) = self.take_job() {
            match work {
                Work::Enter(windows) => {
                    let result = self.enter(os, &windows);
                    self.close(result, |state, ()| {
                        state.report(task, Phase::Thinking, None, false);
                        Ok(Answer::Entered)
                    });
                }
                Work::Read(window) => {
                    let result = self.read(os, &window, false);
                    self.close(result, |state, (list, app, since)| {
                        let seen = Observation {
                            number: state.count(),
                            window,
                            app,
                            elements: list.elements,
                            truncated: list.truncated,
                        };
                        let known = &mut state.task_mut(task)?.seen;
                        known.retain(|old| old.observation.window != seen.window);
                        known.push(Seen {
                            observation: seen.clone(),
                            kept: list.kept,
                            since,
                        });
                        let old = |p: &Pending| p.step.task == task && p.window == seen.window;
                        state.pending.retain(|p| !old(p));
                        state.report(task, Phase::Thinking, None, false);
                        Ok(Answer::Seen(seen))
                    });
                }
                Work::MaySend(number) => {
                    let result = self.sendable(os, task, number);
                    #[cfg(test)]
                    self.reached(Point::BeforeAnswer);
                    self.close(result, |state, ()| {
                        // The stop is on before it has the state, so the task may still be here.
                        self.alive()?;
                        state.task(task)?;
                        Ok(Answer::Sendable)
                    });
                }
                Work::Look(wish) => {
                    let result = self.consider(os, &wish);
                    self.close(result, |state, (look, app, read_at)| {
                        // Another call may have asked for the next one in the meantime.
                        if state.task(task)?.turns != wish.turn {
                            return Err(Reason::Stale);
                        }
                        let frame = look.frame.ok_or(Reason::NotRead)?;
                        let place = look.place.ok_or(Reason::PlaceUnknown)?;
                        let Wish {
                            step,
                            seen: Observation { window, .. },
                            input,
                            role,
                            name,
                            ..
                        } = *wish;
                        let id = state.count();
                        let proposal = Proposal {
                            id: ProposalId(id),
                            task,
                            window: window.clone(),
                            app,
                            role,
                            name,
                            place,
                            frame,
                            input: input.clone(),
                            way: step.action.way(),
                        };
                        state.pending.push(Pending {
                            id,
                            step,
                            window,
                            input,
                            look,
                            read_at,
                            displayed: None,
                            approved: None,
                        });
                        state.report(task, Phase::WaitingApproval, None, false);
                        Ok(Answer::Asked(Box::new(proposal)))
                    });
                }
                Work::Input(input) => match self.send(os, gate, &input) {
                    Ok((permit, outcome)) => self.conclude(gate, &input, permit, outcome),
                    Err(reason) => self.close(Err(reason), |_, answer| Ok(answer)),
                },
            }
            self.look_after();
        }
    }

    fn take_job(&self) -> Option<(TaskId, Work)> {
        let mut state = self.state();
        loop {
            if self.stop.is_requested() {
                return None;
            }
            let since = self.clock().ok()?;
            if let Some(Job { task, work, answer }) = state.pick(since) {
                state.running = Some(Running {
                    task,
                    stage: work.stage(),
                    since,
                    asking: false,
                    committed: false,
                    sent: false,
                    given_up: false,
                    answer,
                });
                return Some((task, work));
            }
            state = if state.queue.is_empty() {
                self.changed
                    .wait(state)
                    .unwrap_or_else(PoisonError::into_inner)
            } else {
                let wait = self.changed.wait_timeout(state, POLL);
                wait.unwrap_or_else(PoisonError::into_inner).0
            };
        }
    }

    /// Ends the running job, except for an input that went out.
    fn close<T>(
        &self,
        result: Result<T, Reason>,
        done: impl FnOnce(&mut State, T) -> Result<Answer, Reason>,
    ) {
        let mut state = self.state();
        let Some(running) = state.running.take() else {
            return;
        };
        if running.given_up {
            return;
        }
        let answer = match result.and_then(|value| done(&mut state, value)) {
            Ok(answer) => answer,
            Err(reason) => {
                self.refuse(&mut state, running.task, running.stage, reason);
                Answer::No(reason)
            }
        };
        let _ = running.answer.send(answer);
    }

    /// The thread ends here, and it never comes back.
    fn break_down(&self) {
        // The place for an input may have stopped everything already, on its way out.
        let _ = self.why.set(Reason::Broken);
        self.stop.request();
        let mut state = self.state();
        state.broken = true;
        if state.running.as_ref().is_some_and(|r| r.committed) {
            self.lose(&mut state);
        } else {
            self.give_up(&mut state, Reason::Broken);
        }
        state.running = None;
        drop(state);
        self.sweep();
    }

    /// Between two calls: whether anybody still wants this job.
    fn go_on(&self) -> Result<(), Reason> {
        let mut state = self.state();
        let now = self.alive()?;
        self.overdue(&mut state, now);
        if state.running.as_ref().is_some_and(|r| !r.given_up) {
            Ok(())
        } else {
            // It has its answer already, and this one is thrown away.
            Err(Reason::Cancelled)
        }
    }

    /// Asked before every reading. Once it was there, a permission that is gone or unknown stops everything,
    /// also when this job was cancelled meanwhile.
    fn permission(&self, os: &mut impl Os) -> Result<(), Reason> {
        let asking = |state: &mut State, asking| {
            if let Some(running) = &mut state.running {
                running.asking = asking;
            }
        };
        asking(&mut self.state(), true);
        let trusted = os.trusted();
        let mut state = self.state();
        if let Ok(now) = self.clock() {
            self.overdue(&mut state, now);
        }
        asking(&mut state, false);
        if trusted == Some(true) {
            state.trusted = true;
            Ok(())
        } else if state.trusted {
            Err(self.noticed(Reason::PermissionLost))
        } else {
            Err(Reason::NoPermission)
        }
    }

    /// Whether the window still belongs to the same run of the same program, and whether that one may be
    /// touched at all.
    fn identify(
        &self,
        os: &mut impl Os,
        window: &WindowRef,
        for_input: bool,
    ) -> Result<&'static KnownApp, Reason> {
        let owner = os.identify(window.pid).ok_or(Reason::NotIdentified)?;
        let same = (owner.pid, owner.started, &owner.bundle_id)
            == (window.pid, window.started, &window.bundle_id);
        if !same {
            return Err(Reason::NotIdentified);
        }
        let rule = judge(&owner.bundle_id, &owner.program, owner.ours);
        let row = row_of(&owner.bundle_id, &owner.program);
        admit(rule, row, for_input)
    }

    fn enter(&self, os: &mut impl Os, windows: &[WindowRef]) -> Result<(), Reason> {
        for window in windows {
            self.go_on()?;
            self.permission(os)?;
            self.go_on()?;
            self.identify(os, window, false)?;
        }
        self.go_on()
    }

    /// The list of a window, its app, and when this began: before anything was asked. It changes nothing here,
    /// so whoever calls it decides what becomes of the list.
    fn read(
        &self,
        os: &mut impl Os,
        window: &WindowRef,
        for_input: bool,
    ) -> Result<(List, &'static KnownApp, u64), Reason> {
        self.go_on()?;
        let start = self.clock()?;
        self.permission(os)?;
        self.go_on()?;
        self.identify(os, window, for_input)?;
        self.go_on()?;
        let reading = os.read(window);
        let reading = reading.map_err(|error| self.noticed(error.into()))?;
        self.go_on()?;
        let app = self.identify(os, window, for_input)?;
        self.go_on()?;
        facts::only(&reading.windows, window)?;
        Ok((facts::clean(reading), app, start))
    }

    /// Whether the observation may leave the Mac. The app and the secure input are asked anew every time, and
    /// the secure input comes last. Nothing of the answers is kept.
    fn sendable(&self, os: &mut impl Os, task: TaskId, number: u64) -> Result<(), Reason> {
        let window = {
            let state = self.state();
            let seen = &state.task(task)?.seen;
            let seen = seen.iter().find(|seen| seen.observation.number == number);
            let Seen {
                observation, kept, ..
            } = seen.ok_or(Reason::Stale)?;
            if !facts::sendable(observation, kept) {
                return Err(Reason::Stale);
            }
            observation.window.clone()
        };
        self.go_on()?;
        self.identify(os, &window, true)?;
        self.go_on()?;
        let secure_input = os.secure_input();
        self.go_on()?;
        if secure_input == Some(false) {
            Ok(())
        } else {
            Err(Reason::SecureInput)
        }
    }

    fn consider(
        &self,
        os: &mut impl Os,
        wish: &Wish,
    ) -> Result<(Look, &'static KnownApp, u64), Reason> {
        self.current(&wish.step)?;
        // The step was chosen from a whole list. The target alone does not show that this is still the same
        // dialog. The new list is only compared: it gets no number, and nothing keeps it.
        let window = &wish.seen.window;
        let (now, _, start) = self.read(os, window, true)?;
        if !facts::unchanged(&wish.seen, &now.elements, now.truncated, wish.step.element) {
            return Err(Reason::Stale);
        }
        // What only shows something may say what the target is for: the question above two buttons.
        if !wish.kept.same_words(&now.kept) {
            return Err(Reason::Stale);
        }
        let (look, app) = self.look(os, &wish.step, window, &wish.input, None, start)?;
        if (look.role, look.name.as_ref()) != (Some(wish.role), Some(&wish.name)) {
            return Err(Reason::Stale);
        }
        if let Input::FillBody { .. } = wish.input {
            // Nothing was approved yet, so it is only about this moment.
            let since = self.clock()?;
            let composed = self.heard(since, || os.composed(wish.step.element, since));
            self.go_on()?;
            if composed != Some(false) || self.clock()? - since >= BUDGET {
                return Err(Reason::Composing);
            }
        }
        Ok((look, app, start))
    }

    /// Whether the observation is still the latest one, and the task may still do this at all.
    fn current(&self, step: &Step) -> Result<(), Reason> {
        let state = self.state();
        let task = state.task(step.task)?;
        task.once(&step.action)?;
        if task.seen.iter().any(|seen| seen.is_for(step)) {
            Ok(())
        } else {
            Err(Reason::Stale)
        }
    }

    /// Permission, process, target, person, in this order: for a proposal, and again right before the input.
    fn look(
        &self,
        os: &mut impl Os,
        step: &Step,
        window: &WindowRef,
        input: &Input,
        agreed: Option<&Agreed>,
        start: u64,
    ) -> Result<(Look, &'static KnownApp), Reason> {
        self.go_on()?;
        let in_time = |late: Reason| match agreed {
            Some(_) if self.clock()? - start >= BUDGET => Err(late),
            _ => Ok(()),
        };
        in_time(Reason::Late)?;
        self.permission(os)?;
        // With the answer about the permission it is worse: this one stops everything.
        in_time(Reason::PermissionLate)?;
        self.go_on()?;
        self.identify(os, window, true)?;
        self.go_on()?;
        let look = os.look(window, step.element);
        let look = look.map_err(|error| self.noticed(error.into()))?;
        // Also if this job was given up by now: the next one has to notice when the record goes back.
        let person = {
            let mut state = self.state();
            let before = state.person;
            state.person = before.max(look.user.last);
            before
        };
        self.go_on()?;
        let app = self.identify(os, window, true)?;
        self.go_on()?;

        let now = self.clock()?;
        look.check(window, input, now, person, agreed)?;
        self.watched(step.task, window)?;
        Ok((look, app))
    }

    /// A task that watches its windows sends nothing into one that it cannot see.
    fn watched(&self, task: TaskId, window: &WindowRef) -> Result<(), Reason> {
        let screen = {
            let state = self.state();
            if !state.task(task)?.uses_screen {
                return Ok(());
            }
            let mut latest = state.screens.iter().rev();
            let latest = latest
                .find(|w| w.purpose == Purpose::Inputs && w.task == task && w.window == *window);
            latest.map(|w| w.screen.clone())
        };
        if screen.is_some_and(|screen| screen.is_observable()) {
            Ok(())
        } else {
            Err(Reason::NotObservable)
        }
    }

    /// The only way to an input. An error means that nothing was sent. The place comes back together with the
    /// result, because it is not free before the result is known.
    fn send(
        &self,
        os: &mut impl Os,
        gate: &mut impl Gate,
        job: &Approved,
    ) -> Result<(Permit<'_>, Outcome), Reason> {
        self.current(&job.step)?;
        self.go_on()?;
        // An app that is left alone does not even take the place.
        self.identify(os, &job.window, true)?;
        self.alive()?;
        let number = self.state().count();
        let Some(permit) = self.stop.try_acquire(number) else {
            return Err(if self.stop.is_requested() {
                self.why()
            } else {
                Reason::Busy
            });
        };
        #[cfg(test)]
        self.reached(Point::AfterSlot);
        let (before, now) = match self.begin(os, gate, job, &permit) {
            Ok(ready) => ready,
            Err((reason, begun)) => {
                // What stops everything is in force before the mark ends, and the mark has ended before the
                // place is free again.
                if reason.scope(job.stage()) == Scope::All {
                    self.halt(reason);
                }
                if begun && gate.end(Mark::NotSent).is_err() {
                    self.halt(Reason::MarkBroken);
                }
                permit.finish();
                return Err(reason);
            }
        };
        // It is dispatched. Nothing may come between that and this call but the end of the lock.
        let result = os.send(job.step.element, &job.input);
        self.sent();
        let outcome = match result {
            Ok(()) => self.confirm(os, job, &before, now + CONFIRM),
            Err(error) => {
                self.noticed(error.into());
                Outcome::Unknown
            }
        };
        Ok((permit, outcome))
    }

    /// Everything between taking the place and the input: the mark on the disk first, then every check anew. An
    /// error comes with whether the mark has begun. If that is not certain, nothing more is written.
    fn begin(
        &self,
        os: &mut impl Os,
        gate: &mut impl Gate,
        job: &Approved,
        permit: &Permit<'_>,
    ) -> Result<(Look, u64), (Reason, bool)> {
        let broken = |NotSure| (Reason::MarkBroken, false);
        gate.still_ours().map_err(broken)?;
        gate.begin().map_err(broken)?;
        // The file may be another one by now, and nothing is written into that.
        gate.still_ours().map_err(broken)?;
        let begun = |reason| (reason, true);
        let start = self.alive().map_err(begun)?;
        let before = self.ready(os, job, start).map_err(begun)?;
        let now = self.commit(permit, job, start).map_err(begun)?;
        Ok((before, now))
    }

    /// Asks one thing about the person at the Mac. Without an answer about exactly this time it is `None`.
    fn heard(&self, since: u64, ask: impl FnOnce() -> Result<Heard, OsError>) -> Option<bool> {
        let asked = self.clock().ok()?;
        let heard = ask().map_err(|error| self.noticed(error.into())).ok()?;
        heard.about(since, asked, self.clock().ok()?)
    }

    /// Only for a body: nobody typed, clicked or put a letter together since the approval. An earlier answer
    /// does not count, so this comes after every reading of the body. `go_on` is asked after each call.
    fn quiet(
        &self,
        os: &mut impl Os,
        job: &Approved,
        go_on: impl Fn() -> Result<(), Reason>,
    ) -> Result<(), Reason> {
        if !matches!(job.input, Input::FillBody { .. }) {
            return Ok(());
        }
        let since = job.agreed.at;
        let composed = self.heard(since, || os.composed(job.step.element, since));
        go_on()?;
        let touched = self.heard(since, || os.touched(since));
        go_on()?;
        facts::undisturbed(&[composed, touched])
    }

    /// Every look at the Mac between the start mark and the input. It returns the state before the input.
    fn ready(&self, os: &mut impl Os, job: &Approved, start: u64) -> Result<Look, Reason> {
        let agreed = Some(&job.agreed);
        let (look, _) = self.look(os, &job.step, &job.window, &job.input, agreed, start)?;
        self.quiet(os, job, || self.go_on())?;
        #[cfg(test)]
        self.reached(Point::AfterChecks);
        Ok(look)
    }

    /// The last decision, in this order: cancel, signal, budget, age of the approval, stop. It takes only
    /// values that are in memory already, and all of it happens under one lock: a cancel comes before it, and
    /// nothing goes out, or after it. It returns the time.
    fn commit(&self, permit: &Permit<'_>, job: &Approved, start: u64) -> Result<u64, Reason> {
        #[cfg(test)]
        self.reached(Point::BeforeDispatch);
        let mut state = self.state();
        let Some(running) = state.running.as_mut().filter(|r| !r.given_up) else {
            return Err(Reason::Cancelled);
        };
        let now = self.pulse()?;
        if now - start >= BUDGET {
            return Err(Reason::Late);
        }
        if now - job.agreed.at >= APPROVAL {
            return Err(Reason::Expired);
        }
        if !permit.dispatch() {
            return Err(self.why());
        }
        (running.committed, running.since) = (true, now);
        if let (Input::FillBody { .. }, Ok(task)) = (&job.input, state.task_mut(job.step.task)) {
            task.wrote = true;
        }
        Ok(now)
    }

    fn sent(&self) {
        let mut state = self.state();
        let Some(running) = state.running.as_mut().filter(|r| !r.given_up) else {
            return;
        };
        running.sent = true;
        let task = running.task;
        if let Ok(task) = state.task_mut(task) {
            task.sent += 1;
        }
        state.report(task, Phase::Sending, None, false);
        state.report(task, Phase::Checking, None, false);
    }

    /// Looks for the one change that was fixed before the input. That macOS took the input proves nothing.
    fn confirm(&self, os: &mut impl Os, job: &Approved, before: &Look, limit: u64) -> Outcome {
        // A body needs two readings: one that shows the change, and a later one that began after this and shows
        // it as well. Every other input counts as soon as the change is there.
        let settled = match job.input {
            Input::FillBody { .. } => self.clock().map(|now| Some(now + SETTLE)),
            _ => Ok(None),
        };
        let Ok(settled) = settled else {
            return Outcome::Unknown;
        };
        // When this reading began, and whether an earlier one showed the change.
        let (mut asked, mut seen) = (0, false);
        loop {
            let look = self.permission(os).and_then(|()| {
                let look = os.look(&job.window, job.step.element);
                let look = look.map_err(|error| self.noticed(error.into()))?;
                self.quiet(os, job, || Ok(()))?;
                Ok(look)
            });
            let Ok(after) = look else {
                return Outcome::Unknown;
            };
            // An answer that comes too late proves nothing either.
            match self.clock() {
                Ok(now) if now < limit => {}
                _ => return Outcome::Unknown,
            }
            match facts::verdict(&job.input, before, &after) {
                Some(Outcome::Confirmed) if settled.is_some_and(|at| !seen || asked < at) => {
                    seen = true;
                }
                Some(outcome) => return outcome,
                // The change was there, and it is gone again.
                None if seen => return Outcome::Unknown,
                None => {}
            }
            // Without the signal nothing new goes out. This one is still looked after.
            let _ = self.pulse();
            self.host.pause(PAUSE);
            match self.clock() {
                Ok(now) if now < limit => asked = now,
                Ok(_) if !seen => return Outcome::NoEffect,
                _ => return Outcome::Unknown,
            }
        }
    }

    /// Only an input that is confirmed, also on the disk, while nothing has stopped us frees the place.
    /// Anything else stops every task for good, and its mark stays open.
    fn conclude(&self, gate: &mut impl Gate, job: &Approved, permit: Permit<'_>, outcome: Outcome) {
        #[cfg(test)]
        self.reached(Point::BeforeResult);
        let wanted = outcome == Outcome::Confirmed && self.go_on().is_ok();
        // This can take long, so a stop, a cancel and every question about the state get through meanwhile.
        let marked = wanted && gate.end(Mark::Confirmed).is_ok();
        if wanted && !marked {
            self.halt(Reason::MarkBroken);
        }
        let mut state = self.state();
        // Maybe nobody was there to see that it took too long.
        if let Ok(now) = self.clock() {
            self.overdue(&mut state, now);
        }
        let in_time = state.running.as_ref().is_some_and(|r| !r.given_up);
        // Asked anew, and only after the mark: a silence, a sleep and a broken clock show only when somebody
        // asks. After a stop nobody says any more what the input did, and not that it did nothing either. The
        // end of this task alone changes nothing here.
        let outcome = match outcome {
            _ if self.alive().is_err() => Outcome::Unknown,
            Outcome::Confirmed if !(marked && in_time) => Outcome::Unknown,
            known => known,
        };
        if outcome == Outcome::Confirmed {
            state.forget(job.step.task, job.window.pid);
            if let (Input::Fill { .. }, Ok(task)) = (&job.input, state.task_mut(job.step.task)) {
                task.filled.push(job.step.element);
            }
            permit.finish();
        } else {
            self.halt(if outcome == Outcome::NoEffect {
                Reason::NoEffect
            } else {
                Reason::Unknown
            });
            // Without `finish` it stays unknown, and the stop never lets go of that.
            drop(permit);
        }
        if let Some(running) = state.running.take().filter(|r| !r.given_up) {
            state.settle(running.task, outcome);
            let _ = running.answer.send(Answer::Done(outcome));
        }
    }

    /// Whether filling a body is switched on.
    #[cfg(test)]
    fn bodies(&self) -> bool {
        self.bodies.get().is_some()
    }

    #[cfg(not(test))]
    fn bodies(&self) -> bool {
        false
    }

    #[cfg(test)]
    fn reached(&self, point: Point) {
        if let Some(hook) = self.hook.get() {
            hook(point);
        }
    }
}
