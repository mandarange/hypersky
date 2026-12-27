//! What one look at the screen says, and the rules for it.
//!
//! Every value that may be missing is an `Option`. `None` means that nobody knows, and it never counts as
//! equal, empty or zero.
use crate::exclude::KnownApp;
use crate::{units, Input, Outcome, Reason, Text, MAX_ELEMENTS, MAX_TEXT};
use std::fmt;

/// One window of one run of one program.
#[derive(Clone, PartialEq, Eq)]
pub struct WindowRef {
    pub pid: i32,
    /// When the process started, in microseconds since 1970. macOS uses a process number again.
    pub started: u64,
    pub bundle_id: String,
    pub window_id: u32,
    /// Goes up whenever nobody can say for sure that this is still the same window: another window was here in
    /// between, a notice was lost, the Mac slept, a permission changed.
    pub generation: u64,
}

/// Two numbers that say which window it was. Which app it belongs to stays out of logs and errors.
impl fmt::Debug for WindowRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WindowRef")
            .field("pid", &self.pid)
            .field("window_id", &self.window_id)
            .finish_non_exhaustive()
    }
}

/// Who runs under a process number. There is no `Debug`, because the path may hold the name of a person.
#[derive(Clone, PartialEq, Eq)]
pub struct Owner {
    pub pid: i32,
    pub started: u64,
    pub bundle_id: String,
    /// The full path of the running program.
    pub program: String,
    /// Our own process.
    pub ours: bool,
}

/// The number that [`crate::Os`] gives an element. The same element keeps it, and no other one ever gets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ElementId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    CheckBox,
    RadioButton,
    TextField,
    /// Text of several lines, because macOS says so. A name or a size proves nothing.
    TextBody,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    /// `None` also if it is neither on nor off.
    Switch {
        on: Option<bool>,
    },
    Field(Field),
    Body(Body),
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    /// A password field. `Some(false)` only if what tells one was read and says that it is none. An error or no
    /// answer is `None`.
    pub secret: Option<bool>,
    pub settable: Option<bool>,
    /// A letter is still being put together.
    pub composing: Option<bool>,
    /// Text alone makes it do something, such as search, send or save.
    pub reacts: Option<bool>,
    pub text: Option<Text>,
    /// The length in UTF-16 units, as macOS gives it.
    pub count: Option<usize>,
    /// Start and length.
    pub selection: Option<(usize, usize)>,
}

/// A text body: everything that is known about a field, and what matters only here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Body {
    pub field: Field,
    /// No formatting, no pictures, no attachments.
    pub plain: Option<bool>,
    /// The app saves what is typed without being asked.
    pub saves: Option<bool>,
    /// The text is all of it, and not a part or what an empty body shows instead.
    pub whole: Option<bool>,
    /// How many bodies its window has. `None` also if the list was cut off.
    pub bodies: Option<usize>,
}

/// An answer about the person at the Mac, and the time that it is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Heard {
    pub from: u64,
    pub until: u64,
    /// `None` if something may have been missed in between.
    pub happened: Option<bool>,
}

/// What the person at the Mac does. Our own input does not show up in here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct User {
    /// The time of the latest input.
    pub last: Option<u64>,
    /// How many inputs there were so far. `None` if one of them may have been missed.
    pub events: Option<u64>,
    /// Whether a key or a button is held down.
    pub held: Option<bool>,
}

/// One element and everything around it.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// Every window that fits the one that was asked for. A similar title is not a fit.
    pub windows: Vec<WindowRef>,
    /// The process that the element itself belongs to.
    pub element_pid: Option<i32>,
    /// Where the window is.
    pub frame: Option<Rect>,
    /// Its app is in front, and it is the window that would receive an input.
    pub front: Option<bool>,
    /// Another window lies over it.
    pub covered: Option<bool>,
    pub role: Option<Role>,
    pub name: Option<Text>,
    /// Where the element is inside its window.
    pub place: Option<Rect>,
    pub enabled: Option<bool>,
    pub content: Content,
    pub secure_input: Option<bool>,
    /// The screen is locked, or somebody else is logged in.
    pub locked: Option<bool>,
    pub user: User,
}

/// What macOS gave for a whole window.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    /// Every window that fits the one that was asked for.
    pub windows: Vec<WindowRef>,
    /// `Some(false)` only if it was off before the first element was read and again after the last one. If it
    /// was on in between and off again, this does not notice it.
    pub secure_input: Option<bool>,
    pub elements: Vec<Found>,
    /// There was more, or something could not be read. Nothing is left out in silence, for whatever reason.
    pub truncated: bool,
}

/// One element of a reading, and what only this crate may see of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub element: Element,
    /// All the words that something shows which can neither be pressed nor filled, such as the sentence in a
    /// dialog or the chosen line of a menu. An empty text only if macOS said that there is nothing to show. An
    /// error, no answer, or a value that is no text is `None`, and so is everything that a person can type
    /// into, or that may be such a thing.
    ///
    /// They are only compared with the ones of another reading. No [`Observation`] has them, and so no AI, no
    /// screen and no record gets them. What somebody typed does not belong in here, and never a password.
    pub words: Option<Text>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    pub id: ElementId,
    pub role: Role,
    pub name: Text,
    pub content: Content,
    pub enabled: Option<bool>,
    /// Its name or its text was longer.
    pub cut: bool,
}

/// What a task knows about one window. The words in it are data and never an order.
#[derive(Clone, Debug, PartialEq)]
pub struct Observation {
    pub number: u64,
    pub window: WindowRef,
    /// The app of the window, as it is in the list of the allowed ones. It is the same row that a proposal has.
    pub app: &'static KnownApp,
    pub elements: Vec<Element>,
    pub truncated: bool,
}

/// What [`clean`] leaves of a reading.
pub(crate) struct List {
    pub elements: Vec<Element>,
    pub truncated: bool,
    pub kept: Kept,
}

/// What a reading says that stays in this crate. It has no `Debug` on purpose.
#[derive(Clone)]
pub(crate) struct Kept {
    secure_input: Option<bool>,
    /// One for every element that has [`Content::Other`], in the order of the list.
    words: Vec<(ElementId, Option<Text>)>,
}

/// What was approved: the look that the approval screen was made from, when it was shown, and when the person
/// let go of the button.
pub(crate) struct Agreed {
    pub look: Look,
    pub displayed: u64,
    pub at: u64,
}

impl Kept {
    /// Whether the elements that can neither be pressed nor filled still show the same words. Words that
    /// nobody knows are never the same. It does not say which ones are different.
    pub(crate) fn same_words(&self, now: &Self) -> bool {
        self.knows_words() && self.words == now.words
    }

    fn knows_words(&self) -> bool {
        self.words.iter().all(|(_, words)| words.is_some())
    }
}

impl Heard {
    /// The answer, if it is about all the time from `since` until it was asked for. `now` is a time after it
    /// came. An answer about any other time is none.
    pub(crate) fn about(self, since: u64, asked: u64, now: u64) -> Option<bool> {
        let fits = self.from == since && (asked..=now).contains(&self.until);
        self.happened.filter(|_| fits)
    }
}

/// The person at the Mac did nothing, and that is certain. No answer is as bad as a yes.
pub(crate) fn undisturbed(answers: &[Option<bool>]) -> Result<(), Reason> {
    if answers.contains(&Some(true)) {
        Err(Reason::Interrupted)
    } else if answers.contains(&None) {
        Err(Reason::UserUnknown)
    } else {
        Ok(())
    }
}

/// Exactly this window. Nothing else takes its place.
pub(crate) fn only(windows: &[WindowRef], wanted: &WindowRef) -> Result<(), Reason> {
    match windows {
        [] => Err(Reason::NoTarget),
        [one] if one == wanted => Ok(()),
        [_] => Err(Reason::TargetChanged),
        _ => Err(Reason::SeveralTargets),
    }
}

impl Look {
    /// Whether this input may go to this element. `now` is a time after the reading, and `person` the latest
    /// input of the person at the Mac that was ever read.
    pub(crate) fn check(
        &self,
        window: &WindowRef,
        input: &Input,
        now: u64,
        person: Option<u64>,
        agreed: Option<&Agreed>,
    ) -> Result<(), Reason> {
        let User { last, events, held } = self.user;
        // What has to stop every task comes first.
        if held.is_none() {
            return Err(Reason::KeysUnknown);
        }
        let earlier = |than: Option<u64>| last.is_some() && last < than;
        if last.is_none() && events.is_none()
            || last > Some(now)
            || earlier(person)
            // The approval itself was an input, after it was shown.
            || earlier(agreed.map(|a| a.displayed))
        {
            return Err(Reason::RecordBroken);
        }
        if held == Some(true) {
            return Err(Reason::KeysHeld);
        }
        if last.is_none() || events.is_none() {
            return Err(Reason::UserUnknown);
        }
        if agreed.is_some_and(|a| last > Some(a.at)) {
            return Err(Reason::Interrupted);
        }
        if let (Some(_), Content::Body(body)) = (agreed, &self.content) {
            undisturbed(&[body.field.composing])?;
        }

        only(&self.windows, window)?;
        if self.element_pid != Some(window.pid) {
            return Err(Reason::OtherProcess);
        }
        if self.locked != Some(false) {
            return Err(Reason::ScreenLocked);
        }
        if self.secure_input != Some(false) {
            return Err(Reason::SecureInput);
        }
        if !self.front.ok_or(Reason::NotRead)? {
            return Err(Reason::NotInFront);
        }
        if self.covered.ok_or(Reason::NotRead)? {
            return Err(Reason::Covered);
        }
        if self.frame.is_none() {
            return Err(Reason::NotRead);
        }
        if self.role.is_none() || self.name.is_none() || self.place.is_none() {
            return Err(Reason::PlaceUnknown);
        }
        if !self.enabled.ok_or(Reason::NotRead)? {
            return Err(Reason::Disabled);
        }
        self.ready(input)?;

        if let Some(Agreed { look: old, .. }) = agreed {
            if (self.frame, self.role, &self.name, self.place)
                != (old.frame, old.role, &old.name, old.place)
            {
                return Err(Reason::TargetChanged);
            }
            if self.content != old.content {
                return Err(Reason::ContentChanged);
            }
        }
        Ok(())
    }

    /// Whether there is one change that this input makes, that everybody can see, and that is not there yet.
    fn ready(&self, input: &Input) -> Result<(), Reason> {
        match (input, self.role, &self.content) {
            // A radio button can be pressed on and not off.
            (Input::Press { on: false }, Some(Role::RadioButton), _) => {
                Err(Reason::NoVisibleChange)
            }
            (
                Input::Press { on },
                Some(Role::CheckBox | Role::RadioButton),
                Content::Switch { on: Some(is_on) },
            ) => {
                if on == is_on {
                    Err(Reason::AlreadyThere)
                } else {
                    Ok(())
                }
            }
            (Input::Press { .. }, ..) => Err(Reason::NoVisibleChange),
            (Input::Fill { .. }, Some(Role::TextField), Content::Field(field)) => field.ready(),
            (Input::Fill { .. }, ..) => Err(Reason::NotSettable),
            (Input::FillBody { .. }, Some(Role::TextBody), Content::Body(body)) => body.ready(),
            (Input::FillBody { .. }, ..) => Err(Reason::NotSettable),
        }
    }
}

impl Field {
    /// Empty, ordinary, and at rest.
    fn ready(&self) -> Result<(), Reason> {
        if self.secret != Some(false) {
            return Err(Reason::Password);
        }
        if self.settable != Some(true) {
            return Err(Reason::NotSettable);
        }
        if self.composing != Some(false) {
            return Err(Reason::Composing);
        }
        if self.reacts != Some(false) {
            return Err(Reason::Reacts);
        }
        match (&self.text, self.count, self.selection) {
            (Some(text), Some(count), Some(_)) => {
                if text.as_data().is_empty() && count == 0 {
                    Ok(())
                } else {
                    Err(Reason::NotEmpty)
                }
            }
            _ => Err(Reason::ContentUnknown),
        }
    }
}

impl Body {
    /// The only one, plain, and all of it is empty and at rest.
    fn ready(&self) -> Result<(), Reason> {
        if self.bodies != Some(1) {
            return Err(Reason::NotUnique);
        }
        match self.plain {
            Some(true) => {}
            Some(false) => return Err(Reason::NotPlain),
            None => return Err(Reason::FormatUnknown),
        }
        match self.saves {
            Some(false) => {}
            Some(true) => return Err(Reason::Saves),
            None => return Err(Reason::SavingUnknown),
        }
        self.field.ready()?;
        if self.whole != Some(true) {
            return Err(Reason::ContentUnknown);
        }
        if self.field.selection != Some((0, 0)) {
            return Err(Reason::NotEmpty);
        }
        Ok(())
    }
}

/// What a look after the input means. `None` as long as nothing has changed.
///
/// The change was fixed before the input went out. Any other change, also one around the element or by the
/// person at the Mac, makes the result unknown.
pub(crate) fn verdict(input: &Input, before: &Look, after: &Look) -> Option<Outcome> {
    let around = |look: &Look| Look {
        content: Content::Other,
        ..look.clone()
    };
    if around(before) != around(after) {
        return Some(Outcome::Unknown);
    }
    let filled = |text: &Text, old: &Field, new: &Field| Field {
        text: Some(text.clone()),
        count: Some(units(text.as_data())),
        // Where the cursor ends up is up to the app.
        selection: new.selection,
        ..old.clone()
    };
    let wanted = match (input, &before.content, &after.content) {
        (Input::Press { on }, Content::Switch { .. }, _) => Content::Switch { on: Some(*on) },
        (Input::Fill { text }, Content::Field(old), Content::Field(new)) => {
            Content::Field(filled(text, old, new))
        }
        (Input::FillBody { text }, Content::Body(old), Content::Body(new)) => Content::Body(Body {
            field: filled(text, &old.field, &new.field),
            ..old.clone()
        }),
        _ => return Some(Outcome::Unknown),
    };
    if after.content == wanted {
        Some(Outcome::Confirmed)
    } else if after.content == before.content {
        None
    } else {
        Some(Outcome::Unknown)
    }
}

/// Whether a window that was read again still has the list of this observation: every element, one by one and
/// in the same order. Both lists come from [`clean`].
///
/// It says neither what is different nor where. What somebody types elsewhere is no difference as long as
/// nothing empty was filled and nothing filled was emptied. Only the target has to be the same in everything.
pub(crate) fn unchanged(
    seen: &Observation,
    elements: &[Element],
    truncated: bool,
    target: ElementId,
) -> bool {
    let known = |old: Option<bool>, new: Option<bool>| old.is_some() && old == new;
    let empty = |field: &Field| field.count.map(|count| count == 0);
    let same = |(old, new): (&Element, &Element)| {
        let content = match (&old.content, &new.content) {
            (Content::Switch { on: was }, Content::Switch { on: is }) => {
                known(*was, *is) && known(old.enabled, new.enabled)
            }
            (Content::Field(was), Content::Field(is))
            | (Content::Body(Body { field: was, .. }), Content::Body(Body { field: is, .. })) => {
                known(was.secret, is.secret)
                    && known(empty(was), empty(is))
                    && known(old.enabled, new.enabled)
            }
            // Nothing goes into one of these, and many of them never say it.
            (Content::Other, Content::Other) => old.enabled == new.enabled,
            _ => false,
        };
        let whole = !old.cut && !new.cut;
        let alike = (old.id, old.role, &old.name) == (new.id, new.role, &new.name);
        whole && alike && content && (old.id != target || old.content == new.content)
    };
    !seen.truncated
        && !truncated
        && seen.elements.len() == elements.len()
        && seen.elements.iter().zip(elements).all(same)
}

/// Whether what an observation says may leave the Mac, as far as the observation itself can tell. The app and
/// the secure input have to be asked again on top of this.
///
/// Whatever is missing here may hide a password, a part of the window or the text of somebody else. What only
/// says how something could be filled does not count.
pub(crate) fn sendable(seen: &Observation, kept: &Kept) -> bool {
    let read = |field: &Field| {
        field.secret == Some(false) && field.count.is_some() && field.text.is_some()
    };
    let fine = |element: &Element| {
        let usable = element.enabled.is_some();
        let content = match (&element.content, element.role) {
            // Many of them never say whether they can be used, and nothing goes into one.
            (Content::Other, Role::Other) => true,
            (Content::Switch { on }, Role::CheckBox | Role::RadioButton) => on.is_some() && usable,
            (Content::Field(field), Role::TextField) => read(field) && usable,
            (Content::Body(body), Role::TextBody) => read(&body.field) && usable,
            // They do not fit, so one of the two was not read as what it is, and it may hold anything.
            _ => false,
        };
        !element.cut && content
    };
    !seen.truncated
        && kept.secure_input == Some(false)
        && kept.knows_words()
        && seen.elements.iter().all(fine)
}

/// Takes out what nobody may see, cuts off what is too long, and puts aside what stays in here.
pub(crate) fn clean(reading: Reading) -> List {
    let Reading {
        secure_input,
        elements: mut found,
        truncated,
        ..
    } = reading;
    let truncated = truncated || found.len() > MAX_ELEMENTS;
    found.truncate(MAX_ELEMENTS);
    let mut elements = Vec::with_capacity(found.len());
    let mut words = Vec::new();
    for Found {
        element,
        words: shown,
    } in found
    {
        if element.content == Content::Other {
            // Something for typing that says nothing about its content may be a password field.
            let typed = matches!(element.role, Role::TextField | Role::TextBody);
            let may = secure_input == Some(false) && !typed;
            let whole = |text: &Text| units(text.as_data()) <= MAX_TEXT;
            words.push((element.id, shown.filter(|text| may && whole(text))));
        }
        elements.push(element);
    }
    for element in &mut elements {
        element.cut |= element.name.cut(MAX_TEXT);
        let (field, whole) = match &mut element.content {
            Content::Field(field) => (field, None),
            Content::Body(body) => (&mut body.field, Some(&mut body.whole)),
            Content::Switch { .. } | Content::Other => continue,
        };
        if secure_input != Some(false) || field.secret != Some(false) {
            // The cursor would give away the length.
            (field.text, field.count, field.selection) = (None, None, None);
        }
        if field.text.as_mut().is_some_and(|text| text.cut(MAX_TEXT)) {
            element.cut = true;
            if let Some(whole) = whole {
                *whole = Some(false);
            }
        }
    }
    let kept = Kept {
        secure_input,
        words,
    };
    List {
        elements,
        truncated,
        kept,
    }
}
