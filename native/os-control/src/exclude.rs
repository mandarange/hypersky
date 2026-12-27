//! Which apps are left alone, and which ones this version may touch at all. The same answers for input, reading
//! and capture, without a call into the system.
use crate::Reason;
use std::fmt;
use std::path::Path;

/// What the rule says about one app. Names and window titles are never asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// No row says no. That alone opens nothing: the app has to be allowed as well, see [`is_allowed`], and
    /// permission, approval and the checks of the target still apply.
    Ordinary,
    /// Never an input. Reading and capture only for a window that the user chose.
    WatchOnly,
    Never,
    /// The identifier or the path is missing, so nobody knows which app this is.
    Unidentified,
}

impl Rule {
    pub fn allows_input(self) -> bool {
        self == Self::Ordinary
    }

    /// Reading and capture.
    pub fn allows_reading(self, chosen_by_user: bool) -> bool {
        self == Self::Ordinary || self == Self::WatchOnly && chosen_by_user
    }
}

const OURS: &str = "com.mandarange.hypersky";
const FINDER: &str = "/System/Library/CoreServices/Finder.app/Contents/MacOS/Finder";

/// Whole folders, in lower case. macOS keeps some of its apps in the second and third one.
const APPS: [&str; 4] = [
    "/system/applications",
    "/system/volumes/preboot/cryptexes/app/system/applications",
    "/system/cryptexes/app/system/applications",
    "/usr/local",
];
const SYSTEM: [&str; 5] = ["/system", "/usr", "/bin", "/sbin", "/library/apple"];

/// System Settings and the apps that run commands.
const WATCH_ONLY: [&str; 5] = [
    "com.apple.systempreferences",
    "com.apple.terminal",
    "com.apple.scripteditor2",
    "com.apple.automator",
    "com.apple.shortcuts",
];

/// Password apps of other companies, in lower case. A helper counts as its app when its identifier goes on
/// with a dot.
const PASSWORDS: [&str; 18] = [
    "me.proton.pass.electron",
    "proton_pass_nm_host",
    "me.proton.pass.macos",
    "com.1password.1password",
    "com.keepersecurity.passwordmanager",
    "com.bitwarden.desktop",
    "com.bitwarden.desktop.autofill-extension",
    "org.keepassxc.keepassxc",
    "com.markmcguill.strongbox.mac",
    "com.markmcguill.strongbox.mac.pro",
    "com.markmcguill.strongbox-setapp",
    "design.codeux.authpass",
    "design.codeux.authpass.debug",
    "design.codeux.authpass.autofill",
    "design.codeux.authpass.debug.autofill",
    "pw.buttercup.desktop",
    "net.antelle.keeweb",
    "app.padloc",
];

/// Terminals of other companies, in the same way.
const TERMINALS: [&str; 15] = [
    "com.googlecode.iterm2",
    "dev.warp.warp-local",
    "dev.warp.warp-dev",
    "dev.warp.warp-preview",
    "dev.warp.warp-stable",
    "dev.warp.warposs",
    "com.mitchellh.ghostty",
    "com.mitchellh.ghostty.debug",
    "net.kovidgoyal.kitty",
    "net.kovidgoyal.kitty-quick-access",
    "com.github.wez.wezterm",
    "org.alacritty",
    "org.tabby",
    "co.zeit.hyper",
    "dev.commandline.waveterm",
];

/// One app that this version touches, and what people see as its name. The names are ours. What an app calls
/// itself is not asked. Nobody outside of this file can make one, and there is no way from a text to one.
#[derive(PartialEq, Eq)]
pub struct KnownApp {
    key: &'static str,
    pub(crate) bundle_id: &'static str,
    pub(crate) program: &'static str,
    korean: &'static str,
    english: &'static str,
}

impl KnownApp {
    /// The one thing about the app that a page gets. It has its own names for it.
    pub fn key(&self) -> &'static str {
        self.key
    }

    pub fn korean(&self) -> &'static str {
        self.korean
    }

    pub fn english(&self) -> &'static str {
        self.english
    }
}

/// Only the key. What the app is on this Mac, and where it lives, stays out of logs and errors.
impl fmt::Debug for KnownApp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "KnownApp({})", self.key)
    }
}

/// The only apps that this version touches, by identifier and program. Both were read from the information file
/// of the app on a Mac. The list is fixed here: no setting, no variable, no option, no answer of a model and no
/// text on the screen makes it longer. No two rows have the same identifier, key or name.
pub(crate) static ALLOWED: [KnownApp; 1] = [KnownApp {
    key: "textedit",
    bundle_id: "com.apple.TextEdit",
    program: "/System/Applications/TextEdit.app/Contents/MacOS/TextEdit",
    korean: "텍스트 편집기",
    english: "TextEdit",
}];

/// The row of the app. Both have to fit letter for letter.
pub(crate) fn row_of(bundle_id: &str, program: &str) -> Option<&'static KnownApp> {
    ALLOWED
        .iter()
        .find(|app| (app.bundle_id, app.program) == (bundle_id, program))
}

/// Whether this version may touch the app at all, for input, reading and capture. It takes back nothing that
/// [`judge`] says: an app needs both.
pub fn is_allowed(bundle_id: &str, program: &str) -> bool {
    row_of(bundle_id, program).is_some()
}

/// What the two answers mean together. A no of the rule stays a no, whether the app is on the list or not. Only
/// a yes hands out the row.
pub(crate) fn admit(
    rule: Rule,
    row: Option<&'static KnownApp>,
    for_input: bool,
) -> Result<&'static KnownApp, Reason> {
    if rule == Rule::Unidentified {
        return Err(Reason::NotIdentified);
    }
    if !rule.allows_reading(true) {
        return Err(Reason::Excluded);
    }
    let app = row.ok_or(Reason::NotAllowed)?;
    if for_input && !rule.allows_input() {
        return Err(Reason::WatchOnly);
    }
    Ok(app)
}

/// From top to bottom, and the first row that fits decides. `program` is the full path of the running
/// program, `ours` says that it is our own process.
///
/// The lists of other companies have only identifiers that somebody has checked. That an app is not in them
/// does not say that it is safe: there are more password apps and terminals, and an identifier can change.
pub fn judge(bundle_id: &str, program: &str, ours: bool) -> Rule {
    let (id, path) = (bundle_id.to_lowercase(), program.to_lowercase());
    let within = |folders: &[&str]| folders.iter().any(|f| Path::new(&path).starts_with(f));
    let listed = |apps: &[&str]| {
        apps.iter().any(|app| {
            id.strip_prefix(app)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        })
    };
    if id.is_empty() || !path.starts_with('/') {
        Rule::Unidentified
    } else if ours || id == OURS {
        Rule::Never
    } else if id == "com.apple.finder" {
        // The only one that is compared letter for letter.
        if program == FINDER {
            Rule::Ordinary
        } else {
            Rule::Never
        }
    } else if id == "com.apple.passwords"
        || id.starts_with("com.apple.passwords.")
        || id == "com.apple.keychainaccess"
        || listed(&PASSWORDS)
        || !within(&APPS) && within(&SYSTEM)
    {
        Rule::Never
    } else if WATCH_ONLY.contains(&id.as_str()) || listed(&TERMINALS) {
        Rule::WatchOnly
    } else {
        Rule::Ordinary
    }
}
