use super::{Action, Job, Preview, Session};
use alloc::{rc::Rc, vec::Vec};
use core::cell::RefCell;

/// Only the trusted owner registers distinct intents. Retries reuse the handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Intent {
    owner: Session,
    slot: usize,
    generation: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finding {
    Completed,
    NotExecuted,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Ready,
    Pending(Job),
    Completed,
}
struct Row {
    origin: u64,
    preview: Preview,
    generation: u64,
    state: State,
}
#[derive(Default)]
struct Store {
    owner: Session,
    rows: Vec<Row>,
    unavailable: bool,
}
#[derive(Default, Clone)]
pub struct Journal(Rc<RefCell<Store>>);
impl Journal {
    /// Trusted host event, never an attempt number or a model-generated ID.
    pub fn original(&self, origin: u64, v: Preview) -> Option<Intent> {
        self.bind(origin, v, false)
    }
    /// Only the trusted user-event source may attest a separate identical send.
    pub fn distinct_user_request(&self, origin: u64, v: Preview) -> Option<Intent> {
        self.bind(origin, v, true)
    }
    /// Lookup only. Never mint or refresh an intent from a retry.
    pub fn retry(&self, origin: Option<u64>, key: Option<Intent>, v: Preview) -> Option<Intent> {
        let key = key?;
        let origin = origin?;
        self.update(key, |r| {
            (r.origin == origin && r.preview == v).then_some(key)
        })
    }
    fn bind(&self, origin: u64, v: Preview, distinct: bool) -> Option<Intent> {
        let mut db = self.0.try_borrow_mut().ok()?;
        if db.unavailable
            || origin == 0
            || v.action != Action::Send
            || v.target == 0
            || v.scope == 0
            || v.content_revision == 0
        {
            return None;
        }
        if let Some((slot, row)) = db.rows.iter().enumerate().find(|(_, r)| r.origin == origin) {
            // A replay cannot upgrade an old approval to a reconciled generation.
            return (row.preview == v && row.generation == 0).then_some(Intent {
                owner: db.owner,
                slot,
                generation: 0,
            });
        }
        if !distinct && db.rows.iter().any(|r| r.preview == v) {
            return None;
        }
        let key = Intent {
            owner: db.owner,
            slot: db.rows.len(),
            generation: 0,
        };
        db.rows.try_reserve(1).ok()?;
        db.rows.push(Row {
            origin,
            preview: v,
            generation: 0,
            state: State::Ready,
        });
        Some(key)
    }
    pub fn unavailable(&self) {
        self.0.borrow_mut().unavailable = true;
    }
    fn update<T>(&self, key: Intent, f: impl FnOnce(&mut Row) -> Option<T>) -> Option<T> {
        let mut db = self.0.try_borrow_mut().ok()?;
        if db.unavailable || key.owner != db.owner {
            return None;
        }
        let row = db.rows.get_mut(key.slot)?;
        if key.generation != row.generation {
            return None;
        }
        f(row)
    }
    pub(super) fn ready(&self, j: Job, reserve: bool) -> bool {
        let Some(key) = j.intent else { return false };
        self.update(key, |r| {
            if r.preview != j.preview || r.state != State::Ready {
                return None;
            }
            if reserve {
                r.state = State::Pending(j);
            }
            Some(())
        })
        .is_some()
    }
    /// A host reconciliation, never a provider response. Rotate the handle so
    /// requests queued or approved before reconciliation cannot run afterwards.
    pub fn reconcile(&self, attempt: Job, finding: Finding) -> Option<Intent> {
        let mut key = attempt.intent?;
        self.update(key, |r| {
            if r.state != State::Pending(attempt) {
                return None;
            }
            key.generation = key.generation.checked_add(1)?;
            r.generation = key.generation;
            r.state = match finding {
                Finding::Completed => State::Completed,
                Finding::NotExecuted => State::Ready,
            };
            Some(key)
        })
    }
}
