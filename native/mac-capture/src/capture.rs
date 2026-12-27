//! The rules. Every capture has its own store, so a late picture of an old one has no way into a new one.
use crate::{
    End, Frame, Mode, News, Running, Source, State, Stop, Tag, Target, Time, Title, LIVE,
    LONGEST_SIDE, SEC,
};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::Duration;

/// How often the watch looks at the stop. Until then nothing is taken in or handed over anyway.
const LOOK_EVERY: Duration = Duration::from_millis(50);
/// How often the watch asks for the permission and the window.
pub(crate) const CHECK_EVERY: u64 = SEC / 2;
/// A capture that brings no picture for this long has failed.
pub(crate) const FIRST_PICTURE: u64 = 5 * SEC;
/// How long macOS may take to answer a start or an end.
pub(crate) const ANSWER: u64 = 2 * SEC;
/// Provisional: when no check of the permission and the window succeeded for this long, the capture ends.
pub(crate) const CHECK_LATE: u64 = 2 * SEC;
/// Rounding between readings of a clock.
pub(crate) const ROUNDING: u64 = SEC / 20;

struct Held<P> {
    frame: Option<Frame<P>>,
    /// Since when nothing newer is known: the time of the last picture or of the last "still the same".
    news: Option<u64>,
    /// The window may look different by now: macOS sent no picture, or one that we could not use.
    /// Then "still the same" is not about ours. Only a new picture ends this.
    missed: bool,
    /// The last check could not read the title or the size of the window. The next good one ends this.
    unread: bool,
    count: u64,
}

pub(crate) struct Store<P> {
    target: Target,
    generation: u64,
    mode: Mode,
    stop: Arc<Stop>,
    slept: u64,
    /// When the last good check of the permission and the window was asked for. 0 until the capture runs.
    checked: AtomicU64,
    /// Once there is a reason, nothing is taken in or handed over any more.
    end: OnceLock<End>,
    /// The first thing that became known about the permission. Apart from `end`, because a capture that
    /// already ended for another reason still has to tell it.
    permission: OnceLock<End>,
    /// The watch asks about the permission and the window, and not every answer is in yet.
    asking: AtomicBool,
    /// macOS itself said that it no longer captures.
    gone: AtomicBool,
    settled: AtomicBool,
    /// The thread of the watch, to wake it up.
    watch: OnceLock<thread::Thread>,
    held: Mutex<Held<P>>,
}

impl<P> Held<P> {
    /// The window can be seen, and it looks like the picture that we have.
    fn is_live(&self, now: Time) -> bool {
        let fresh = |at| now.uptime.saturating_sub(at) < LIVE;
        !self.missed && self.news.is_some_and(fresh)
    }
}

impl<P> Store<P> {
    fn held(&self) -> MutexGuard<'_, Held<P>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keeps what an end says about the permission, also when the capture already ended.
    fn note(&self, end: End) {
        if matches!(
            end,
            End::NoPermission | End::PermissionLost | End::CheckLate
        ) {
            let _ = self.permission.set(end); // The first one stays.
        }
    }

    fn close(&self, end: End) {
        self.note(end);
        let _ = self.end.set(end);
        self.held().frame = None;
    }

    /// Everyone who takes in or hands over a picture goes through here. Nothing after a stop, a
    /// cancellation or any other end. `close` sets the reason and then waits for the lock, so what is put
    /// in under it is removed then.
    fn if_open(&self, now: Time) -> Option<MutexGuard<'_, Held<P>>> {
        let mut held = self.held();
        let checked = self.checked.load(SeqCst);
        let late = checked != 0 && now.uptime >= checked + CHECK_LATE;
        let end = if self.stop.is_requested() {
            Some(End::Stopped)
        } else if now.slept > self.slept + SEC / 10 {
            Some(End::Slept)
        } else if late {
            Some(End::CheckLate)
        } else {
            self.permission.get().copied()
        };
        if let Some(end) = end {
            // The first reason stays. After it the time alone says nothing: nobody checks any more.
            if self.end.set(end).is_ok() {
                self.note(end);
            }
        }
        // But a question that is still out is late, whatever ended the capture meanwhile.
        if late && self.asking.load(SeqCst) {
            self.note(End::CheckLate);
        }
        if self.end.get().is_some() {
            held.frame = None;
            return None;
        }
        Some(held)
    }

    /// Not while holding the lock.
    fn is_open(&self, now: Time) -> bool {
        self.if_open(now).is_some()
    }

    /// Writes down a good check that was asked for at `asked`. `now` was read after the answer, and the
    /// check before this one decides first: an answer that came too late does not count. The lock is kept
    /// until it is written. An end that comes in between stays, because nothing ever takes back a reason.
    fn confirm(&self, now: Time, asked: u64) {
        if let Some(mut held) = self.if_open(now) {
            held.unread = false;
            self.checked.store(asked, SeqCst);
        }
    }

    fn end(&self) -> End {
        self.end.get().copied().unwrap_or(End::Failed)
    }
}

/// Numbers of `SCFrameStatus`.
pub(crate) const COMPLETE: i64 = 0;
pub(crate) const IDLE: i64 = 1;
pub(crate) const STARTED: i64 = 4;

/// Where a source puts what macOS sends. It belongs to one capture for good.
pub struct Sink<P>(Arc<Store<P>>);

impl<P> Clone for Sink<P> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<P> Sink<P> {
    /// False after a stop, a cancellation or any other end. Ask right before the start.
    pub fn is_open(&self, now: Time) -> bool {
        self.0.is_open(now)
    }

    /// Every sample of macOS comes in here. `status` is the number of `SCFrameStatus` and `at` the time
    /// that macOS gave to it. Only picture, first picture and "did not change" mean that the window can be seen.
    pub fn notice(
        &self,
        now: Time,
        status: Option<i64>,
        at: Option<u64>,
        image: impl FnOnce() -> Option<(usize, usize, P)>,
    ) {
        match status {
            Some(COMPLETE | STARTED) => self.frame(now, at, image()),
            Some(IDLE) => self.still(now, at),
            _ => self.0.held().missed = true,
        }
    }

    /// A new picture. Without a usable time or image we know only that ours is old.
    fn frame(&self, now: Time, shown: Option<u64>, image: Option<(usize, usize, P)>) {
        if image
            .as_ref()
            .is_some_and(|(w, h, _)| *w.max(h) > LONGEST_SIDE || *w.min(h) == 0)
        {
            return self.0.close(End::Failed);
        }
        let Some(mut held) = self.0.if_open(now) else {
            return;
        };
        if self.0.mode == Mode::Once && held.news.is_some() {
            return;
        }
        let shown =
            shown.filter(|&t| t <= now.uptime + ROUNDING && held.news.is_none_or(|old| t > old));
        let (Some(shown), Some((width, height, picture))) = (shown, image) else {
            held.missed = true;
            return;
        };
        held.count += 1;
        let tag = Tag {
            target: self.0.target.clone(),
            generation: self.0.generation,
            number: held.count,
            shown,
        };
        held.frame = Some(Frame {
            tag,
            width,
            height,
            picture,
        });
        held.news = Some(shown);
        held.missed = false;
    }

    /// macOS says that the window did not change.
    fn still(&self, now: Time, at: Option<u64>) {
        let (Some(mut held), Some(at)) = (self.0.if_open(now), at) else {
            return;
        };
        let newer = held.news.is_some_and(|old| at > old);
        if newer && at <= now.uptime + ROUNDING {
            held.news = Some(at);
        }
    }

    /// macOS ended the capture, or did not start it.
    pub fn gone(&self, end: End) {
        self.0.note(end); // First, because after the next line the watch may call the capture settled.
        self.0.gone.store(true, SeqCst);
        self.0.close(end);
    }
}

/// Asks about a capture and ends it, from any thread and also after the capture itself was let go.
/// So whoever answers for "everything is stopped" keeps this until `is_settled`.
pub struct Handle<S: Source> {
    source: Arc<S>,
    store: Arc<Store<S::Picture>>,
}

impl<S: Source> Clone for Handle<S> {
    fn clone(&self) -> Self {
        Self {
            source: self.source.clone(),
            store: self.store.clone(),
        }
    }
}

/// One capture of one window. Letting go of it ends it.
pub struct Capture<S: Source> {
    handle: Handle<S>,
    /// The last picture that was handed over, and the last time that was given out.
    number: u64,
    given: Option<(u64, f64)>,
}

impl<S: Source> Capture<S> {
    /// Returns at once. The state is `Ready` until the first picture or the end.
    pub fn open(source: Arc<S>, stop: Arc<Stop>, target: Target, title: Title, mode: Mode) -> Self {
        let (capture, watch) = Self::parts(source, stop, target, title, mode);
        let store = &capture.handle.store;
        let run = move || {
            let mut watch = watch(); // Made here, so nothing that it starts ever changes the thread.
            while watch.step() {
                thread::park_timeout(LOOK_EVERY);
            }
        };
        match thread::Builder::new()
            .name("window-capture".into())
            .spawn(run)
        {
            Ok(watch) => {
                let _ = store.watch.set(watch.thread().clone());
            }
            Err(_) => {
                store.close(End::Failed);
                store.settled.store(true, SeqCst); // There is no watch, so nothing began.
            }
        }
        capture
    }

    pub(crate) fn parts(
        source: Arc<S>,
        stop: Arc<Stop>,
        target: Target,
        title: Title,
        mode: Mode,
    ) -> (Self, impl FnOnce() -> Watch<S> + Send) {
        static GENERATION: AtomicU64 = AtomicU64::new(1);
        let now = source.now();
        let store = Arc::new(Store {
            target,
            generation: GENERATION.fetch_add(1, SeqCst),
            mode,
            stop,
            slept: now.slept,
            checked: AtomicU64::new(0),
            end: OnceLock::new(),
            permission: OnceLock::new(),
            asking: AtomicBool::new(false),
            gone: AtomicBool::new(false),
            settled: AtomicBool::new(false),
            watch: OnceLock::new(),
            held: Mutex::new(Held {
                frame: None,
                news: None,
                missed: false,
                unread: false,
                count: 0,
            }),
        });
        let (its_source, its_store) = (source.clone(), store.clone());
        let watch = move || Watch {
            source: its_source,
            store: its_store,
            title,
            looks: None,
            phase: Phase::New,
            opened: now.uptime,
        };
        let capture = Self {
            handle: Handle { source, store },
            number: 0,
            given: None,
        };
        (capture, watch)
    }

    pub fn handle(&self) -> Handle<S> {
        self.handle.clone()
    }

    /// Hands over the newest picture if it is new, else says whether the window still looks the same.
    /// `draw` borrows the picture. New pictures wait for it, so it has to be quick and must not call back.
    pub fn look(&mut self, draw: impl FnOnce(&Frame<S::Picture>)) -> News {
        let Handle { source, store } = &self.handle;
        let now = source.now();
        let Some(held) = store.if_open(now) else {
            return News::End(store.end());
        };
        if held.missed {
            return News::Nothing; // The page would count what we have as live.
        }
        let new = held.frame.as_ref().filter(|f| f.tag.number > self.number);
        let Some(at) = new.map(|f| f.tag.shown).or(held.news) else {
            return News::Nothing;
        };
        if new.is_none() && self.given.is_some_and(|(old, _)| at <= old) {
            return News::Nothing;
        }
        // The page drops a time that does not grow. If it dropped a picture and took the next "still the
        // same", it would show an old picture as live. So a small step back is evened out, a large one ends it.
        let mut at_ms = now.wall_ms - (now.uptime as f64 - at as f64) / 1e6;
        if let Some((_, old)) = self.given.filter(|&(_, old)| at_ms <= old) {
            if old - at_ms > ROUNDING as f64 / 1e6 {
                drop(held);
                store.close(End::ClockChanged);
                return News::End(store.end());
            }
            at_ms = old + 0.01;
        }
        self.given = Some((at, at_ms));
        let Some(frame) = new else {
            return News::Still { at_ms };
        };
        self.number = frame.tag.number;
        draw(frame);
        drop(held);
        if !store.is_open(source.now()) {
            return News::End(store.end()); // It ended while drawing: the caller removes the picture.
        }
        if store.mode == Mode::Once {
            store.close(End::Done);
        }
        News::Frame { at_ms }
    }
}

impl<S: Source> std::ops::Deref for Capture<S> {
    type Target = Handle<S>;
    fn deref(&self) -> &Handle<S> {
        &self.handle
    }
}

impl<S: Source> Handle<S> {
    pub fn state(&self) -> State {
        let now = self.source.now();
        match self.store.if_open(now) {
            Some(held) if held.is_live(now) => State::Live,
            Some(held) if held.news.is_some() => State::Frozen,
            Some(_) => State::Ready,
            None => self.store.end().state(),
        }
    }

    /// For the judging side: while this is false, nothing may be entered into the window.
    /// Also false when the last check could not read the title or the size, although the state stays
    /// `Live`. This alone is no end: it is over as soon as the same title and size are read again.
    pub fn is_observable(&self) -> bool {
        let now = self.source.now();
        let held = self.store.if_open(now);
        held.is_some_and(|held| held.is_live(now) && !held.unread)
    }

    /// Whether this is the newest picture of the open capture, of the same window, and live.
    /// Anything else must not support an approval or the check of a result. So like `is_observable` it is
    /// false while the last check could not read the title or the size.
    pub fn is_current(&self, tag: &Tag) -> bool {
        let now = self.source.now();
        self.store.if_open(now).is_some_and(|held| {
            held.is_live(now) && !held.unread && held.frame.as_ref().is_some_and(|f| f.tag == *tag)
        })
    }

    /// Whether a usable picture ever came, so the permission was there. It stays true after the end.
    pub fn had_picture(&self) -> bool {
        self.store.held().news.is_some()
    }

    /// Why nothing more comes, or nothing while the capture is open. This also notices what the watch
    /// cannot say itself, such as `CheckLate` when macOS does not answer it.
    pub fn end(&self) -> Option<End> {
        let open = self.store.is_open(self.source.now());
        (!open).then(|| self.store.end())
    }

    /// What became known about the permission: `NoPermission`, `PermissionLost` or `CheckLate`. Unlike `end`
    /// it is there whatever ended the capture first, and it never changes or goes away. Like `end` this
    /// also notices a question that macOS does not answer. It only tells, it opens nothing.
    pub fn permission_trouble(&self) -> Option<End> {
        self.store.is_open(self.source.now());
        self.store.permission.get().copied()
    }

    /// Ends only this capture. The held picture is gone when this returns.
    pub fn cancel(&self) {
        self.store.close(End::Cancelled);
        if let Some(watch) = self.store.watch.get() {
            watch.unpark();
        }
    }

    /// True once macOS confirmed that it no longer captures, or nothing was started.
    /// It stays false when macOS gave no answer. Part of "everything is stopped".
    pub fn is_settled(&self) -> bool {
        self.store.settled.load(SeqCst)
    }
}

impl<S: Source> Drop for Capture<S> {
    fn drop(&mut self) {
        self.cancel();
    }
}

enum Phase<R> {
    New,
    Running(R),
    /// Since when we wait for the answer to the start, and since when for the answer to the end.
    Ending(R, u64, Option<u64>),
    Over,
}

/// The title and the size of a window. Never in a log, so there is no `Debug` around it.
type Looks = (String, (f64, f64));

/// Starts the capture, watches it and ends it, all on one thread.
pub(crate) struct Watch<S: Source> {
    source: Arc<S>,
    store: Arc<Store<S::Picture>>,
    title: Title,
    /// The title and the size right before the start.
    looks: Option<Looks>,
    phase: Phase<S::Running>,
    opened: u64,
}

impl<S: Source> Watch<S> {
    /// One look. False when there is nothing left to do.
    pub(crate) fn step(&mut self) -> bool {
        let now = self.source.now();
        self.phase = match std::mem::replace(&mut self.phase, Phase::Over) {
            Phase::New => match self.begin(now) {
                Ok(running) => {
                    self.store.confirm(self.source.now(), now.uptime);
                    Phase::Running(running)
                }
                Err(end) => {
                    self.store.close(end);
                    self.settled()
                }
            },
            Phase::Running(running) => {
                if let Some(end) = self.trouble(now) {
                    self.store.close(end);
                }
                let now = self.source.now(); // The questions can take a while.
                if self.store.is_open(now) {
                    Phase::Running(running)
                } else {
                    self.finish(running, now.uptime, None, now)
                }
            }
            Phase::Ending(running, since, asked) => self.finish(running, since, asked, now),
            Phase::Over => Phase::Over,
        };
        !matches!(self.phase, Phase::Over)
    }

    fn begin(&mut self, now: Time) -> Result<S::Running, End> {
        if !self.store.is_open(now) {
            return Err(self.store.end());
        }
        if !self.source.supported() {
            return Err(End::Unsupported);
        }
        // Even the list of windows counts as capturing, so this comes first.
        if !self.source.permitted() {
            return Err(End::NoPermission);
        }
        // The list of ScreenCaptureKit is compared with the same title in `Source::begin`. Both have to agree.
        let linked = self.window()?.filter(|(title, _)| self.title.is(title));
        self.looks = Some(linked.ok_or(End::TargetUnknown)?);
        let sink = Sink(self.store.clone());
        self.source
            .begin(&self.store.target, &self.title, self.store.mode, sink)
    }

    /// The window with its owner, checked. Nothing when its title or size could not be read.
    fn window(&self) -> Result<Option<Looks>, End> {
        let target = &self.store.target;
        let owner = self.source.owner(target.window_id)?;
        owner.check(target)?;
        Ok(owner.title.zip(owner.size))
    }

    fn trouble(&self, now: Time) -> Option<End> {
        if !self.store.is_open(now) {
            return None;
        }
        if now.uptime >= self.opened + FIRST_PICTURE && self.store.held().news.is_none() {
            return Some(End::Failed);
        }
        if now.uptime < self.store.checked.load(SeqCst) + CHECK_EVERY {
            return None;
        }
        // When a question dies, this stays: its answer never comes, so it gets late.
        self.store.asking.store(true, SeqCst);
        let answer = if self.source.permitted() {
            self.window()
        } else {
            Err(End::PermissionLost)
        };
        let after = self.source.now();
        // Kept before anyone looks whether the capture is still open.
        if let Err(end) = answer {
            self.store.note(end);
        }
        // The time limit, a stop and sleep come before whatever the answer says. A late answer is noted
        // here, while the question still counts as being out.
        let open = self.store.is_open(after);
        self.store.asking.store(false, SeqCst);
        if !open {
            return None;
        }
        match answer {
            Err(end) => Some(end),
            // macOS also keeps the title to itself when the permission is gone. So this is no good check,
            // nothing may be entered from now on, and when it stays like this the end is `CheckLate`.
            Ok(None) => {
                self.store.held().unread = true;
                None
            }
            Ok(looks) if looks != self.looks => Some(End::WindowChanged),
            Ok(_) => {
                self.store.confirm(after, now.uptime);
                None
            }
        }
    }

    /// An end that is asked for before the start was answered could be refused, and the capture would go on.
    fn finish(
        &self,
        running: S::Running,
        since: u64,
        asked: Option<u64>,
        now: Time,
    ) -> Phase<S::Running> {
        if self.store.gone.load(SeqCst) {
            return self.settled();
        }
        let Some(asked) = asked else {
            if !running.answered() && now.uptime < since + ANSWER {
                return Phase::Ending(running, since, None);
            }
            running.end();
            return Phase::Ending(running, since, Some(now.uptime));
        };
        match running.ended() {
            Some(true) => self.settled(),
            None if now.uptime < asked + ANSWER => Phase::Ending(running, since, Some(asked)),
            _ => Phase::Over, // No confirmed end: `is_settled` stays false.
        }
    }

    fn settled(&self) -> Phase<S::Running> {
        self.store.settled.store(true, SeqCst);
        Phase::Over
    }
}

/// Also after a panic in the watch: without a watch nothing may stay open.
impl<S: Source> Drop for Watch<S> {
    fn drop(&mut self) {
        self.store.close(End::Failed);
    }
}

#[cfg(test)]
mod inside;
