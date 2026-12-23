#![forbid(unsafe_code)]
//! Pure synthetic transcript checker. No execution capability.
use std::collections::BTreeMap;
#[derive(Clone, Copy, PartialEq, Eq, Ord, PartialOrd, Debug)]
pub enum Field {
    ScreenX,
    ScreenY,
    ScreenW,
    ScreenH,
    Pid,
    Start,
    Signer,
    Window,
    Owner,
    Generation,
    Front,
    KeyWindow,
    Clear,
    Element,
    Role,
    Relation,
    Focus,
    PreviewHash,
    PreviewLen,
    EffectHash,
    EffectLen,
    Selection,
    Cursor,
    IdleIme,
    Permission,
    SecureOff,
    NonPassword,
    Unlocked,
    Session,
    OrdinaryScreen,
    Semantic,
    Saved,
    FileUnchanged,
}
use Field::*;
/// Absent = not supplied, None = unknown; hashes are opaque fixture tags only.
#[derive(Clone, PartialEq, Eq)]
pub struct Target(BTreeMap<Field, Option<u64>>);
impl FromIterator<(Field, Option<u64>)> for Target {
    fn from_iter<I: IntoIterator<Item = (Field, Option<u64>)>>(it: I) -> Self {
        Self(it.into_iter().collect())
    }
}
impl Target {
    pub fn keys(&self) -> impl Iterator<Item = &Field> {
        self.0.keys()
    }
    pub fn insert(&mut self, f: Field, v: Option<u64>) {
        self.0.insert(f, v);
    }
    pub fn remove(&mut self, f: &Field) {
        self.0.remove(f);
    }
}
impl std::fmt::Debug for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Target([redacted])")
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Read,
    Append(&'static str),
    Replace(&'static str, u64),
    SetValue(&'static str, u64),
    Close,
    Quit,
    Discard,
    Overwrite,
    Save,
    Clipboard,
    Trash(Option<u64>),
    Delete(Option<u64>),
    Permanent,
    Drag,
    Send,
    Publish,
    Pay,
    Install,
    PermissionChange,
    KnownIrreversibleRisk,
    Unknown,
    RawKey,
    Undo,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Key {
    pub task: u64,
    pub action: u64,
    pub piece: u64,
    pub approval: u64,
}
#[derive(Clone)]
pub struct Plan {
    pub key: Key,
    pub effect: Effect,
    pub shown: Target,
    pub predicted: Target,
    /// Independently fixed synthetic prefix and its complete expected observation.
    pub prefix: Option<(&'static str, Target)>,
    pub explicit: Option<bool>,
    pub disclosed: Option<bool>,
    pub observed: u64,
    pub displayed: u64,
    pub approved: u64,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    Quiet,
    ApprovalControl,
    /// Verified in-window activity (e.g. scrolling or Tab), not approval.
    ApprovalWindow,
    Own,
    Click,
    Move,
    Scroll,
    Typing,
    Unattributed,
    Changed,
    Sleep,
    Stop,
    Restart,
    Unknown,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Overlap {
    Yes,
    No,
    Unknown,
}
#[derive(Clone)]
pub struct Check {
    pub key: Key,
    pub now: Target,
    pub first: u64,
    pub request: u64,
    pub last_user: Option<u64>,
    /// All previous writes, from first read through confirmation, inclusive.
    /// Only continuous observation can establish No. Missing is not No.
    pub write_overlap: Option<Overlap>,
    /// From display through acceptance. ApprovalControl requires verified
    /// approval interaction; its timestamp still counts in last_user.
    /// Unattributed includes uncertain activity with intact stop coverage.
    pub approval_gaps: [Signal; 4],
    /// Signals since approval/previous post, then between permission, process,
    /// window, element, content, focus, selection, activity, held-key and stop checks.
    pub gaps: [Signal; 10],
    /// Command, Option, Control, Shift, remaining keys, all mouse buttons.
    pub released: [Option<bool>; 6],
    /// Synthetic RL-06 evidence covering all held inputs. Only Some(true)
    /// attests that the verified AX-only build cannot have pressed them.
    pub non_hypersky: Option<bool>,
    pub running: Option<bool>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Missing,
    Changed,
    Reapprove,
    Forbidden,
    Expired,
    Interrupted,
    Locked,
    Sequence,
    Partial,
    Uncertain,
    NotSent,
    Finished,
}
impl Reason {
    pub fn locks_stop(self) -> bool {
        use Reason::*;
        match self {
            Locked | Uncertain | Sequence | Finished => true,
            Missing | Changed | Reapprove | Forbidden | Expired | Interrupted | Partial
            | NotSent => false,
        }
    }
}
pub type Decision = Result<(), Reason>;
pub enum Outcome {
    Exact(Target),
    Prefix(&'static str, Target),
    NotSent,
    Timeout,
    Unknown,
}
const REQUIRED: [Field; 33] = [
    ScreenX,
    ScreenY,
    ScreenW,
    ScreenH,
    Pid,
    Start,
    Signer,
    Window,
    Owner,
    Generation,
    Front,
    KeyWindow,
    Clear,
    Element,
    Role,
    Relation,
    Focus,
    PreviewHash,
    PreviewLen,
    EffectHash,
    EffectLen,
    Selection,
    Cursor,
    IdleIme,
    Permission,
    SecureOff,
    NonPassword,
    Unlocked,
    Session,
    OrdinaryScreen,
    Semantic,
    Saved,
    FileUnchanged,
];
fn get(t: &Target, f: Field) -> Result<u64, Reason> {
    t.0.get(&f).copied().flatten().ok_or(match f {
        Focus => Reason::Locked,
        PreviewHash | PreviewLen | EffectHash | EffectLen | Selection | Cursor | IdleIme => {
            Reason::Reapprove
        }
        _ => Reason::Missing,
    })
}
fn compare(saved: &Target, current: &Target) -> Decision {
    for f in REQUIRED {
        let a = get(saved, f)?;
        let b = get(current, f)?;
        if a != b {
            return Err(match f {
                PreviewHash | PreviewLen | EffectHash | EffectLen | Selection | Cursor
                | IdleIme => Reason::Reapprove,
                _ => Reason::Changed,
            });
        }
    }
    Ok(())
}
fn sane(t: &Target) -> Decision {
    for f in REQUIRED {
        let n = get(t, f)?;
        let valid = match f {
            PreviewLen | EffectLen | Selection | Cursor => true,
            Saved | FileUnchanged => n <= 1,
            Pid | Start | Signer | Window | Generation | Element | Role | Relation
            | PreviewHash | EffectHash | Session => n > 0,
            Owner => n == get(t, Pid)?,
            Focus => n == get(t, Element)?,
            _ => n == 1,
        };
        if !valid {
            return Err(if f == IdleIme {
                Reason::Reapprove
            } else {
                Reason::Forbidden
            });
        }
    }
    if get(t, Cursor)? > get(t, EffectLen)? || get(t, Selection)? > get(t, EffectLen)? {
        return Err(Reason::Forbidden);
    }
    Ok(())
}
fn plain(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 80
        && text.chars().count() <= 20
        && !text
            .chars()
            .any(|c| c.is_control() || (c.is_whitespace() && c!=' ') || matches!(c as u32,
            0xad|0x34f|0x600..=0x605|0x61c|0x6dd|0x70f|0x890..=0x891|0x8e2|0x115f..=0x1160|0x17b4..=0x17b5|0x180b..=0x180f|0x200b..=0x200f|0x202a..=0x202e|0x2060..=0x206f|0x2800|0x3164|0xfe00..=0xfe0f|0xfeff|0xffa0|0xfff0..=0xfffb|0x110bd|0x110cd|0x13430..=0x1343f|0x1bca0..=0x1bca3|0x1d173..=0x1d17a|0xe0000..=0xe0fff))
}
fn policy(p: &Plan) -> Decision {
    use Effect::*;
    sane(&p.shown)?;
    sane(&p.predicted)?;
    let t = &p.shown;
    let selected = get(t, Selection)?;
    let count = get(t, EffectLen)?;
    let expected_len = match p.effect {
        Append(s) => count.checked_add(s.chars().count() as u64),
        Replace(s, n) | SetValue(s, n) => count
            .checked_sub(n)
            .and_then(|left| left.checked_add(s.chars().count() as u64)),
        Delete(Some(n)) => count.checked_sub(n),
        Read => {
            compare(t, &p.predicted)?;
            Some(count)
        }
        _ => Some(get(&p.predicted, EffectLen)?),
    };
    if expected_len != Some(get(&p.predicted, EffectLen)?) {
        return Err(Reason::Forbidden);
    }
    if let Some((prefix, expected)) = &p.prefix {
        let (full, removed) = match p.effect {
            Append(s) => (s, 0),
            Replace(s, n) => (s, n),
            _ => return Err(Reason::Forbidden),
        };
        if prefix.is_empty() || *prefix == full || !full.starts_with(prefix) {
            return Err(Reason::Forbidden);
        }
        sane(expected)?;
        if count
            .checked_sub(removed)
            .and_then(|v| v.checked_add(prefix.chars().count() as u64))
            != Some(get(expected, EffectLen)?)
            || get(expected, EffectHash)? == get(t, EffectHash)?
        {
            return Err(Reason::Forbidden);
        }
    }
    if matches!(p.effect, Append(_) | Replace(..) | SetValue(..) | Delete(_))
        && get(t, EffectLen)? == get(&p.predicted, EffectLen)?
        && get(t, EffectHash)? == get(&p.predicted, EffectHash)?
    {
        return Err(Reason::Forbidden);
    }
    let allowed = match p.effect {
        Read => true,
        Append(s) => selected == 0 && plain(s),
        Replace(s, n) => n > 0 && selected == n && plain(s),
        SetValue(s, n) => count == n && plain(s),
        Close => get(t, Saved)? == 1,
        Save => {
            get(t, FileUnchanged)? == 1 && get(t, Saved)? == 0 && get(&p.predicted, Saved)? == 1
        }
        Trash(Some(n)) => n > 0,
        Delete(Some(n)) => n > 0 && n == selected,
        Send | Publish | Pay | Install | PermissionChange | KnownIrreversibleRisk => true,
        _ => false,
    };
    if !allowed || p.explicit != Some(true) || p.disclosed != Some(true) {
        return Err(Reason::Forbidden);
    }
    for f in REQUIRED {
        if !matches!(
            f,
            PreviewHash
                | PreviewLen
                | EffectHash
                | EffectLen
                | Selection
                | Cursor
                | Saved
                | FileUnchanged
        ) && (get(t, f)? != get(&p.predicted, f)?
            || p.prefix
                .as_ref()
                .is_some_and(|(_, expected)| get(expected, f) != get(t, f)))
        {
            return Err(Reason::Changed);
        }
    }
    if p.observed == 0 || p.observed > p.displayed || p.displayed > p.approved {
        return Err(Reason::Locked);
    }
    if p.displayed - p.observed >= 2000 {
        return Err(Reason::Expired);
    }
    Ok(())
}
fn signal(s: Signal) -> Decision {
    match s {
        Signal::Quiet | Signal::Own => Ok(()),
        Signal::Stop | Signal::Restart | Signal::Unknown | Signal::Sleep => Err(Reason::Locked),
        Signal::Changed => Err(Reason::Changed),
        _ => Err(Reason::Interrupted),
    }
}
fn before(p: &Plan, c: &Check, last: u64, last_user: u64, writes: &[(u64, u64)]) -> Decision {
    let held = c.released.contains(&Some(false));
    if get(&c.now, Focus).is_err()
        || c.released.contains(&None)
        || (held && c.non_hypersky != Some(true))
        || c.running != Some(true)
        || c.approval_gaps.contains(&Signal::Own)
        || !c.approval_gaps.contains(&Signal::ApprovalControl)
        || c.gaps.contains(&Signal::ApprovalControl)
        || c.gaps.contains(&Signal::ApprovalWindow)
        || c.approval_gaps
            .iter()
            .chain(&c.gaps)
            .any(|&s| signal(s) == Err(Reason::Locked))
    {
        return Err(Reason::Locked);
    }
    if p.key != c.key {
        return Err(Reason::Sequence);
    }
    let user = c.last_user.ok_or(Reason::Locked)?;
    if c.first <= p.approved || c.first <= last || c.request < c.first || user > c.request {
        return Err(Reason::Locked);
    }
    if user < last_user || user < p.displayed {
        return Err(Reason::Locked);
    }
    if matches!(c.write_overlap, Some(Overlap::Yes | Overlap::Unknown))
        || (!writes.is_empty() && c.write_overlap.is_none())
        || writes.iter().any(|&(start, end)| {
            (start <= user && user <= end) || (p.displayed <= end && start <= p.approved)
        })
    {
        return Err(Reason::Uncertain);
    }
    let approval_input = c.approval_gaps.iter().any(|&s| {
        !matches!(
            s,
            Signal::Quiet | Signal::Move | Signal::ApprovalControl | Signal::ApprovalWindow
        )
    });
    if held
        || approval_input
        || user > p.approved
        || c.gaps
            .iter()
            .any(|&s| signal(s) == Err(Reason::Interrupted))
    {
        return Err(Reason::Interrupted);
    }
    if c.request - p.approved >= 30000 || c.request - c.first >= 100 {
        return Err(Reason::Expired);
    }
    if c.first - user.max(p.approved) <= 1000 {
        return Err(Reason::Interrupted);
    }
    for s in c.gaps {
        signal(s)?;
    }
    compare(&p.shown, &c.now)
}
/// One synthetic transcript. No reusable permit is returned. Dropping an
/// unresolved transcript is not a reset: a restart must enter `restarted`.
pub struct Gate {
    steps: std::collections::VecDeque<Plan>,
    pending: Option<(u64, u64)>,
    last: u64,
    last_user: u64,
    writes: Vec<(u64, u64)>,
    closed: Option<Reason>,
}
impl Gate {
    pub fn new(plans: Vec<Plan>) -> Result<Self, Reason> {
        let first = plans.first().ok_or(Reason::Sequence)?;
        let mut approvals = std::collections::BTreeSet::new();
        for (i, p) in plans.iter().enumerate() {
            policy(p)?;
            let k = p.key;
            if k.task == 0
                || k.task != first.key.task
                || k.action == 0
                || k.piece == 0
                || k.approval == 0
                || !approvals.insert(k.approval)
            {
                return Err(Reason::Sequence);
            }
            if i > 0 {
                let prev = &plans[i - 1];
                let old = prev.key;
                if !(k.action == old.action && old.piece.checked_add(1) == Some(k.piece)
                    || k.action > old.action && k.piece == 1)
                {
                    return Err(Reason::Sequence);
                }
                compare(&prev.predicted, &p.shown)?;
            } else if k.piece != 1 {
                return Err(Reason::Sequence);
            }
        }
        Ok(Self {
            steps: plans.into(),
            pending: None,
            last: 0,
            last_user: 0,
            writes: Vec::new(),
            closed: None,
        })
    }
    pub fn restarted() -> Self {
        Self {
            steps: Default::default(),
            pending: None,
            last: 0,
            last_user: 0,
            writes: Vec::new(),
            closed: Some(Reason::Locked),
        }
    }
    fn close(&mut self, r: Reason) -> Decision {
        self.closed = Some(r);
        self.steps.clear();
        Err(r)
    }
    /// Consumes one decision at the simulated request boundary, not an execution result.
    pub fn check(&mut self, c: &Check) -> Decision {
        if let Some(r) = self.closed {
            return Err(r);
        }
        if get(&c.now, Permission) != Ok(1) || c.gaps.contains(&Signal::Own) {
            return self.close(Reason::Locked);
        }
        if self.pending.is_some() {
            return self.close(Reason::Uncertain);
        }
        let p = self.steps.front().ok_or(Reason::Finished)?;
        if let Err(r) = before(p, c, self.last, self.last_user, &self.writes) {
            return self.close(r);
        }
        self.last_user = c.last_user.expect("validated timestamp");
        self.pending = Some((c.first, c.request));
        Ok(())
    }
    /// Postcondition validation only. A successful return grants no next step.
    pub fn post(
        &mut self,
        key: Key,
        returned: u64,
        observed: u64,
        outcome: Outcome,
        event: Signal,
        released: [Option<bool>; 6],
    ) -> Decision {
        self.post_events(key, returned, observed, outcome, &[event], released)
    }
    /// All signals for this interval, so a click cannot mask a stop or gap.
    pub fn post_events(
        &mut self,
        key: Key,
        returned: u64,
        observed: u64,
        outcome: Outcome,
        events: &[Signal],
        released: [Option<bool>; 6],
    ) -> Decision {
        if let Some(r) = self.closed {
            return Err(r);
        }
        let (Some((first, request)), Some(p)) = (self.pending.take(), self.steps.pop_front())
        else {
            return self.close(Reason::Locked);
        };
        if key != p.key
            || returned < request
            || observed < returned
            || released != [Some(true); 6]
            || events.is_empty()
            || events.contains(&Signal::ApprovalControl)
            || events.contains(&Signal::ApprovalWindow)
            || events.iter().any(|&s| signal(s) == Err(Reason::Locked))
        {
            return self.close(Reason::Locked);
        }
        if let Outcome::Exact(t) | Outcome::Prefix(_, t) = &outcome {
            if get(t, Permission) != Ok(1) || (p.effect == Effect::Read && get(t, Focus).is_err()) {
                return self.close(Reason::Locked);
            }
        }
        let read = p.effect == Effect::Read;
        if events.contains(&Signal::Own) && (read || matches!(outcome, Outcome::NotSent)) {
            return self.close(Reason::Uncertain);
        }
        if events.contains(&Signal::Changed) {
            return self.close(if read {
                Reason::Changed
            } else {
                Reason::Uncertain
            });
        }
        if events
            .iter()
            .any(|&s| signal(s) == Err(Reason::Interrupted))
        {
            let reason = if p.effect == Effect::Read {
                Reason::Interrupted
            } else {
                Reason::Uncertain
            };
            return self.close(reason);
        }
        match outcome {
            Outcome::Exact(t) if read => {
                if REQUIRED.iter().any(|&f| get(&t, f).is_err()) {
                    return self.close(Reason::Missing);
                }
                if compare(&p.predicted, &t).is_err() {
                    return self.close(Reason::Changed);
                }
            }
            Outcome::Timeout | Outcome::Unknown | Outcome::Prefix(..) if read => {
                return self.close(Reason::Missing)
            }
            Outcome::Exact(t)
                if matches!(
                    p.effect,
                    Effect::Append(_)
                        | Effect::Replace(..)
                        | Effect::SetValue(..)
                        | Effect::Delete(_)
                        | Effect::Save
                ) && compare(&p.predicted, &t).is_ok() => {}
            Outcome::NotSent => return self.close(Reason::NotSent),
            Outcome::Prefix(text, seen)
                if p.prefix.as_ref().is_some_and(|(prefix, expected)| {
                    *prefix == text && compare(expected, &seen).is_ok()
                }) =>
            {
                return self.close(Reason::Partial)
            }
            _ => return self.close(Reason::Uncertain),
        }
        if !read {
            self.writes.push((first, observed));
        }
        self.last = observed;
        Ok(())
    }
}
