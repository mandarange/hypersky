use super::*;
const BEFORE: usize = 1;
const RESULT: usize = 1;
const LATE: usize = 1;
const CLOSE: usize = 1;
const ERASE: usize = 1;
const UNIT: usize = BEFORE + RESULT + LATE + CLOSE + ERASE;
pub const MIN_BYTES: usize = (2 + UNIT) * ROW;
/// ```compile_fail,E0080
/// use restart_lock::{Limit,MIN_BYTES};
/// const INVALID:Limit=Limit::new::<{MIN_BYTES-1}>();
/// ```
#[derive(Clone, Copy)]
pub struct Limit(pub(super) usize);
impl Limit {
    pub const fn new<const N: usize>() -> Self {
        const { assert!(N >= MIN_BYTES, "insufficient journal capacity") };
        Self(N)
    }
}
#[derive(Debug, PartialEq, Eq)]
pub struct Budget {
    pub used: usize,
    pub reserved: usize,
    pub header: usize,
}
impl Budget {
    pub fn required(&self, count: usize) -> Option<usize> {
        self.used
            .checked_add(self.reserved)?
            .checked_add(if count == 0 { 0 } else { self.header })?
            .checked_add(count.checked_mul(UNIT * ROW)?)
    }
}
impl Book {
    pub fn budget(&self, run: Id) -> Option<Budget> {
        let mut remaining = 0usize;
        for x in self.scan()?.values() {
            let rows = if x.erased {
                0
            } else if x.closed {
                ERASE
            } else if x.run == run {
                usize::from(!x.result_seen) * RESULT + usize::from(!x.late) * LATE + CLOSE + ERASE
            } else if x.pending() {
                CLOSE + ERASE
            } else {
                0
            };
            remaining = remaining.checked_add(rows)?
        }
        Some(Budget {
            used: self.lines.len().checked_mul(ROW)?,
            reserved: remaining.checked_mul(ROW)?,
            header: usize::from(!self.lines.iter().any(|l| l.run == run && l.header())) * ROW,
        })
    }
}
#[derive(PartialEq, Eq, Debug)]
pub enum SpaceHint {
    Clean(usize),
    CurrentOnly,
    EraseOnly,
    Neither,
}
impl SpaceHint {
    pub fn count(&self) -> usize {
        if let Self::Clean(n) = self {
            *n
        } else {
            0
        }
    }
}
impl Machine {
    pub fn preflight(&self, count: usize) -> Result<(), StartBlock> {
        if !self.idle() || !self.trusted() || !self.mem.aligned() || count == 0 {
            return Err(StartBlock::Unverified);
        }
        self.facts
            .translation
            .check()
            .map_err(StartBlock::Architecture)?;
        if !self.room(count) {
            return Err(StartBlock::Capacity);
        }
        Ok(())
    }
    pub fn budget(&self) -> Option<Budget> {
        self.mem.book.as_ref()?.budget(self.run())
    }
    pub fn room(&self, count: usize) -> bool {
        self.budget()
            .and_then(|b| b.required(count))
            .is_some_and(|n| n <= self.limit.0)
    }
    pub fn hint(&self, proofs: &[Proof]) -> Option<SpaceHint> {
        if !self.idle() || !self.trusted() {
            return None;
        }
        let items = self.items()?;
        let b = self.mem.book.as_ref()?;
        let eligible = |x: &Item| x.run != self.run() && (x.erased || x.result != Outcome::Unknown);
        let count = items.values().filter(|x| eligible(x)).count();
        let mut previous = false;
        let reduced = b
            .lines
            .iter()
            .map(|l| match l.event {
                Event::Header => {
                    l.run != self.run() && !items.values().any(|x| x.run == l.run && !eligible(x))
                }
                Event::Summary { .. } => true,
                _ => items.get(&l.item).is_some_and(eligible),
            })
            .any(|remove| std::mem::replace(&mut previous, remove) && remove);
        Some(if reduced {
            SpaceHint::Clean(count)
        } else if items
            .values()
            .any(|x| x.run == self.run() && x.result != Outcome::Unknown)
        {
            SpaceHint::CurrentOnly
        } else if items
            .values()
            .any(|x| proofs.iter().any(|p| p.clearance(x).is_ok()))
        {
            SpaceHint::EraseOnly
        } else {
            SpaceHint::Neither
        })
    }
    pub fn cleanup_verdict(&mut self, unchanged: Check) {
        if !self.trusted() || unchanged != Check::Yes {
            self.set(State::Unavailable)
        }
    }
}
