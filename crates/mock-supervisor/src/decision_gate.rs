//! Isolated owner-side mock, not registered in the desktop or webview.
//! One active Publish card, no queue. Only the trusted driver supplies observations.
use hypersky_mock::{Action, Event, Job, Preview, Priority, Supervisor};
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Surface {
    pub window: u64,
    pub webview: u64,
    pub local_main: bool,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Sample {
    pub surface: Surface,
    pub instance: u64,
    // Host proof of uninterrupted lifetime; absent on any observation gap.
    pub lifetime: Option<u64>,
    pub epoch: u64,
    pub foreground: bool,
    pub permitted: bool,
    pub observed: Preview,
    pub tick: u64,
}
pub(super) trait Observer {
    fn sample(&mut self) -> Option<Sample>;
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Choice {
    Approve,
    Deny,
    Cancel,
}
pub(super) struct Card {
    pub summary: Preview,
    pub approve: Option<String>,
    pub deny: String,
    pub cancel: String,
}
struct Entry {
    job: Job,
    shown: Sample,
    card: Card,
    last: u64,
}

// Finite, host-supplied test fixtures only. No production issuer or fallback.
type References = std::vec::IntoIter<[u8; 32]>;
pub(super) struct Gate<O> {
    owner: Supervisor,
    observer: O,
    binding: (Surface, u64),
    active: Option<Entry>,
    boot: [u8; 32],
    references: References,
    used: BTreeSet<[u8; 32]>,
    epoch: u64,
    stopped: bool,
}
impl<O: Observer> Gate<O> {
    pub fn new(observer: O, binding: (Surface, u64), mut references: References) -> Option<Self> {
        Some(Self {
            owner: Supervisor::default(),
            observer,
            binding,
            active: None,
            boot: references.next()?,
            references,
            used: BTreeSet::new(),
            epoch: 1,
            stopped: false,
        })
    }
    fn mint(&mut self) -> Option<String> {
        let bytes = self.references.next()?;
        if self.used.len() >= 4096 || bytes == self.boot || !self.used.insert(bytes) {
            return None;
        }
        Some(bytes.iter().map(|b| format!("{b:02x}")).collect())
    }
    fn card(&mut self, summary: Preview, waiting: bool) -> Option<Card> {
        Some(Card {
            summary,
            approve: if waiting { Some(self.mint()?) } else { None },
            deny: self.mint()?,
            cancel: self.mint()?,
        })
    }
    fn cancel(&mut self) {
        if let Some(e) = self.active.take() {
            self.owner.cancel(e.job);
        }
    }
    pub fn stop(&mut self) {
        self.stopped = true;
        self.active = None;
        self.owner.stop();
    }
    // A recreated main surface always retires this binding, even if every ID repeats.
    pub fn recreated(&mut self) {
        self.stop();
    }
    pub fn departure(&mut self) {
        self.cancel();
        if let Some(next) = self.epoch.checked_add(1) {
            self.epoch = next;
        } else {
            self.stop();
        }
    }
    pub fn present(&mut self, plan: Preview) -> Option<&Card> {
        if self.stopped || self.active.is_some() || plan.action != Action::Publish {
            return None;
        }
        let job = self.owner.submit(Priority::P1, plan).ok()?;
        if self.owner.start() != Some(job)
            || self.owner.audit().last() != Some(&(job.id, Event::Waiting))
        {
            self.owner.cancel(job);
            return None;
        }
        let Some(shown) = self.observer.sample().filter(|s| {
            (s.surface, s.instance) == self.binding
                && s.surface.local_main
                && s.surface.window != 0
                && s.surface.webview != 0
                && s.instance != 0
                && s.lifetime.is_some_and(|id| id != 0)
                && s.foreground
                && s.permitted
                && s.observed == job.preview
                && s.epoch == self.epoch
        }) else {
            self.owner.cancel(job);
            return None;
        };
        let Some(card) = self.card(plan, true) else {
            self.owner.cancel(job);
            return None;
        };
        self.active = Some(Entry {
            job,
            shown,
            card,
            last: shown.tick,
        });
        self.active.as_ref().map(|e| &e.card)
    }
    fn recheck(&mut self, final_check: bool) -> Option<Sample> {
        let e = self.active.as_mut()?;
        let now = self.observer.sample();
        if let Some(s) = now {
            let Some(delta) = s.tick.checked_sub(e.last) else {
                self.stop();
                return None;
            };
            self.owner.advance(delta);
            e.last = s.tick;
            if s.tick - e.shown.tick >= hypersky_mock::APPROVAL_TICKS {
                self.active = None;
                return None;
            }
            if s.epoch == self.epoch
                && s.observed == e.job.preview
                && s == (Sample {
                    tick: s.tick,
                    ..e.shown
                })
            {
                return Some(s);
            }
        }
        if final_check {
            self.owner.commit(e.job, now.map(|s| s.observed), false);
            self.active = None;
        } else {
            self.cancel();
        }
        None
    }
    // `caller` comes from authenticated host context, never from the decision body.
    pub fn decide(&mut self, caller: Surface, choice: Choice, token: &str) -> bool {
        let Some(e) = self.active.as_ref() else {
            return false;
        };
        if caller != e.shown.surface || token.len() != 64 {
            return false;
        }
        let expected = match choice {
            Choice::Approve => e.card.approve.as_deref(),
            Choice::Deny => Some(e.card.deny.as_str()),
            Choice::Cancel => Some(e.card.cancel.as_str()),
        };
        if expected != Some(token) {
            return false;
        }
        let job = e.job;
        if self.recheck(false).is_none() {
            return false;
        }
        match choice {
            Choice::Approve => {
                let Some(card) = self.card(job.preview, false) else {
                    self.cancel();
                    return false;
                };
                if !self.owner.approve(job) {
                    self.cancel();
                    return false;
                }
                if let Some(e) = self.active.as_mut() {
                    e.card = card;
                    return true;
                }
                false
            }
            Choice::Deny => {
                self.active = None;
                self.owner.deny(job)
            }
            Choice::Cancel => {
                self.active = None;
                self.owner.cancel(job)
            }
        }
    }
    pub fn dispatch(&mut self) -> bool {
        if self.stopped
            || !self
                .active
                .as_ref()
                .is_some_and(|e| e.card.approve.is_none())
        {
            return false;
        }
        let Some(now) = self.recheck(true) else {
            return false;
        };
        let Some(e) = self.active.take() else {
            return false;
        };
        self.owner.commit(e.job, Some(now.observed), now.permitted)
    }
}
#[cfg(test)]
#[path = "decision_checks.rs"]
mod checks;
