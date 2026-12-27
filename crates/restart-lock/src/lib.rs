//! Single-owner memory simulation only. No I/O or dispatch API.
#![forbid(unsafe_code)]
use std::collections::{BTreeMap, BTreeSet};
mod capacity;
mod format;
mod journal;
mod owner;
mod process;
pub use capacity::*;
pub use format::ROW;
pub use journal::Mode;
use journal::*;
use owner::{Right, Seal};
pub use process::*;
#[cfg(test)]
mod tests;
#[cfg(test)]
use tests::fresh;
pub type Id = u128;
/// Upper 96 bits: the caller's random value for one run. Lower 32 bits: a count
/// inside that run. Numbers of two runs differ whenever their upper bits differ.
const GROUP: Id = !0xffff_ffff;

/// Dispatch status, not permission to retry. Only NotSent certifies non-delivery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dispatch {
    /// The Before row was definitely never attempted. Check state separately.
    NotStarted,
    NotSent(Id),
    Known(Id),
    SentUnconfirmed(Id),
    /// Before was attempted but the outcome, including call handoff or
    /// unused-right recording, could not be established.
    Unresolved(Id),
}
macro_rules! redact {($($ty:ty),*)=>{$(impl std::fmt::Debug for $ty {fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{f.write_str("[redacted]")}})*}}
redact!(
    Machine, Details, Ticket, Approval, Item, Memory, Book, Line, Event, Operation, Process, Proof,
    Clearance, Mode, Mark, Stamp
);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Pending,
    Ready,
    Review,
    Reset,
    Unavailable,
    RestartRequired,
    Stopped,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    Yes,
    No,
    Unknown,
}
#[derive(Clone, Copy)]
pub struct Safety {
    pub previous_ended: Check,
    pub released: Check,
    pub stop_ready: Check,
    pub writable: Check,
    pub readable: Check,
    pub current_format: Check,
}
impl Safety {
    fn safe(self) -> bool {
        [
            self.previous_ended,
            self.released,
            self.stop_ready,
            self.writable,
            self.readable,
            self.current_format,
        ]
        .iter()
        .all(|x| *x == Check::Yes)
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    LocalHuman,
    Web,
    Model,
    Cli,
    Setting,
    Bot,
    Remote,
    Automation,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Archive,
    Start,
    StartMark,
    Repair,
    Before,
    BeforeMark,
    Request,
    Result,
    ResultMark,
    Close,
    CloseMark,
    Copy,
    VerifyCopy,
    Swap,
    EraseMark,
    Reread,
    NoOldCopy,
    Late,
    LateMark,
    Header,
    HeaderMark,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    None,
    Crash(Step),
    Fail(Step),
    Stop(Step),
}
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cut {
    Before,
    After,
    Short,
    Full,
    Sync,
}
#[cfg(test)]
#[derive(Clone, Copy, Debug)]
enum Damage {
    MissingBook,
    MissingMark,
    Torn,
    ChangedByte,
    Backward,
    WrongBook,
    Ahead,
    Behind(u64),
    BadMark,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Unknown,
    Known,
    NotSent,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    Sleep,
    Esc,
    Button,
    Menu,
    Permission,
    Unknown,
}
#[derive(Clone, PartialEq, Eq)]
pub struct Details {
    pub process: Process,
    pub app: String,
    pub kind: u16,
    pub pieces: u32,
    pub attempted: u64,
    pub reason: Cause,
}
#[derive(Clone, PartialEq, Eq)]
pub struct Item {
    pub id: Id,
    pub run: Id,
    pub result: Outcome,
    pub details: Option<Details>,
    pub closed: bool,
    pub closed_at: Option<u64>,
    pub erased: bool,
    result_seen: bool,
    late: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Timing {
    NoStop,
    BeforeRead,
    DuringRead,
    AfterDecision,
    AfterRecord,
    Unknown,
}
#[derive(Clone, Copy, Debug)]
enum Evidence {
    BlockedBeforeCall,
    #[cfg(test)]
    CallUnknown,
    Requested {
        timing: Timing,
        no_sleep: Check,
        exact: Check,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    Target,
    Stop,
    Trust,
    Restart(StartBlock),
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Operation {
    Close(Id),
    Replace,
    Erase(Id),
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Ticket {
    run: Id,
    nonce: Id,
    op: Operation,
}
impl Ticket {
    pub fn item(self) -> Option<Id> {
        match self.op {
            Operation::Close(i) | Operation::Erase(i) => Some(i),
            _ => None,
        }
    }
}
pub struct Approval {
    run: Id,
    id: Id,
    details: Details,
    warn: bool,
    #[cfg(test)]
    fixture: Proof,
}
impl Approval {
    pub fn requires_unknown_warning(&self) -> bool {
        self.warn
    }
}
#[derive(Debug, PartialEq, Eq)]
pub enum Reply {
    Rejected,
    Closed,
    Replaced,
    Erased,
    Unchanged,
    Interrupted,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorageError {
    Full,
    Other,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Acl {
    Clear,
    Deny,
    Grant,
    Unknown,
}
#[derive(Clone)]
pub struct Facts {
    pub translation: Translation,
    pub boot: BootRead,
    pub elapsed: Tick,
    pub inventory: Check,
    pub builds: BTreeMap<u32, Check>,
    pub current: u32,
    pub signed_self: Check,
    pub lock: Check,
    pub same_path: Check,
    pub non_inherited: Check,
    pub processes: Option<usize>,
    pub product: Acl,
    pub ancestor: Acl,
    pub paths: Check,
    pub archive_read: Check,
    pub target_bound: Check,
    pub archive_id: Option<Id>,
    pub storage_error: Option<StorageError>,
    pub erase_again: Option<Proof>,
}
impl Facts {
    fn safe(&self) -> bool {
        [
            self.inventory,
            self.signed_self,
            self.lock,
            self.same_path,
            self.non_inherited,
            self.paths,
            self.archive_read,
        ]
        .iter()
        .all(|x| *x == Check::Yes)
            && self.current != 0
            && self.builds.get(&self.current) == Some(&Check::Yes)
            && self.builds.values().all(|x| *x == Check::Yes)
            && self.processes == Some(1)
            && self.product == Acl::Clear
            && matches!(self.ancestor, Acl::Clear | Acl::Deny)
    }
}
#[cfg_attr(test, derive(Clone))]
pub struct Machine {
    mem: Memory,
    session: Option<Session>,
    groups: BTreeSet<Id>,
    limit: Limit,
    pub facts: Facts,
    pub failure: Option<StorageError>,
    pub replacement_architecture: Option<ArchitectureBlock>,
    #[cfg(test)]
    trace: Vec<&'static str>,
    #[cfg(test)]
    break_trust: bool,
    #[cfg(test)]
    break_target: bool,
    #[cfg(test)]
    cut: Option<(usize, Cut)>,
}
#[derive(Clone)]
struct Session {
    id: Id,
    last: u32,
    state: State,
    ticket: Option<Ticket>,
    snapshot: Option<(Option<Book>, Option<Mark>, [Mode; 2])>,
    task: Option<Id>,
    waiting: Option<(Id, Id, Id)>,
    forbidden: BTreeSet<Id>,
    blocked: Option<Block>,
}
impl Machine {
    pub fn new(limit: Limit, facts: Facts) -> Self {
        Self {
            mem: Memory::default(),
            session: None,
            groups: BTreeSet::new(),
            limit,
            facts,
            failure: None,
            replacement_architecture: None,
            #[cfg(test)]
            trace: vec![],
            #[cfg(test)]
            break_trust: false,
            #[cfg(test)]
            break_target: false,
            #[cfg(test)]
            cut: None,
        }
    }
    /// `random` is a new 128-bit value from the system's secure generator for
    /// every call, or `None` if it could not be read. The caller reads it; this
    /// module does not call the OS. Without a usable value the run is 0 and
    /// `Unavailable`; call again with another value.
    pub fn restart_with(&mut self, random: Option<Id>) -> Id {
        let group = random.unwrap_or(0) & GROUP;
        let usable = group != 0 && self.groups.insert(group);
        let (id, last, state) = if usable {
            (group | 1, 1, State::Pending)
        } else {
            (0, u32::MAX, State::Unavailable)
        };
        self.failure = None;
        self.replacement_architecture = None;
        self.session = Some(Session {
            id,
            last,
            state,
            ticket: None,
            snapshot: None,
            task: None,
            waiting: None,
            forbidden: BTreeSet::new(),
            blocked: None,
        });
        id
    }
    /// The next number of this run. None left: no new input in this run.
    fn mint(&mut self) -> Option<Id> {
        let s = self.session.as_mut()?;
        let Some(n) = s.last.checked_add(1) else {
            self.set(State::Unavailable);
            return None;
        };
        s.last = n;
        Some(s.id & GROUP | Id::from(n))
    }
    pub fn state(&self) -> State {
        self.session.as_ref().map_or(State::Pending, |s| s.state)
    }
    fn run(&self) -> Id {
        self.session.as_ref().map_or(0, |s| s.id)
    }
    fn set(&mut self, state: State) {
        if let Some(s) = self.session.as_mut() {
            s.state = state;
            s.ticket = None;
            s.snapshot = None;
            s.task = None
        }
    }
    pub fn stop(&mut self) {
        if self.state() != State::Unavailable {
            self.set(State::Stopped)
        }
    }
    fn proceed(&mut self, f: Fault, k: Step) -> bool {
        if f == Fault::Stop(k) {
            self.stop();
            false
        } else if f == Fault::Fail(k) || f == Fault::Crash(k) {
            self.set(State::Unavailable);
            false
        } else {
            true
        }
    }
    fn trusted(&self) -> bool {
        self.facts.safe()
            && !self.mem.foreign()
            && self.mem.modes == [Mode::Ax; 2]
            && (self.state() == State::Reset
                || self.mem.book.as_ref().is_some_and(|b| {
                    b.lines.iter().filter(|l| l.header()).all(|l| {
                        l.mode == 1 && self.facts.builds.get(&l.build) == Some(&Check::Yes)
                    })
                }))
    }
    fn fits(&self) -> bool {
        self.mem
            .book
            .as_ref()
            .is_none_or(|b| b.lines.len() <= self.limit.0 / ROW)
    }
    pub fn decide(&mut self, run: Id, s: Safety, f: Fault) -> State {
        if run == 0 || run != self.run() || self.state() != State::Pending {
            return self.state();
        }
        if !s.safe()
            || !self.facts.safe()
            || !self.fits()
            || self.mem.foreign()
            || self.mem.ids().iter().any(|x| x & GROUP == run & GROUP)
            || !self.clear_temp()
        {
            self.set(State::Unavailable);
            return self.state();
        }
        let layout = self.mem.classify();
        let state = match layout {
            Layout::Unsafe => State::Unavailable,
            Layout::Lost => {
                if self.modes() {
                    State::Reset
                } else {
                    State::Unavailable
                }
            }
            Layout::First => {
                if self.start(None, f) && self.modes() {
                    State::Ready
                } else {
                    State::Unavailable
                }
            }
            Layout::Repair | Layout::Aligned => {
                if layout == Layout::Repair && (!self.proceed(f, Step::Repair) || !self.marker()) {
                    return self.state();
                }
                if !self.modes() || !self.trusted() || !self.room(0) {
                    State::Unavailable
                } else if self
                    .mem
                    .book
                    .as_ref()
                    .unwrap()
                    .scan()
                    .unwrap()
                    .values()
                    .any(Item::pending)
                {
                    State::Review
                } else {
                    State::Ready
                }
            }
        };
        if self.state() == State::Pending {
            self.set(state)
        }
        self.state()
    }
    fn start(&mut self, prev: Option<(Reference, Stamp)>, f: Fault) -> bool {
        if !self.proceed(f, Step::Start) {
            return false;
        }
        let Some(id) = self.mint() else {
            return false;
        };
        let mut b = Book { id, lines: vec![] };
        b.push(self.run(), 0, Event::Start(prev));
        self.build_header(&mut b);
        self.io("write-row", |m| m.book = Some(b))
            && self.sync_point("sync-record")
            && self.sync_point("sync-journal")
            && self.mem.book.as_ref().and_then(Book::scan).is_some()
            && self.proceed(f, Step::StartMark)
            && self.marker()
    }
    fn build_header(&self, b: &mut Book) {
        let l = b.lines.last_mut().unwrap();
        l.build = self.facts.current;
        l.seal(b.id)
    }
    fn append(&mut self, item: Id, event: Event, f: Fault, steps: (Step, Step)) -> bool {
        self.try_append(item, event, f, steps) == Some(true)
    }
    // None only before the first row I/O. Never infer no attempt from missing bytes.
    fn try_append(
        &mut self,
        item: Id,
        event: Event,
        f: Fault,
        steps: (Step, Step),
    ) -> Option<bool> {
        if !self.trusted() || !self.mem.aligned() {
            self.set(State::Unavailable);
            return None;
        }
        if !self.proceed(f, steps.0) {
            return None;
        }
        let mut b = self.mem.book.clone().unwrap();
        let header = matches!(event, Event::Header);
        b.push(self.run(), item, event);
        if header {
            self.build_header(&mut b)
        }
        if b.budget(self.run())
            .and_then(|v| v.required(0))
            .is_none_or(|n| n > self.limit.0)
        {
            self.set(State::Unavailable);
            return None;
        }
        Some(
            self.io("write-row", |m| m.book = Some(b))
                && self.sync_point("sync-record")
                && self.mem.book.as_ref().and_then(Book::scan).is_some()
                && self.proceed(f, steps.1)
                && self.marker(),
        )
    }
    pub fn items(&self) -> Option<BTreeMap<Id, Item>> {
        if matches!(
            self.state(),
            State::Unavailable | State::Pending | State::Reset
        ) || !self.mem.aligned()
        {
            return None;
        }
        self.mem.book.as_ref()?.scan()
    }
    pub fn original_count(&self) -> usize {
        self.mem.saved.len()
    }
    pub fn dismiss(&mut self) {
        if let Some(s) = self.session.as_mut() {
            s.ticket = None;
            s.snapshot = None
        }
    }
    pub fn cancel(&mut self) {
        if let Some(s) = self.session.as_mut() {
            s.task = None
        }
        self.dismiss()
    }
    fn issue(&mut self, op: Operation) -> Option<Ticket> {
        let t = Ticket {
            run: self.run(),
            nonce: self.mint()?,
            op,
        };
        let s = self.session.as_mut()?;
        s.ticket = Some(t);
        s.snapshot = Some(self.mem.original());
        Some(t)
    }
    fn next(&self) -> Option<Operation> {
        match self.state() {
            // Oldest row first. Numbers of different runs have no order.
            State::Review => {
                let items = self.items()?;
                let mut rows = self.mem.book.as_ref()?.lines.iter();
                rows.find(|l| items.get(&l.item).is_some_and(Item::pending))
                    .map(|l| Operation::Close(l.item))
            }
            State::Reset => Some(Operation::Replace),
            _ => None,
        }
    }
    pub fn show(&mut self, s: Safety) -> Option<Ticket> {
        let op = self.next()?;
        if !s.safe() || !self.trusted() {
            self.set(State::Unavailable);
            return None;
        }
        self.issue(op)
    }
    fn idle(&self) -> bool {
        self.state() == State::Ready
            && self
                .session
                .as_ref()
                .is_some_and(|s| s.task.is_none() && s.waiting.is_none())
    }
    pub fn ask_erase(&mut self, id: Id, origin: Origin, p: &Proof) -> Option<Ticket> {
        if origin != Origin::LocalHuman
            || !self.idle()
            || !self.trusted()
            || self.erase_check(id, p).is_err()
        {
            return None;
        }
        self.issue(Operation::Erase(id))
    }
    pub fn confirm(&mut self, t: Ticket, origin: Origin, s: Safety, wall: Wall, f: Fault) -> Reply {
        if origin != Origin::LocalHuman
            || self.session.as_ref().and_then(|s| s.ticket) != Some(t)
            || self.run() != t.run
        {
            return Reply::Rejected;
        }
        let snap = self.session.as_mut().unwrap().snapshot.take();
        self.dismiss();
        if snap != Some(self.mem.original()) {
            return Reply::Rejected;
        }
        if !s.safe() || !self.trusted() {
            self.set(State::Unavailable);
            return Reply::Interrupted;
        }
        if let Operation::Erase(id) = t.op {
            if !self
                .facts
                .erase_again
                .as_ref()
                .is_some_and(|p| self.erase_check(id, p).is_ok())
            {
                return Reply::Rejected;
            }
            return self.erase(id, f);
        }
        if self.next() != Some(t.op) {
            return Reply::Rejected;
        }
        match t.op {
            Operation::Close(id) => {
                if wall.0 == 0 {
                    self.set(State::Unavailable);
                    return Reply::Interrupted;
                }
                if !self.append(
                    id,
                    Event::Close(Some(wall.0)),
                    f,
                    (Step::Close, Step::CloseMark),
                ) {
                    return Reply::Interrupted;
                }
                if self.next().is_none() {
                    self.set(State::RestartRequired)
                }
                Reply::Closed
            }
            Operation::Replace => self.replace(f),
            _ => unreachable!(),
        }
    }
    fn replace(&mut self, f: Fault) -> Reply {
        let facts = &self.facts;
        self.replacement_architecture = facts.translation.check().err();
        let (Ok(()), Some(boot), Some(t), Some(id)) = (
            facts.translation.check(),
            facts.boot.get(),
            facts.elapsed.get(),
            facts.archive_id,
        ) else {
            self.set(State::Unavailable);
            return Reply::Interrupted;
        };
        let r = self.mem.moving.unwrap_or(Reference {
            archive: id,
            had_book: self.mem.book.is_some(),
            old: self.mem.mark,
        });
        if facts.storage_error.is_some()
            || !self.proceed(f, Step::Archive)
            || !self.archive(r)
            || !self.start(Some((r, Stamp(boot, t))), f)
        {
            if self.state() != State::Stopped {
                self.failure = Some(
                    self.failure
                        .or(self.facts.storage_error)
                        .unwrap_or(StorageError::Other),
                );
                self.set(State::Unavailable)
            }
            return Reply::Interrupted;
        }
        self.set(State::RestartRequired);
        Reply::Replaced
    }
    pub fn late(&mut self, id: Id, f: Fault) -> bool {
        let Some(s) = self.session.as_mut() else {
            return false;
        };
        if !s.forbidden.insert(id) {
            return false;
        }
        if s.waiting.is_some_and(|k| k.1 == id) || s.state == State::Ready {
            self.stop()
        }
        let Some(x) = self.items().and_then(|mut m| m.remove(&id)) else {
            return false;
        };
        if x.late || x.run != self.run() || x.closed {
            return false;
        }
        self.stop();
        if !self.append(id, Event::Late, f, (Step::Late, Step::LateMark)) {
            self.set(State::Unavailable);
            return false;
        }
        true
    }
    pub fn begin(
        &mut self,
        origin: Origin,
        observed: bool,
        details: Details,
        p: &Proof,
    ) -> Option<Approval> {
        if origin != Origin::LocalHuman || !observed || !self.can_start(&details, p) {
            return None;
        }
        let warn = self.items()?.values().any(|x| {
            x.closed
                && x.details
                    .as_ref()
                    .is_some_and(|d| d.app == details.app && d.kind == details.kind)
        });
        self.dismiss();
        let id = self.mint()?;
        self.session.as_mut()?.task = Some(id);
        Some(Approval {
            run: self.run(),
            id,
            details,
            warn,
            #[cfg(test)]
            fixture: p.clone(),
        })
    }
    pub fn blocked(&self) -> Option<Block> {
        self.session.as_ref()?.blocked
    }
    #[cfg(test)]
    fn simulate(&mut self, a: Approval, origin: Origin, e: Evidence, f: Fault) -> Option<Id> {
        let p = a.fixture.clone();
        match self.drive(a, origin, &p, e, f) {
            Dispatch::NotStarted => None,
            Dispatch::NotSent(id)
            | Dispatch::Known(id)
            | Dispatch::SentUnconfirmed(id)
            | Dispatch::Unresolved(id) => Some(id),
        }
    }
    /// No externally supplied result. Synthetic public requests lack RL-22 measurements.
    /// ```compile_fail,E0603
    /// use restart_lock::owner::Seal;
    /// ```
    /// ```compile_fail,E0603
    /// use restart_lock::Evidence;
    /// ```
    pub fn request(&mut self, a: Approval, origin: Origin, again: &Proof, f: Fault) -> Dispatch {
        self.drive(
            a,
            origin,
            again,
            Evidence::Requested {
                timing: Timing::Unknown,
                no_sleep: Check::Unknown,
                exact: Check::Unknown,
            },
            f,
        )
    }
    fn drive(
        &mut self,
        a: Approval,
        origin: Origin,
        again: &Proof,
        e: Evidence,
        f: Fault,
    ) -> Dispatch {
        use Dispatch::*;
        if self.state() != State::Ready
            || self.run() != a.run
            || self.session.as_ref().and_then(|s| s.task) != Some(a.id)
        {
            return NotStarted;
        }
        self.cancel();
        if !self.trusted() {
            self.set(State::Unavailable);
            return NotStarted;
        }
        if origin != Origin::LocalHuman
            || !self.room(1)
            || self.facts.translation.check().is_err()
            || self.facts.target_bound != Check::Yes
        {
            return NotStarted;
        }
        let Some(budget) = self.budget() else {
            return NotStarted;
        };
        // Taken before the first write, so running out leaves no Before row.
        let Some(nonce) = self.mint() else {
            return NotStarted;
        };
        if budget.header != 0 && !self.append(0, Event::Header, f, (Step::Header, Step::HeaderMark))
        {
            return NotStarted;
        }
        if !self.room(1) {
            return NotStarted;
        }
        match self.try_append(
            a.id,
            Event::Before(Some(a.details.clone())),
            f,
            (Step::Before, Step::BeforeMark),
        ) {
            None => return NotStarted,
            Some(false) => return Unresolved(a.id),
            Some(true) => {}
        }
        let right = Right::with(a.run, a.id, nonce);
        let Some(session) = self.session.as_mut() else {
            return Unresolved(a.id);
        };
        session.waiting = Some(right.key());
        if !self.proceed(f, Step::Request) && self.state() != State::Stopped {
            return Unresolved(a.id);
        }
        #[cfg(test)]
        if self.break_trust {
            self.facts.processes = None;
        }
        #[cfg(test)]
        if self.break_target {
            self.facts.target_bound = Check::Unknown;
        }
        let reason = if !self.trusted() || !self.mem.aligned() {
            Some(Block::Trust)
        } else if self.state() == State::Stopped {
            Some(Block::Stop)
        } else if self.facts.target_bound != Check::Yes || matches!(e, Evidence::BlockedBeforeCall)
        {
            Some(Block::Target)
        } else if let Err(b) = self.facts.translation.check() {
            Some(Block::Restart(StartBlock::Architecture(b)))
        } else {
            self.restart_gate(&a.details, again, Some(a.id))
                .err()
                .map(Block::Restart)
        };
        let e = if reason.is_some() {
            Evidence::BlockedBeforeCall
        } else {
            e
        };
        let Some(session) = self.session.as_mut() else {
            return Unresolved(a.id);
        };
        session.blocked = reason;
        let owner = if let Some(reason) = reason {
            self.stop();
            if reason == Block::Trust {
                self.set(State::Unavailable);
                return Unresolved(a.id);
            }
            right.unused()
        } else {
            let sent = right.hand();
            if let Evidence::Requested {
                timing,
                no_sleep,
                exact,
            } = e
            {
                let (owner, tx) = sent.invoke(&mut self.mem.requests);
                if tx.send((timing, no_sleep, exact)).is_err() {
                    self.stop();
                    self.unknown(a.id, f);
                    return SentUnconfirmed(a.id);
                }
                drop(tx);
                owner
            } else {
                self.stop();
                self.unknown(a.id, f);
                return Unresolved(a.id);
            }
        };
        let unconfirmed = if reason.is_none() {
            SentUnconfirmed(a.id)
        } else {
            Unresolved(a.id)
        };
        let Some(seal) = owner.finish() else {
            self.stop();
            self.unknown(a.id, f);
            return unconfirmed;
        };
        if !self.finalize(
            seal,
            matches!(
                e,
                Evidence::Requested {
                    timing: Timing::AfterDecision,
                    ..
                }
            ),
            f,
        ) {
            return unconfirmed;
        }
        if matches!(
            e,
            Evidence::Requested {
                timing: Timing::AfterRecord,
                ..
            }
        ) {
            self.stop()
        }
        if reason.is_some() {
            NotSent(a.id)
        } else {
            Known(a.id)
        }
    }
    fn unknown(&mut self, id: Id, f: Fault) {
        if self.state() == State::Stopped
            && self
                .session
                .as_ref()
                .is_some_and(|s| !s.forbidden.contains(&id))
        {
            self.append(
                id,
                Event::Result(Outcome::Unknown),
                f,
                (Step::Result, Step::ResultMark),
            );
        }
    }
    fn finalize(&mut self, seal: Seal, stop_after: bool, f: Fault) -> bool {
        let Some(key) = self.session.as_mut().and_then(|s| s.waiting.take()) else {
            self.stop();
            return false;
        };
        let Some(result) = seal.consume(key) else {
            self.stop();
            return false;
        };
        let id = key.1;
        if self.run() != key.0
            || self.session.as_ref().unwrap().forbidden.contains(&id)
            || !(self.state() == State::Ready
                || self.state() == State::Stopped && result == Outcome::NotSent)
            || !self.trusted()
            || !self.mem.aligned()
            || !self
                .mem
                .book
                .as_ref()
                .and_then(|b| b.lines.last())
                .is_some_and(|l| {
                    l.item == id && l.run == key.0 && matches!(l.event, Event::Before(_))
                })
        {
            self.stop();
            return false;
        }
        if stop_after {
            self.stop()
        }
        self.append(
            id,
            Event::Result(result),
            f,
            (Step::Result, Step::ResultMark),
        )
    }
    #[cfg(test)]
    fn damage(&mut self, d: Damage) {
        self.set(State::Unavailable);
        self.mem.damage(d)
    }
    pub fn simulated_requests(&self) -> &[Id] {
        &self.mem.requests
    }
}
