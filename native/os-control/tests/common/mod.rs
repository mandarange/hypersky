//! What the three files next to this folder share. `cargo` starts each of them as a process of its own, and
//! [`Control::open`] asks once in a process. So each file is one run of the app and has one test: a second one
//! in the same file would find the question used up.
//!
//! Everything in here is a fake. None of it touches macOS, a file or another process.
use os_control::*;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

pub type Opened = Result<(Control, StopPlace, Receiver<Report>), Closed>;

#[derive(Default)]
struct Seen {
    asked: AtomicUsize,
    read: AtomicUsize,
    made: AtomicUsize,
}

/// Says that an earlier run is alive, or that nobody else is there.
struct Asker {
    seen: Arc<Seen>,
    alive: bool,
}

impl EarlierRun for Asker {
    type Place = Here;

    fn ask(self, _: Once) -> Earlier<Here> {
        self.seen.asked.fetch_add(1, SeqCst);
        if self.alive {
            Earlier::Alive
        } else {
            Earlier::Ended(Here(self.seen))
        }
    }
}

struct Here(Arc<Seen>);

impl Place for Here {
    type Gate = Sure;

    fn read(self) -> Record<Sure> {
        self.0.read.fetch_add(1, SeqCst);
        Record::Settled(Sure)
    }
}

struct Sure;

impl Gate for Sure {
    fn still_ours(&mut self) -> Result<(), NotSure> {
        Ok(())
    }

    fn begin(&mut self) -> Result<(), NotSure> {
        Ok(())
    }

    fn end(&mut self, _: Mark) -> Result<(), NotSure> {
        Ok(())
    }
}

/// A Mac that says nothing. No test in here has a task, so nobody asks it.
pub struct Nothing;

impl Os for Nothing {
    fn trusted(&mut self) -> Option<bool> {
        None
    }

    fn identify(&mut self, _: i32) -> Option<Owner> {
        None
    }

    fn read(&mut self, _: &WindowRef) -> Result<Reading, OsError> {
        Err(OsError(0))
    }

    fn look(&mut self, _: &WindowRef, _: ElementId) -> Result<Look, OsError> {
        Err(OsError(0))
    }

    fn secure_input(&mut self) -> Option<bool> {
        None
    }

    fn touched(&mut self, _: u64) -> Result<Heard, OsError> {
        Err(OsError(0))
    }

    fn composed(&mut self, _: ElementId, _: u64) -> Result<Heard, OsError> {
        Err(OsError(0))
    }

    fn send(&mut self, _: ElementId, _: &Input) -> Result<(), OsError> {
        Err(OsError(0))
    }
}

pub struct Clock(pub Instant);

impl Host for Clock {
    fn now(&self) -> Option<u64> {
        u64::try_from(self.0.elapsed().as_millis()).ok()
    }

    fn sleeps(&self) -> Option<u64> {
        Some(0)
    }

    fn pause(&self, ms: u64) {
        thread::sleep(Duration::from_millis(ms));
    }
}

/// The app starts. Returns what came of it and how often, by then, somebody was asked, the record was read, and
/// something that talks to macOS was made.
pub fn open(alive: bool, stop: Arc<Stop>) -> (Opened, [usize; 3]) {
    let seen = Arc::new(Seen::default());
    let earlier = Asker {
        seen: seen.clone(),
        alive,
    };
    let host = Arc::new(Clock(Instant::now()));
    let maker = seen.clone();
    let make_os = move || {
        maker.made.fetch_add(1, SeqCst);
        Nothing
    };
    let opened = Control::open(earlier, || true, stop, host, make_os);
    let times = [&seen.asked, &seen.read, &seen.made].map(|times| times.load(SeqCst));
    (opened, times)
}
