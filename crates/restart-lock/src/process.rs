//! Synthetic observations, never errno text matching.
use super::*;
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Process {
    pub pid: Option<u32>,
    pub started: Option<Calendar>,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Calendar {
    pub seconds: u64,
    pub micros: u32,
}
impl Process {
    pub(super) fn valid(self) -> bool {
        matches!(self.pid, Some(1..))
            && self
                .started
                .is_some_and(|v| v.seconds != 0 && v.micros < 1_000_000)
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Read {
    Present(Process),
    Absent,
    Denied,
    Failed,
    Short,
    Empty,
    Changed,
}
#[derive(Clone)]
pub struct Clearance {
    pub item: Id,
    pub previous: Process,
    pub read: Read,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Boot(pub u128);
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Elapsed(pub u64);
#[derive(Clone, Copy)]
pub struct Wall(pub u64);
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Stamp(pub Boot, pub Elapsed);
#[derive(Clone, Copy)]
pub enum BootRead {
    Value(Boot),
    Failed,
    Malformed,
}
#[derive(Clone, Copy)]
pub enum Tick {
    Value(Elapsed),
    Failed,
    UnitUnknown,
}
#[derive(Clone, Copy)]
pub enum Translation {
    Value(i32, usize),
    NameError(i32),
    OtherError(i32),
    NotFound,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchitectureBlock {
    Translated,
    Unknown,
}
impl Translation {
    pub fn check(self) -> Result<(), ArchitectureBlock> {
        match self {
            Self::Value(0, 4) | Self::NameError(2) => Ok(()),
            Self::Value(1, 4) => Err(ArchitectureBlock::Translated),
            _ => Err(ArchitectureBlock::Unknown),
        }
    }
}
impl BootRead {
    pub fn get(self) -> Option<Boot> {
        match self {
            Self::Value(b) if b.0 != 0 => Some(b),
            _ => None,
        }
    }
}
impl Tick {
    pub fn get(self) -> Option<Elapsed> {
        match self {
            Self::Value(t) if t.0 != 0 => Some(t),
            _ => None,
        }
    }
}
#[derive(Clone)]
pub struct Proof {
    pub app: String,
    pub current: Process,
    pub after: Read,
    pub checks: Vec<Clearance>,
    pub start: Tick,
    pub now_after_start: Tick,
    pub boot: BootRead,
    pub signed: Check,
    pub bound: Check,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartBlock {
    NotReopened,
    UnknownApp,
    Unverified,
    Architecture(ArchitectureBlock),
    Capacity,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EraseBlock {
    StillRunning,
    Unverified,
}
/// ```compile_fail,E0308
/// use restart_lock::{Elapsed,Wall,Stamp,Boot};
/// let _ = Stamp(Boot(1),Wall(42));
/// ```
/// ```compile_fail,E0308
/// use restart_lock::{Elapsed,Wall};
/// let _ = Elapsed(4)>Wall(3);
/// ```
pub fn compare(saved: Stamp, start: Tick, now: Tick, boot: BootRead) -> Result<(), StartBlock> {
    use StartBlock::*;
    let a = start.get().ok_or(Unverified)?;
    let b = now.get().ok_or(Unverified)?;
    if a > b || saved.0 .0 == 0 || saved.1 .0 == 0 {
        return Err(Unverified);
    }
    if a > saved.1 {
        return Ok(());
    }
    if b < saved.1 && boot.get().is_some_and(|x| x != saved.0) {
        return Ok(());
    }
    if b >= saved.1 {
        return Err(UnknownApp);
    }
    Err(Unverified)
}
impl Proof {
    pub(super) fn clearance(&self, x: &Item) -> Result<(), EraseBlock> {
        use EraseBlock::*;
        let d = x.details.as_ref().ok_or(Unverified)?;
        if !x.closed || x.erased || self.app != d.app || !d.process.valid() {
            return Err(Unverified);
        }
        let mut checks = self.checks.iter().filter(|v| v.item == x.id);
        let v = checks.next().ok_or(Unverified)?;
        if checks.next().is_some() || v.previous != d.process {
            return Err(Unverified);
        }
        match v.read {
            Read::Absent => Ok(()),
            Read::Present(p) if p == d.process => Err(StillRunning),
            Read::Present(p) if p.valid() && p.pid == d.process.pid => Ok(()),
            _ => Err(Unverified),
        }
    }
    fn target(&self, d: &Details) -> bool {
        d.valid()
            && self.app == d.app
            && self.current == d.process
            && self.after == Read::Present(self.current)
            && self.signed == Check::Yes
            && self.bound == Check::Yes
    }
}
impl Machine {
    pub fn erase_check(&self, id: Id, p: &Proof) -> Result<(), EraseBlock> {
        let items = self.items().ok_or(EraseBlock::Unverified)?;
        p.clearance(items.get(&id).ok_or(EraseBlock::Unverified)?)
    }
    pub fn start_check(&self, d: &Details, p: &Proof) -> Result<(), StartBlock> {
        use StartBlock::*;
        if !self.idle() || !self.trusted() {
            return Err(Unverified);
        }
        self.preflight(1)?;
        self.restart_gate(d, p, None)
    }
    pub(super) fn restart_gate(
        &self,
        d: &Details,
        p: &Proof,
        own: Option<Id>,
    ) -> Result<(), StartBlock> {
        use StartBlock::*;
        if p.after == Read::Absent {
            return Err(
                if matches!(
                    self.mem.book.as_ref().unwrap().lines[0].event,
                    Event::Start(Some(_))
                ) {
                    UnknownApp
                } else {
                    NotReopened
                },
            );
        }
        if !p.target(d) {
            return Err(Unverified);
        }
        let book = self.mem.book.as_ref().ok_or(Unverified)?;
        let mut reason = None;
        if let Event::Start(Some((_, at))) = book.lines[0].event {
            reason = compare(at, p.start, p.now_after_start, p.boot).err();
            if reason == Some(Unverified) {
                return Err(Unverified);
            }
        }
        for x in self.items().ok_or(Unverified)?.values() {
            if x.pending() && Some(x.id) != own {
                return Err(Unverified);
            }
            if !x.closed || x.erased {
                continue;
            }
            let old = x.details.as_ref().ok_or(Unverified)?;
            if old.app != d.app {
                if old.process == d.process {
                    return Err(Unverified);
                }
                continue;
            }
            match p.clearance(x) {
                Ok(()) if old.process != d.process => (),
                Err(EraseBlock::StillRunning) if reason != Some(UnknownApp) => {
                    reason = Some(NotReopened)
                }
                _ => return Err(Unverified),
            }
        }
        reason.map_or(Ok(()), Err)
    }
    pub fn can_start(&self, d: &Details, p: &Proof) -> bool {
        self.start_check(d, p).is_ok()
    }
}
