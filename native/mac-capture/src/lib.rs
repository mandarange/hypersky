//! Pictures of one window. The newest picture stays in memory and never leaves this process.
//!
//! `Capture` holds the rules and works with any `Source`, so the tests use a made-up one.
//! `System` is the real source. It is the only place that talks to macOS.
#![deny(unsafe_code)]

mod capture;
#[cfg(target_os = "macos")]
#[allow(unsafe_code)] // Every call into macOS is here.
mod mac;
#[cfg(not(target_os = "macos"))]
mod other;
mod owner;
#[cfg(test)]
mod tests;

pub use capture::{Capture, Handle, Sink};
/// The emergency stop is the existing one, not a copy.
pub use hypersky_emergency::Stop;
#[cfg(target_os = "macos")]
pub use mac::{Picture, System};
#[cfg(not(target_os = "macos"))]
pub use other::System;
pub use owner::Owner;

/// One second in nanoseconds.
pub const SEC: u64 = 1_000_000_000;
/// Provisional, and the same as in the page: without news for this long a picture is not live.
pub const LIVE: u64 = 2 * SEC;
/// The longest side of a picture in pixels. A larger window is scaled down by macOS.
pub const LONGEST_SIDE: usize = 1920;
pub const PICTURES_PER_SECOND: i32 = 10;
/// How many pictures macOS may keep ready: one that we hold, one waiting, one being drawn.
/// The SDK header allows 8 at most.
pub const QUEUE: isize = 3;

/// The one window that a task works with. `generation` grows when the owner links a window anew.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub pid: i32,
    /// When the process started, in microseconds since 1970. It tells a reused pid apart.
    pub started: u64,
    pub bundle_id: String,
    pub window_id: u32,
    pub generation: u64,
}

/// The title that the window had when it was linked. It has no `Debug`, so it cannot reach a log.
pub struct Title(String);

impl Title {
    /// A window without a readable title is not linked by its place alone.
    pub fn new(text: String) -> Option<Self> {
        (!text.is_empty()).then_some(Self(text))
    }

    pub fn is(&self, text: &str) -> bool {
        self.0 == text
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Stream,
    /// The first picture ends it.
    Once,
}

/// What the page shows. The names are the ones that the page uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Ready,
    Live,
    /// The last picture is old. Never shown as live.
    Frozen,
    Lost,
    NoPermission,
    Unsupported,
}

/// Why nothing more comes. The first reason stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// The emergency stop.
    Stopped,
    /// This task was cancelled, or its owner let go of the capture.
    Cancelled,
    /// The one picture that was asked for has been handed over.
    Done,
    /// There was no permission, and nothing was started.
    NoPermission,
    /// The permission was there and is gone. The judging side treats this as a stop of everything.
    PermissionLost,
    /// For too long nobody could check the permission and the window. To be judged like `PermissionLost`.
    CheckLate,
    Unsupported,
    /// This app is never captured. See `Owner`.
    Excluded,
    /// Nothing speaks against this app, but this version does not touch it. See `os_control::is_allowed`.
    NotAllowed,
    /// The app does not share this window. The whole screen is no substitute.
    NotShared,
    /// The window or its app is gone or is another one now.
    TargetChanged,
    /// Not exactly one window fits, or something about it could not be read.
    TargetUnknown,
    /// Still the same window, but with another title or size. No picture from before may be used, and the
    /// size of new ones would not fit. After a new size a new capture may be opened. A window with a new
    /// title has to be linked anew first.
    WindowChanged,
    /// The user or macOS ended the capture. It is not started again.
    EndedOutside,
    /// The Mac slept, so nobody can say how old a waiting picture is.
    Slept,
    /// The time of day was set back, so the page could not tell old from new.
    ClockChanged,
    Failed,
}

impl End {
    /// The meaning of an error number of ScreenCaptureKit.
    pub fn of_error(code: isize) -> Self {
        match code {
            -3801 => Self::PermissionLost, // We only start when the permission is there.
            -3817 | -3821 => Self::EndedOutside,
            _ => Self::Failed,
        }
    }

    pub fn state(self) -> State {
        match self {
            Self::NoPermission | Self::PermissionLost => State::NoPermission,
            Self::Unsupported | Self::Excluded | Self::NotAllowed | Self::NotShared => {
                State::Unsupported
            }
            _ => State::Lost,
        }
    }
}

/// One moment on all clocks.
#[derive(Clone, Copy, Debug)]
pub struct Time {
    /// Nanoseconds on the clock of the display times. It stands still in sleep.
    pub uptime: u64,
    /// Nanoseconds that the Mac has slept since it started.
    pub slept: u64,
    /// Milliseconds since 1970, as in `Date.now()`.
    pub wall_ms: f64,
}

/// Belongs to every picture and says which one it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag {
    pub target: Target,
    /// Every capture has its own number in this process.
    pub generation: u64,
    pub number: u64,
    /// When the window looked like this, on the clock of `Time::uptime`.
    pub shown: u64,
}

/// It has no `Debug` and no copy of the picture.
pub struct Frame<P> {
    pub tag: Tag,
    pub width: usize,
    pub height: usize,
    pub picture: P,
}

/// What `Capture::look` found since the last look. `at_ms` always grows and fits `Date.now()`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum News {
    Nothing,
    /// A new picture was handed over.
    Frame {
        at_ms: f64,
    },
    /// The window still looks like the last picture.
    Still {
        at_ms: f64,
    },
    /// Remove the picture. Nothing more comes.
    End(End),
}

/// The border to the operating system.
pub trait Source: Send + Sync + 'static {
    type Picture: Send + 'static;
    type Running: Running;
    fn now(&self) -> Time;
    fn supported(&self) -> bool;
    /// Only asks. Never opens a prompt.
    fn permitted(&self) -> bool;
    /// Who owns the window now. The error is `TargetChanged` when it is gone, else `TargetUnknown`.
    fn owner(&self, window_id: u32) -> Result<Owner, End>;
    /// Finds exactly this window and starts. An error means that nothing was started.
    fn begin(
        &self,
        target: &Target,
        title: &Title,
        mode: Mode,
        sink: Sink<Self::Picture>,
    ) -> Result<Self::Running, End>;
}

/// Something that macOS is doing for us. It stays on the thread that began it, so it need not be `Send`.
pub trait Running {
    /// macOS answered the start, with yes or no.
    fn answered(&self) -> bool;
    fn end(&self);
    /// Whether macOS confirmed the end. `None` while there is no answer.
    fn ended(&self) -> Option<bool>;
}

/// The size of the picture in pixels for a window in points, or nothing when that makes no sense.
pub fn picture_size(width: f64, height: f64, scale: f64) -> Option<(usize, usize)> {
    let (w, h) = (width * scale, height * scale);
    if !(w.is_finite() && h.is_finite() && w >= 1.0 && h >= 1.0) {
        return None;
    }
    let fit = (LONGEST_SIDE as f64 / w.max(h)).min(1.0);
    Some(((w * fit).max(1.0) as usize, (h * fit).max(1.0) as usize))
}
