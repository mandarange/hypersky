use crate::{text, Reason, Text};

/// What a task may ask for. What is not in this list is `Refused(Never::Unknown)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Press a check box or a radio button, so that it is on or off afterwards.
    Press {
        on: bool,
    },
    /// Fill an empty text field, once.
    Fill {
        text: Text,
    },
    /// Fill the only text body of a window, while it is empty, once in a task. It is switched off, and only the
    /// tests can switch it on.
    FillBody {
        text: Text,
    },
    Planned(Planned),
    Refused(Never),
}

/// Known, but not switched on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Planned {
    /// Bring an app to the front.
    Activate,
    /// Raise, move, resize or minimize a window.
    Window,
    Scroll,
    Click,
    Key,
    /// Press something in a window that is not in front.
    PressBehind,
}

/// Always refused, whatever anybody approves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Never {
    Drag,
    Clipboard,
    DeleteForGood,
    CloseWindow,
    Undo,
    // If a stop came in between, these would need one more input to put something back.
    MoveFocusAndBack,
    ClipboardAndBack,
    SwitchAndBack,
    RaiseThenPress,
    UnminimizeThenPress,
    ScrollThenPress,
    HoldKey,
    AppSwitches,
    /// Not in this list.
    Unknown,
}

/// Whether an action leaves the app in front, the window in front, the focus, the pointer and the clipboard
/// alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// Confirmed that it does.
    Background,
    /// It may change them, or nobody knows. Only one at a time.
    Foreground,
}

/// The only things that ever reach macOS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    Press { on: bool },
    Fill { text: Text },
    FillBody { text: Text },
}

impl Action {
    /// Decided by the kind alone. Whoever asks for an action has no say in it.
    pub fn way(&self) -> Way {
        match self {
            // None of these has been measured on a real Mac.
            Self::Press { .. }
            | Self::Fill { .. }
            | Self::FillBody { .. }
            | Self::Planned(_)
            | Self::Refused(_) => Way::Foreground,
        }
    }

    /// The input for it, or why there is none. Nothing else is ever done in its place.
    pub(crate) fn input(&self) -> Result<Input, Reason> {
        match self {
            Self::Press { on } => Ok(Input::Press { on: *on }),
            Self::Fill { text } if text::fits(text.as_data()) => {
                Ok(Input::Fill { text: text.clone() })
            }
            Self::FillBody { text } if text::fits_body(text.as_data()) => {
                Ok(Input::FillBody { text: text.clone() })
            }
            Self::Fill { .. } | Self::FillBody { .. } => Err(Reason::BadText),
            Self::Planned(_) => Err(Reason::NotEnabled),
            Self::Refused(_) => Err(Reason::Refused),
        }
    }
}
