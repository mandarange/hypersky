use crate::{OsError, TaskId};

/// What a task is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Reading,
    /// The next step is being chosen. No input is under way.
    Thinking,
    WaitingApproval,
    WaitingTurn,
    /// The input went out. Told once the call is back, because nothing may come between the last look at the
    /// stop and the call.
    Sending,
    /// Looking for the change that the input should have made.
    Checking,
    Finished,
    /// Over without an input under way.
    Stopped,
    /// The task was not accepted.
    Unavailable,
    Unknown,
}

/// Why something did not happen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    // These stop every task, for good.
    /// Somebody asked for the stop.
    Stopped,
    PermissionLost,
    PermissionLate,
    /// The place that receives the stop has fallen silent.
    SignalLost,
    Clock,
    Slept,
    /// Nobody knows whether a key is held down.
    KeysUnknown,
    /// The record of what the person at the Mac does is missing or impossible.
    RecordBroken,
    /// It is not certain that the place for inputs is still ours, or that a mark around an input is on the
    /// disk. It does not say whether something was sent: that is in the result of the task.
    MarkBroken,
    /// Our own part that talks to macOS failed.
    Broken,
    /// macOS took the input, and the change never showed.
    NoEffect,
    /// An input went out, and nobody knows what became of it.
    Unknown,
    /// The place for an input was not given to us. Who has it, or whether anybody does, is not known.
    Busy,

    // These end one task.
    Cancelled,
    /// The place that receives the stop was never there.
    NoSignal,
    NoPermission,
    Excluded,
    /// Not one of the apps that this version may touch.
    NotAllowed,
    NotIdentified,
    TargetChanged,
    NoTarget,
    SeveralTargets,
    /// The element belongs to another process than its window, or nobody knows.
    OtherProcess,
    NotInFront,
    Covered,
    SecureInput,
    Password,
    ScreenLocked,
    KeysHeld,
    UserUnknown,
    /// The task watches this window, and there is no picture of it.
    NotObservable,
    NotEmpty,
    /// The checks right before the input took too long.
    Late,
    /// Something else that is needed is not known: macOS gave an error or no value, or the question hung or
    /// waited behind one that did.
    NotRead,
    /// Nobody knows which element it is: its role, its name or its place is missing.
    PlaceUnknown,
    /// Nobody knows what a field or a body has in it: the text, the number of characters or the selection is
    /// missing, or it is not certain that this is all of it.
    ContentUnknown,
    /// The person at the Mac did something after the approval. What was read and allowed before is gone with
    /// the task.
    Interrupted,

    // These end one step. The task goes on, and what it has read stays. Another try looks at the element anew
    // and needs a new approval. After the approval of a body some of them end the task: `scope` says which.
    /// The task is over.
    Ended,
    NotEnabled,
    Refused,
    /// Only watching is allowed in this app.
    WatchOnly,
    /// Nobody could tell from the screen whether it worked.
    NoVisibleChange,
    AlreadyThere,
    /// A task fills a field once, and only one body in all.
    OnlyOnce,
    ContentChanged,
    Composing,
    /// The field does something by itself when its text changes, or nobody knows.
    Reacts,
    /// The body has formatted text.
    NotPlain,
    /// Nobody knows whether the body has formatted text.
    FormatUnknown,
    /// The app saves by itself.
    Saves,
    /// Nobody knows whether the app saves by itself.
    SavingUnknown,
    NotSettable,
    Disabled,
    BadText,
    /// The observation is old.
    Stale,
    Expired,
    NoApproval,
    /// Not one of the windows that the user chose for this task.
    OutOfScope,
    NotShown,
    /// The reading was cut off, or another element looks the same.
    NotUnique,
}

/// Where a refusal happened.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    Start,
    /// Reading, or getting an approval ready.
    Reading,
    /// Whether an observation may be sent. The only answer is yes or no: nobody is told why, no report says
    /// that it was asked, and the task goes on.
    Asking,
    /// Whether what was approved goes into a body.
    Approved {
        body: bool,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    All,
    Task,
    Step,
}

impl Reason {
    pub(crate) fn scope(self, stage: Stage) -> Scope {
        use Reason::*;
        let scope = match self {
            Stopped | PermissionLost | PermissionLate | SignalLost | Clock | Slept | Busy
            | KeysUnknown | RecordBroken | MarkBroken | Broken | NoEffect | Unknown => Scope::All,
            Cancelled | NoSignal | NoPermission | Excluded | NotAllowed | NotIdentified
            | NotRead | PlaceUnknown | ContentUnknown | Interrupted => Scope::Task,
            TargetChanged | NoTarget | SeveralTargets | OtherProcess | NotInFront | Covered
            | SecureInput | Password | ScreenLocked | KeysHeld | UserUnknown | NotObservable
            | NotEmpty | Late => match stage {
                // Nothing was approved yet, so only this step is off.
                Stage::Reading | Stage::Asking => Scope::Step,
                Stage::Start | Stage::Approved { .. } => Scope::Task,
            },
            // The app no longer says what the approval of a body was given for, so the task ends as well.
            ContentChanged | Reacts | NotPlain | FormatUnknown | Saves | SavingUnknown
            | NotSettable | Disabled | NotUnique => match stage {
                Stage::Approved { body: true } => Scope::Task,
                Stage::Start | Stage::Reading | Stage::Asking | Stage::Approved { body: false } => {
                    Scope::Step
                }
            },
            Ended | NotEnabled | Refused | WatchOnly | NoVisibleChange | AlreadyThere
            | OnlyOnce | Composing | BadText | Stale | Expired | NoApproval | OutOfScope
            | NotShown => Scope::Step,
        };
        if stage == Stage::Start && scope == Scope::Step {
            Scope::Task
        } else {
            scope
        }
    }

    /// Whether a task that this ends before an approval is over as `Phase::Unknown` instead of
    /// `Phase::Stopped`. All of them are named here, so that nobody can add one without deciding it.
    pub(crate) fn leaves_unknown(self) -> bool {
        use Reason::*;
        match self {
            NotRead | PlaceUnknown | ContentUnknown => true,
            AlreadyThere | BadText | Broken | Busy | Cancelled | Clock | Composing
            | ContentChanged | Covered | Disabled | Ended | Excluded | Expired | FormatUnknown
            | Interrupted | KeysHeld | KeysUnknown | Late | MarkBroken | NoApproval | NoEffect
            | NoPermission | NoSignal | NoTarget | NoVisibleChange | NotAllowed | NotEmpty
            | NotEnabled | NotIdentified | NotInFront | NotObservable | NotPlain | NotSettable
            | NotShown | NotUnique | OnlyOnce | OtherProcess | OutOfScope | Password
            | PermissionLate | PermissionLost | Reacts | RecordBroken | Refused | Saves
            | SavingUnknown | ScreenLocked | SecureInput | SeveralTargets | SignalLost | Slept
            | Stale | Stopped | TargetChanged | Unknown | UserUnknown | WatchOnly => false,
        }
    }
}

impl From<OsError> for Reason {
    fn from(error: OsError) -> Self {
        match error {
            // Accessibility was switched off for us.
            OsError(-25211) => Self::PermissionLost,
            _ => Self::NotRead,
        }
    }
}

/// How one input ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// macOS was never asked.
    NotSent(Reason),
    /// The change that was fixed beforehand is visible, the mark that says so is on the disk, and nothing had
    /// stopped us after that.
    Confirmed,
    /// macOS took it, and the change never showed. Everything stops.
    NoEffect,
    /// Anything else. Everything stops.
    Unknown,
}

/// Sent whenever something changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report {
    pub task: TaskId,
    /// Grows with every report of this task.
    pub revision: u64,
    pub phase: Phase,
    pub reason: Option<Reason>,
    /// Inputs of this task that went out so far.
    pub sent: u32,
    /// The whole task is over, not only this step.
    pub ended: bool,
}

/// Inputs of all tasks by result.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    pub not_sent: u32,
    pub confirmed: u32,
    pub no_effect: u32,
    pub unknown: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cancel {
    /// Over, and nothing of it is under way.
    Ended,
    /// An input may be out already. Its result will be reported.
    Checking,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopState {
    Running,
    /// Stopped, but not everything is known to be over.
    Unconfirmed,
    /// Stopped, every input has a known result, nothing waits, and every capture has ended.
    Complete,
}

/// A task that was not accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refused {
    pub task: TaskId,
    pub reason: Reason,
}
