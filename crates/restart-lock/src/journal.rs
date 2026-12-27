use super::*;
use std::collections::BTreeSet;
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Mark(pub Id, pub u64, pub u32, pub [u8; 4]);
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Reference {
    pub archive: Id,
    pub had_book: bool,
    pub old: Option<Mark>,
}
#[derive(Clone, PartialEq, Eq)]
pub(super) enum Event {
    Start(Option<(Reference, Stamp)>),
    Header,
    Before(Option<Details>),
    Result(Outcome),
    Close(Option<u64>),
    Erase,
    Late,
    Summary {
        from: u64,
        to: u64,
        known: u64,
        erased: u64,
    },
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Line {
    pub seq: u64,
    pub run: Id,
    pub item: Id,
    pub event: Event,
    pub raw: Vec<u8>,
    pub build: u32,
    pub mode: u8,
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Book {
    pub id: Id,
    pub lines: Vec<Line>,
}
impl Item {
    pub(super) fn pending(&self) -> bool {
        self.result == Outcome::Unknown && !self.closed
    }
}
impl Line {
    pub fn header(&self) -> bool {
        matches!(self.event, Event::Start(_) | Event::Header)
    }
}
impl Book {
    pub fn push(&mut self, run: Id, item: Id, event: Event) {
        let seq = self
            .lines
            .last()
            .map_or(1, |x| x.seq.checked_add(1).unwrap_or_default());
        let mut l = Line {
            seq,
            run,
            item,
            event,
            raw: vec![],
            build: 0,
            mode: 0,
        };
        if l.header() {
            l.build = 1;
            l.mode = 1
        }
        l.seal(self.id);
        self.lines.push(l)
    }
    pub fn mark(&self) -> Mark {
        Mark::new(self.id, self.lines.last().map_or(0, |x| x.seq))
    }
    pub fn scan(&self) -> Option<BTreeMap<Id, Item>> {
        use Event::*;
        if self.id == 0 || self.lines.is_empty() {
            return None;
        }
        let mut m = BTreeMap::<Id, Item>::new();
        let mut runs = BTreeSet::new();
        let mut gaps = vec![];
        let mut ranges = vec![];
        let mut next = 1;
        let mut active = 0;
        for (i, l) in self.lines.iter().enumerate() {
            if Line::parse(self.id, &l.raw).as_ref() != Some(l) || l.run == 0 || l.seq < next {
                return None;
            }
            if l.seq > next {
                gaps.push((next, l.seq - 1))
            }
            next = l.seq.checked_add(1)?;
            // Paired with Summary.from >= 2: removing both lets a summary hide a missing start at 1.
            if (i == 0) != matches!(l.event, Start(_)) || i == 0 && l.seq != 1 {
                return None;
            }
            if l.header() {
                if l.item != 0 || !runs.insert(l.run) || l.build == 0 || l.mode == 0 {
                    return None;
                }
                active = l.run;
                if let Start(Some((r, Stamp(Boot(b), Elapsed(t))))) = l.event {
                    if r.archive == 0 || b == 0 || t == 0 {
                        return None;
                    }
                }
                continue;
            }
            if l.build != 0 || l.mode != 0 {
                return None;
            }
            if let Summary {
                from,
                to,
                known,
                erased,
            } = l.event
            {
                if l.item != 0
                    || from < 2
                    || to < from
                    || to >= l.seq
                    || known.checked_add(erased)? > to - from + 1
                {
                    return None;
                }
                ranges.push((from, to));
                continue;
            }
            let id = l.item;
            if id == 0 {
                return None;
            }
            match &l.event {
                Before(d) => {
                    if l.run != active || m.contains_key(&id) {
                        return None;
                    }
                    m.insert(
                        id,
                        Item {
                            id,
                            run: l.run,
                            result: Outcome::Unknown,
                            result_seen: false,
                            late: false,
                            details: d.clone(),
                            closed: false,
                            closed_at: None,
                            erased: false,
                        },
                    );
                }
                Result(o) => {
                    let x = m.get_mut(&id)?;
                    let prev = &self.lines[i - 1];
                    if x.run != l.run
                        || active != l.run
                        || prev.item != id
                        || !matches!(prev.event, Before(_))
                        || x.result_seen
                    {
                        return None;
                    }
                    x.result_seen = true;
                    x.result = *o
                }
                Late => {
                    let x = m.get_mut(&id)?;
                    if x.run != l.run || active != l.run || x.late || x.closed {
                        return None;
                    }
                    x.late = true;
                    x.result = Outcome::Unknown
                }
                Close(t) => {
                    let x = m.get_mut(&id)?;
                    if !x.pending() || *t == Some(0) || l.run == x.run {
                        return None;
                    }
                    x.closed = true;
                    x.closed_at = *t
                }
                Erase => {
                    let x = m.get_mut(&id)?;
                    if !x.closed || x.erased {
                        return None;
                    }
                    x.erased = true
                }
                _ => return None,
            }
        }
        if gaps != ranges {
            return None;
        }
        for x in m.values() {
            if x.erased != x.details.is_none()
                || x.closed_at.is_some() != (x.closed && !x.erased)
                || x.erased
                    && self.lines.iter().any(|l| {
                        l.item == x.id && matches!(l.event,Result(o) if o!=Outcome::Unknown)
                    })
            {
                return None;
            }
        }
        Some(m)
    }
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Missing,
    Ax,
    Key,
    Broken,
    Other,
    Failed,
    Foreign,
}
#[derive(Clone, Default, PartialEq, Eq)]
pub(super) struct Memory {
    pub book: Option<Book>,
    pub mark: Option<Mark>,
    pub saved: BTreeMap<Id, (Option<Book>, Option<Mark>)>,
    pub temp: Option<Book>,
    pub stage: Option<Vec<u8>>,
    pub modes: [Mode; 2],
    pub requests: Vec<Id>,
    // Synthetic unfinished archive directory identity, not a journal row.
    pub moving: Option<Reference>,
}
#[derive(PartialEq, Eq, Debug)]
pub(super) enum Layout {
    Lost,
    First,
    Aligned,
    Repair,
    Unsafe,
}
impl Memory {
    #[cfg(test)]
    pub fn damage(&mut self, d: Damage) {
        use Damage::*;
        match d {
            MissingBook => self.book = None,
            MissingMark => self.mark = None,
            Torn | ChangedByte | Backward => {
                let l = self.book.as_mut().unwrap().lines.last_mut().unwrap();
                match d {
                    Torn => {
                        l.raw.pop();
                    }
                    ChangedByte => l.raw[75] ^= 1,
                    _ => l.seq -= 1,
                }
            }
            _ => {
                let m = self.mark.unwrap();
                self.mark = Some(match d {
                    WrongBook => Mark::new(fresh(), m.1),
                    Ahead => Mark::new(m.0, m.1 + 1),
                    Behind(n) => Mark::new(m.0, m.1.saturating_sub(n)),
                    _ => Mark(m.0, m.1, m.2 ^ 1, m.3),
                })
            }
        }
    }
    #[cfg(test)]
    pub fn sync(&mut self) {
        self.mark = self.book.as_ref().map(Book::mark)
    }
    pub fn aligned(&self) -> bool {
        self.book
            .as_ref()
            .is_some_and(|b| Some(b.mark()) == self.mark)
    }
    pub fn original(&self) -> (Option<Book>, Option<Mark>, [Mode; 2]) {
        (self.book.clone(), self.mark, self.modes)
    }
    /// Every number in the current record, its copy and mark, and all kept
    /// originals. Rows that can no longer be read contribute nothing.
    pub fn ids(&self) -> Vec<Id> {
        let mut v: Vec<Id> = self.saved.keys().copied().collect();
        let mut refs: Vec<Reference> = self.moving.into_iter().collect();
        let mut marks: Vec<Option<Mark>> = self.saved.values().map(|x| x.1).collect();
        marks.push(self.mark);
        let originals = self.saved.values().filter_map(|x| x.0.as_ref());
        for b in self.book.iter().chain(&self.temp).chain(originals) {
            v.push(b.id);
            for l in &b.lines {
                v.extend([l.run, l.item]);
                if let Event::Start(Some((r, _))) = l.event {
                    refs.push(r)
                }
            }
        }
        for r in refs {
            v.push(r.archive);
            marks.push(r.old)
        }
        v.extend(marks.into_iter().flatten().map(|m| m.0));
        v
    }
    pub fn foreign(&self) -> bool {
        fn different(v: &[u8]) -> bool {
            (v.starts_with(b"HR") || v.starts_with(b"HM"))
                && v.get(2..4).is_some_and(|s| s != b"04")
                || v.starts_with(b"M") && v.get(1).is_some_and(|n| *n != 4)
        }
        self.modes.contains(&Mode::Foreign)
            || self.stage.as_deref().is_some_and(different)
            || self.mark.is_some_and(|m| different(&m.3))
            || self
                .book
                .iter()
                .chain(&self.temp)
                .any(|b| b.lines.iter().any(|l| different(&l.raw)))
    }
    pub fn classify(&self) -> Layout {
        if self.foreign() {
            return Layout::Unsafe;
        }
        use Layout::*;
        use Mode::*;
        let absent = self.modes == [Missing; 2];
        let initial = self.saved.is_empty()
            && self.book.as_ref().is_some_and(|b| {
                b.lines.len() == 1
                    && matches!(b.lines[0].event, Event::Start(None))
                    && b.scan().is_some()
            });
        if self.modes.iter().any(|x| matches!(x, Other | Failed | Key)) {
            return Unsafe;
        }
        if self.book.is_none() && self.mark.is_none() && self.saved.is_empty() && absent {
            return First;
        }
        if !(self.modes.contains(&Ax) || initial && absent) {
            return Unsafe;
        }
        let Some(b) = &self.book else { return Lost };
        if b.scan().is_none() {
            return Lost;
        }
        match b.lines[0].event {
            Event::Start(None) if !self.saved.is_empty() => return Lost,
            Event::Start(Some((r, _))) if !self.saved.contains_key(&r.archive) => return Lost,
            _ => (),
        }
        let Some(m) = self.mark else {
            return if initial && absent { Repair } else { Lost };
        };
        if Mark::parse(&m.bytes()) != Some(m) || m.0 != b.id {
            return Lost;
        }
        match b.mark().1.checked_sub(m.1) {
            Some(0) => Aligned,
            Some(1) if b.lines.len() > 1 && b.lines[b.lines.len() - 2].seq == m.1 => Repair,
            _ => Lost,
        }
    }
}
// Every persistent change is bracketed here, including the miniature file-system operations.
impl Machine {
    pub(super) fn io(&mut self, name: &'static str, change: impl FnOnce(&mut Memory)) -> bool {
        #[cfg(test)]
        {
            self.trace.push(name);
            let n = self.trace.len();
            if let Some((k, e)) = self.cut {
                if n == k && e != Cut::After {
                    if e == Cut::Full {
                        self.failure = Some(StorageError::Full)
                    }
                    if e == Cut::Short && name.contains("write") {
                        change(&mut self.mem);
                        match name {
                            "write-row" => self
                                .mem
                                .book
                                .as_mut()
                                .unwrap()
                                .lines
                                .last_mut()
                                .unwrap()
                                .raw
                                .truncate(17),
                            "write-copy" => self
                                .mem
                                .temp
                                .as_mut()
                                .unwrap()
                                .lines
                                .last_mut()
                                .unwrap()
                                .raw
                                .truncate(17),
                            _ => self.mem.stage = Some(vec![1]),
                        }
                    }
                    self.set(State::Unavailable);
                    return false;
                }
            }
        }
        let _ = name;
        change(&mut self.mem);
        #[cfg(test)]
        if self.cut == Some((self.trace.len(), Cut::After)) {
            self.set(State::Unavailable);
            return false;
        }
        true
    }
    pub(super) fn sync_point(&mut self, n: &'static str) -> bool {
        self.io(n, |_| {})
    }
    pub(super) fn clear_temp(&mut self) -> bool {
        if self.mem.temp.is_some()
            && (!self.io("remove-copy", |m| m.temp = None) || !self.sync_point("sync-journal"))
        {
            return false;
        }
        if self.mem.stage.is_some()
            && (!self.io("remove-stage", |m| m.stage = None)
                || !self.sync_point("sync-stage-parent"))
        {
            return false;
        }
        true
    }
    pub(super) fn marker(&mut self) -> bool {
        let m = self.mem.book.as_ref().unwrap().mark();
        self.io("write-head", |v| v.stage = Some(m.bytes()))
            && self.sync_point("sync-head")
            && self.io("rename-head", |v| {
                v.mark = Mark::parse(&v.stage.take().unwrap());
                if v.aligned() {
                    v.moving = None;
                }
            })
            && self.sync_point("sync-state")
            && self.mem.aligned()
    }
    pub(super) fn modes(&mut self) -> bool {
        for i in 0..2 {
            if self.mem.modes[i] != Mode::Ax
                && (!self.io("write-mode", |m| m.stage = Some(Mode::Ax.bytes()))
                    || !self.sync_point("sync-mode")
                    || !self.io("rename-mode", |m| {
                        m.modes[i] = Mode::parse(&m.stage.take().unwrap())
                    })
                    || !self.sync_point("sync-mode-parent"))
            {
                return false;
            }
        }
        self.mem.modes == [Mode::Ax; 2]
    }
    pub(super) fn archive(&mut self, r: Reference) -> bool {
        let id = r.archive;
        if id == 0 {
            return false;
        }
        if let Some(prior) = self.mem.moving {
            if prior != r || !self.mem.saved.contains_key(&id) {
                return false;
            }
            let (book, mark) = &self.mem.saved[&id];
            if book.is_some() == r.had_book && *mark == r.old {
                // Preserve an interrupted successor separately, without changing the root.
                if self.mem.book.is_some() || self.mem.mark.is_some() {
                    let Some(extra) = self.mint() else {
                        return false;
                    };
                    if self.mem.saved.contains_key(&extra)
                        || !self.io("stash-successor", |m| {
                            m.saved.insert(extra, (m.book.take(), m.mark.take()));
                        })
                        || !self.sync_point("sync-archive")
                    {
                        return false;
                    }
                }
                return true;
            }
            if book.is_some() && self.mem.book.is_some()
                || mark.is_some()
                || self.mem.mark != r.old
                || (book.is_some() || self.mem.book.is_some()) != r.had_book
            {
                return false;
            }
        } else if self.mem.ids().contains(&id)
            || id & GROUP == self.run() & GROUP
            || !self.io("mkdir-archive", |m| {
                m.moving = Some(r);
                m.saved.insert(id, (None, None));
            })
            || !self.sync_point("sync-archive-parent")
        {
            return false;
        }
        if self.mem.book.is_some()
            && (!self.io("move-book", |m| {
                m.saved.get_mut(&id).unwrap().0 = m.book.take()
            }) || !self.sync_point("sync-journal")
                || !self.sync_point("sync-archive"))
        {
            return false;
        }
        if self.mem.mark.is_some()
            && (!self.io("move-mark", |m| {
                m.saved.get_mut(&id).unwrap().1 = m.mark.take()
            }) || !self.sync_point("sync-state")
                || !self.sync_point("sync-archive"))
        {
            return false;
        }
        true
    }
    pub(super) fn write_copy(&mut self, b: Book) -> bool {
        let id = b.id;
        for l in &b.lines {
            if !self.io("write-copy", |m| {
                m.temp
                    .get_or_insert(Book { id, lines: vec![] })
                    .lines
                    .push(l.clone())
            }) {
                return false;
            }
        }
        self.sync_point("sync-copy")
            && self.sync_point("sync-journal")
            && self.mem.temp.as_ref() == Some(&b)
            && b.scan().is_some()
    }
    pub(super) fn erase(&mut self, id: Id, f: Fault) -> Reply {
        if !self.idle()
            || !self
                .items()
                .is_some_and(|m| m.get(&id).is_some_and(|x| x.closed && !x.erased))
        {
            return Reply::Rejected;
        }
        let original = self.mem.original();
        for step in [
            Step::Copy,
            Step::VerifyCopy,
            Step::Swap,
            Step::EraseMark,
            Step::Reread,
            Step::NoOldCopy,
        ] {
            if f == Fault::Stop(step) {
                self.stop()
            }
            if f == Fault::Fail(step)
                && matches!(step, Step::Copy | Step::VerifyCopy)
                && self.clear_temp()
                && original == self.mem.original()
            {
                return Reply::Unchanged;
            }
            if f == Fault::Crash(step) || f == Fault::Fail(step) {
                self.set(State::Unavailable);
                return Reply::Interrupted;
            }
            let ok = match step {
                Step::Copy => {
                    let mut b = self.mem.book.clone().unwrap();
                    for l in &mut b.lines {
                        if l.item == id {
                            match &mut l.event {
                                Event::Before(d) => *d = None,
                                Event::Close(t) => *t = None,
                                Event::Result(o) => *o = Outcome::Unknown,
                                _ => (),
                            }
                            l.seal(b.id)
                        }
                    }
                    b.push(self.run(), id, Event::Erase);
                    self.write_copy(b)
                }
                Step::VerifyCopy => self.mem.temp.as_ref().and_then(Book::scan).is_some(),
                Step::Swap => {
                    self.io("swap-copy", |m| m.book = m.temp.take())
                        && self.sync_point("sync-journal")
                }
                Step::EraseMark => self.marker(),
                Step::Reread => self.items().is_some_and(|m| m[&id].erased),
                Step::NoOldCopy => self.mem.temp.is_none() && self.mem.stage.is_none(),
                _ => false,
            };
            if !ok {
                self.set(State::Unavailable);
                return Reply::Interrupted;
            }
        }
        Reply::Erased
    }
}
