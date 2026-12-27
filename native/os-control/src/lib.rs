//! Several tasks share one Mac: who may send an input, when, and what became of it.
//!
//! This crate makes no call into macOS. [`Os`] is the place where those calls will be, and the tests put a
//! fake there. There is one [`Control`] for the whole app, and it uses the emergency stop that already exists.
#![forbid(unsafe_code)]

mod action;
mod control;
mod exclude;
mod facts;
mod report;
#[cfg(test)]
mod tests;
mod text;

pub use action::{Action, Input, Never, Planned, Way};
pub use control::{
    ApprovalId, Control, NobodyKnows, Proposal, ProposalId, StopHandle, StopPlace, TaskId,
};
pub use exclude::{is_allowed, judge, KnownApp, Rule};
pub use facts::{
    Body, Content, Element, ElementId, Field, Found, Heard, Look, Observation, Owner, Reading,
    Rect, Role, User, WindowRef,
};
/// The emergency stop is the existing one, not a copy.
pub use hypersky_emergency::Stop;
pub use report::{Cancel, Outcome, Phase, Reason, Refused, Report, StopState, Totals};
pub use text::{units, Text};

// All times are milliseconds on the clock of `Host`. A limit counts as passed when it is reached exactly.

/// From the start mark, once it is certain, to the input itself. What the disk takes before that does not count.
pub const BUDGET: u64 = 100;
/// The stop receiver counts as lost after this much silence.
pub const SIGNAL: u64 = 500;
/// From an approval to its input. It counts from the release of the button.
pub const APPROVAL: u64 = 30_000;
/// From the beginning of a reading to a proposal that is made from it. It is not [`APPROVAL`], and one can
/// change without the other. Only an assumption so far.
pub const SEEN: u64 = 30_000;
/// From the beginning of the second reading, the one for the proposal, to showing the approval.
pub const DISPLAY: u64 = 2_000;
/// From showing the approval until the answer of the person arrives here.
pub const CHOICE: u64 = 120_000;
/// The person at the Mac has to be quiet for longer than this before an input.
pub const IDLE: u64 = 1_000;
/// How long the change after an input may take.
pub const CONFIRM: u64 = 1_000;
/// Between two looks for that change.
pub const PAUSE: u64 = 50;
/// From an input into a body to the first reading of it that may count. An earlier reading has to have shown
/// the change as well. The app may still change the text on its own until then. Only an assumption so far: a
/// real Mac has to show whether it is long enough.
pub const SETTLE: u64 = 500;
/// Nobody waits longer than this for one job. A call that hangs still blocks the line until it returns.
pub const STUCK: u64 = 2_000;
/// So many inputs of one task in a row while another task waits. It is about taking turns and allows nothing:
/// every input needs its own approval.
pub const IN_A_ROW: u32 = 3;
/// UTF-16 units of one filled field or body.
pub const FILL: usize = 20;
/// Elements of one reading, and UTF-16 units of one text in it. More is cut off and marked.
pub const MAX_ELEMENTS: usize = 1_000;
pub const MAX_TEXT: usize = 2_000;

/// The calls into macOS. One value lives in one thread of its own, never in the main thread, and makes one
/// call at a time.
///
/// Everything except `send` only reads: it writes no attribute, performs no action, and brings nothing to the
/// front. Nothing in here asks for a permission.
///
/// Nothing here can notice an answer that is wrong. So whoever answers `read` and `look` promises:
///
/// - What could not be read is never told as something else. A role that nobody could read is not
///   [`Role::Other`], which only means: it was read, and it is none of the others. A name that nobody could
///   read is not an empty one, which only means: it was read, and there is none.
/// - An element of which the role or the name could not be read is not left out in silence. The whole reading
///   fails, or it is `truncated`.
/// - A text field of one line of which nobody knows whether it is a password field stays a field, and `secret`
///   is `None`. That it is one is told with `secret` and never with a role that is missing.
/// - A body that was not read keeps [`Role::TextBody`]. Its content is [`Content::Other`], and
///   [`Found::words`] is `None`.
/// - `secret` is `Some(false)` only if what tells a password field was read and says that it is none. An error
///   or no answer is `None`.
/// - Only what macOS calls a text field of one line is a field, and only what it calls text of several lines is
///   a body. Anything else that a person can type into, or that may be such a thing, has [`Role::Other`],
///   [`Content::Other`], and `words` that are `None`: never an empty text, and never a field, because a field
///   can be filled.
/// - `words` are an empty text only if macOS said that there is nothing to show. An error, no answer, or a
///   value that is no text is `None`.
/// - `Reading::secure_input` is `Some(false)` only if it was off before the first element was read and again
///   after the last one. If it was on in between and off again, this does not notice it.
/// - Nothing is left out in silence, for whatever reason. If a part of the window could not be listed, the
///   whole reading fails, or it is `truncated`.
pub trait Os: 'static {
    /// Whether macOS lets us use accessibility. `None` if there is no answer.
    fn trusted(&mut self) -> Option<bool>;
    /// Who runs under this process number right now.
    fn identify(&mut self, pid: i32) -> Option<Owner>;
    /// The elements of a window. As long as nothing changes, they come in the same order every time.
    fn read(&mut self, window: &WindowRef) -> Result<Reading, OsError>;
    /// One element and everything around it, in one go. What changes fastest is read last: the selection, the
    /// person at the Mac, the keys that are held down.
    ///
    /// It fails if the element could not be read. A `name` that is `None` was read, and still nobody knows it.
    fn look(&mut self, window: &WindowRef, element: ElementId) -> Result<Look, OsError>;
    /// Whether macOS protects what is typed right now. `None` if there is no answer, and that counts as on.
    ///
    /// It asks for this and for nothing else: no permission, no window, no element, no text, no name of an
    /// app, and not who turned it on. It is asked right before an observation may leave the Mac. The secure
    /// input that `read` and `look` tell is still theirs to tell.
    ///
    /// Nothing answers it by default, so nobody can forget it.
    fn secure_input(&mut self) -> Option<bool>;
    /// Whether the person at the Mac used the keyboard, the mouse or the trackpad after `since`, until now. A
    /// pointer that only moved counts as well.
    ///
    /// Here and in the next one [`Heard::until`] is the time up to which every event has arrived for certain.
    /// It is not simply the time of the answer: an event may have happened by then and still be on its way.
    ///
    /// Nobody knows yet how a real Mac could answer this or the next one, and without an answer nothing goes
    /// into a body. An observation with a gap has none. What may come from our own input is not taken out.
    fn touched(&mut self, since: u64) -> Result<Heard, OsError>;
    /// Whether a letter was being put together in this element at any time from `since` until now.
    fn composed(&mut self, element: ElementId, since: u64) -> Result<Heard, OsError>;
    /// The only call that changes something: one input, once, and nothing that would only make room for it.
    fn send(&mut self, element: ElementId, input: &Input) -> Result<(), OsError>;
}

/// The number that macOS gave.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OsError(pub i32);

pub trait Host: Send + Sync + 'static {
    /// Milliseconds on a clock that also runs while the Mac sleeps.
    fn now(&self) -> Option<u64>;
    /// Goes up whenever the Mac has slept.
    fn sleeps(&self) -> Option<u64>;
    fn pause(&self, ms: u64);
}

/// Not certain: it failed, it went only halfway, or nobody knows. Which one it was is not asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotSure;

/// How a mark ends. There is no word for a result that nobody knows: then nothing is written, and the mark
/// stays open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// macOS was never asked.
    NotSent,
    /// The change is visible.
    Confirmed,
}

/// The one place from which inputs go out, and the marks on the disk around every input. How far this place
/// reaches is in rule 6 of [`EarlierRun`]. It comes with [`Record::Settled`] inside of [`Control::open`], and
/// the app itself never has it. This crate touches no file: the real one is made elsewhere, and the tests put
/// a fake here.
///
/// `Ok` means certain, and only that. For whoever makes one:
///
/// 1. After the first [`NotSure`], `begin` and `end` say the same for the rest of the run and write nothing.
/// 2. `begin` writes nothing and is not sure while an earlier mark is open, or when there is no room for the
///    line that ends this one. The same goes for an `end` without its `begin`.
/// 3. It counts by itself. It is told no text, no app and no approval, and it hands out no earlier marks.
/// 4. There is nothing to try again, to take back or to delete.
/// 5. When it is dropped, the place stays taken for as long as the app runs.
/// 6. Each call may hang. Nobody waits for it for longer than [`STUCK`].
/// 7. `Ok` from `begin` and `end` is about the path where the file of the marks has to be. Before a line is
///    written, the open file is the one that lies there. After the line and the folder are on the disk, that
///    path is opened anew without following a link, and the line in there is the same. Reading it again only
///    through the file that is open anyway is no `Ok`. Another file, no file and no answer are [`NotSure`].
///    On the disk means `F_FULLFSYNC` for the file and for the folder, for both of them. `fsync` alone is not
///    enough. For the record of the product this goes for the file with the number of its last line as well:
///    first the line, then that file, and `Ok` only after both.
/// 8. There is one only after the check when the app starts has passed. An open mark, half a line, a missing
///    number or an unknown format from an earlier run means that there is none at all, so the earlier mark of
///    rule 2 can be from another run. `begin` and `end` never make a missing file or folder anew. The only time
///    when they are made is in [`Place::read`], before there is one of these.
/// 9. There is at most one for each run of the app. Nobody can make another one in the same run, also when the
///    first one is gone, as it is after a stop: a new [`Control`] with it would know nothing of that stop.
pub trait Gate: Send + 'static {
    /// The file that keeps the place, which is the one that [`EarlierRun::ask`] has locked, is still the one
    /// that lies there. Looked up anew every time. The path is opened anew from its very beginning and without
    /// following any link, not from a folder that is already open. The device, the number of the file, the
    /// owner, the permissions and the number of links are looked at.
    fn still_ours(&mut self) -> Result<(), NotSure>;
    /// The mark that an input may go out from now on is written as a whole, it is on the disk, and it was read
    /// back.
    fn begin(&mut self) -> Result<(), NotSure>;
    /// The same for the line that ends the mark.
    fn end(&mut self, mark: Mark) -> Result<(), NotSure>;
}

/// One question about earlier runs. Each run of the app gets one, in [`Control::open`]. So nobody else can ask,
/// and nobody asks twice.
#[derive(Debug)]
pub struct Once(());

/// Whether every earlier run of the app is over. This crate looks at no process and opens no file: the real one
/// is made elsewhere, and the tests put a fake here. Until there is a real one, the app uses [`NobodyKnows`].
///
/// For whoever makes one:
///
/// 1. [`Earlier::Ended`] means that this run has taken the one place of rule 6, in one step and without
///    waiting. To look whether somebody is there and to take the place after that is not the same: two runs
///    that start together would both have it. The only proof is that macOS has locked the file of the place for
///    this run, and that the file that was locked is the one that lies there. A file that is there, the number
///    of a process in it, a window that somebody sees and what the user says prove nothing.
/// 2. What is not certain is [`Earlier::Unknown`]. That includes a place that is free while something else says
///    that an earlier run may be alive. How much time has passed says nothing. [`Earlier::Alive`] is only the
///    answer of macOS that somebody else has the lock (`EWOULDBLOCK`). No support for locks, a missing
///    permission, a link and any other error are [`Earlier::Unknown`].
/// 3. The place stays taken until this run is over, and then macOS frees it. No function frees it, and neither
///    does a [`Place`] that is dropped, a thread that ends or a stop. Once the lock is there, it also stays
///    when the answer is [`Earlier::Unknown`] and after a panic. No child process gets it (`O_CLOEXEC`), and
///    it is never a lock of a range with `fcntl`. The lock is `flock` with `LOCK_EX` and `LOCK_NB`. Right after
///    it is there, the open file goes where nothing ever closes it, so neither a [`Place`] that is dropped nor
///    a panic does. No child is made that only forks, because `O_CLOEXEC` closes the file only when another
///    program is started. Nothing that keeps, cleans up or removes the app takes the file of the place away or
///    replaces it while a run is alive.
/// 4. It says nothing about the inputs of earlier runs. [`Place::read`] is for that, and only after this.
/// 5. There is at most one question for each run of the app, and [`Control::open`] sees to that. Whoever
///    answers does not try again by themselves, also when the earlier run ends later.
/// 6. There is one place for each account of macOS. The product, every build for tests, every version and
///    every folder use the same file for it. A run of another account is not kept away by it. Its path comes
///    from the account that macOS tells for this run, never from the environment, the bundle or the folder of
///    the app. If that is unknown, it is [`Earlier::Unknown`]. The file lies neither in the folder of any
///    record nor in one that a record keeps outside of its own, and `ask` neither makes those folders nor
///    touches them. That the file is there says nothing about earlier inputs. `ask` looks at every folder above
///    first and makes nothing if one of them is not as the design of the storage says. The folder of the lock
///    and the lock itself may be there already. Both are opened without following a link, and neither is ever
///    mended, deleted or replaced. Once the lock is taken, the path is looked at again. Whatever differs or is
///    not known is [`Earlier::Unknown`], and the lock is kept.
/// 7. The call may hang. Nobody waits for it but [`Control::open`], and that does not return either then.
///
/// This crate can check none of these but the first half of rule 5.
pub trait EarlierRun {
    type Place: Place;
    fn ask(self, once: Once) -> Earlier<Self::Place>;
}

/// The answer to that question.
pub enum Earlier<P> {
    /// No earlier run is alive, and this one has the place now. Nothing else lets a run go on.
    Ended(P),
    Alive,
    Unknown,
}

/// The one place of [`EarlierRun`], and this run has it. Without it nobody reads what earlier runs have left,
/// and there is no [`Gate`].
///
/// For whoever makes one: it cannot be copied, nobody else can make one, and to drop it does nothing.
pub trait Place {
    type Gate: Gate;
    /// Reads what earlier runs have left and changes nothing about it: no mark is ended, taken away, written or
    /// mended, also not when it is clear what is missing.
    ///
    /// There is one exception, the first run of all: the folder of the record is not there, and neither is
    /// anything that the design of this record keeps outside of that folder. Not there means only this: the
    /// folder above it is there, and macOS says that this name is not in it (`ENOENT`). All of that is looked
    /// for before anything is made. If one of them is there, also as an empty folder, or if nobody can be sure,
    /// it is [`Record::Unclear`]. A link that leads nowhere, a missing permission and a missing folder above
    /// are that too. A folder under a temporary name, left by a first run that was cut off, is none of them: it
    /// is neither read nor taken away. The same goes for a file under the temporary name that rule 7 of
    /// [`Gate`] leaves behind when a run is cut off.
    ///
    /// Only then the record is made, and nothing but what its design lists by name. The folder above is never
    /// made, and making something that is there already fails. The folder of the record gets its name when all
    /// in it is on the disk, and what lies outside of it comes last. It is [`Record::Settled`] only after
    /// everything is on the disk and was found there again, as in rule 7 of [`Gate`]. If anything on the way
    /// there fails, it is [`Record::Unclear`]. At no other time anything is made, also not when only one file
    /// is missing.
    ///
    /// A new folder is looked at before a file is made in it, and a new file before its first line is written:
    /// the owner, the permissions and the access control list. What was there before is never tightened or
    /// mended. If it differs, it is [`Record::Unclear`].
    ///
    /// The first file is never empty: its first line says the format, and that line was read back as well. This
    /// tells an empty file from a record without marks, and nothing more. When whole lines are gone from the
    /// end, the rest looks like a shorter record. So the record of the product has its number and the number of
    /// its last line in another file too. If anything that the design lists is missing or does not fit the
    /// rest, it is [`Record::Unclear`]. Only one thing that does not fit may be [`Record::Open`] instead: the
    /// record is whole and has the same number, it is ahead of that file by exactly one line, and that line
    /// begins an input.
    ///
    /// A name inside the folders of the record that its design does not list is [`Record::Unclear`], and that
    /// name is never shown or logged. The few that may be there are in that design.
    ///
    /// The product has one record for each account of macOS: every version and every folder it is started from
    /// use the same one, and no version, path or number of a run is in its name. A program for tests has a
    /// record of its own and never touches the one of the product. It may do without the other file and without
    /// anything outside of its folder, if its design says what stays unseen then. Only the place of
    /// [`EarlierRun`] is the same for both.
    ///
    /// Every path comes from the account that macOS tells for this run, the same as for that place, and never
    /// from the environment, the bundle or the folder of the app. If it is unknown, it is [`Record::Unclear`].
    /// What is read here and what the [`Gate`] writes to later is the same file at the same path.
    ///
    /// When everything is deleted together, or put back together from an older copy, nobody can tell.
    ///
    /// The call may hang, and then [`Control::open`] does not return either.
    fn read(self) -> Record<Self::Gate>;
}

/// What earlier runs have left on the disk. How many inputs they sent is not in here, because nobody knows.
pub enum Record<G> {
    /// Every mark has its end and no late answer, or no run was ever here. That one means only that neither the
    /// folder of the record nor anything that its design keeps outside of it was there. The one [`Gate`] of
    /// this run comes with it.
    Settled(G),
    /// A mark has no end. An input may have gone out, and nobody knows what became of it. In a record that is
    /// whole, a mark with a late answer is open too, also when it has an end. A late answer never takes the
    /// place of an end.
    Open,
    /// Not certain: it could not be read, a part of it is missing, or its format is unknown. That includes a
    /// folder without the file, a file without what belongs to it outside of the folder, an empty file, a line
    /// that is cut off, a number that is missing or does not fit, a newer format, another owner, other
    /// permissions, an access control list or one that could not be read, and a link.
    Unclear,
}

/// Why this call has opened nothing. For all of them but [`Closed::Again`], this run of the app never sends an
/// input. It stays like that until the run is over, also when the earlier run ends in the meantime or the
/// record is there again. Nothing in here opens it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closed {
    /// An earlier run is alive.
    Alive,
    /// Nobody knows whether one is, or the answer came too late.
    Unknown,
    /// An earlier run has left a mark without an end, or one with a late answer.
    Open,
    /// Nobody knows what earlier runs have left, or the answer came too late.
    Unclear,
    /// There is no thread for macOS.
    NoThread,
    /// This run has asked before, and nobody was asked now. Only this one says nothing about the run: what the
    /// first call has brought stays as it is, and so does what the screen says about it.
    Again,
    /// Somebody has asked for the stop while the app was starting. What the answers were does not matter then.
    Stopped,
}

/// A running capture of one window. None of these may wait for macOS.
pub trait Screen: Send + Sync {
    /// The picture is there and up to date.
    fn is_observable(&self) -> bool;
    /// macOS confirmed that it no longer captures. False as long as there is no answer, and false from the very
    /// start: one that does not run yet may still begin to. Once it is true, it stays true.
    fn is_settled(&self) -> bool;
    fn cancel(&self);
}

/// What a capture is for. Whoever starts one says so every time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// It goes on, and an input is only sent into its window while it shows that window.
    Inputs,
    /// Only a picture, as every capture that takes a single one, and also one that goes on without being asked
    /// before an input. It opens no input, and it does not hide the capture that does.
    Picture,
}

/// What a capture has to say. It opens before anybody knows whether it may.
///
/// Whoever passes this on asks all captures first. Every [`ScreenNews::PermissionSeen`] goes before all the
/// others, also when that capture or its task is over by now. Without it a permission that is gone looks like
/// one that was never there, and then only one task ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenNews {
    /// macOS allowed it at some time in this run. That is all it says: it opens nothing, and it stays true
    /// for the rest of the run.
    PermissionSeen,
    /// There was no permission, and nothing was started.
    NoPermission,
    /// The permission was there and is gone.
    PermissionLost,
    /// The check of the permission took too long.
    CheckLate,
}

/// How an approval was shown. It is the same for a field and for a body.
///
/// `complete` and `warned` come only from counting the lines that were on the screen, each of them at least
/// once as long as this approval was shown. Not all of them have to be there at the same time. Both start as
/// false, and not knowing is false.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    /// Every line about the app and the window, and every line of the text to enter.
    pub complete: bool,
    /// Every line about what it affects, and every line of the caution. For a body they say that this text
    /// becomes its content, and that what somebody types into it at that moment may be lost.
    pub warned: bool,
    /// How many characters the display really left out. Who does not know the number does not call `approve`.
    pub removed: usize,
}

/// One step of a task. An approval holds for exactly this.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub task: TaskId,
    /// The number of the observation that the element is from.
    pub observation: u64,
    pub element: ElementId,
    pub action: Action,
}
