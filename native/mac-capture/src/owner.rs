//! Whose windows may be captured. This is asked before anything is started and again while it runs.
//! Both answers come from `os-control`, as for inputs. There is no second list here.
use crate::{End, Target};
use os_control::{is_allowed, judge, Rule};

/// The process that owns a window, as macOS tells it now.
#[derive(Clone)]
pub struct Owner {
    pub pid: i32,
    /// When the process started, in microseconds since 1970.
    pub started: u64,
    pub bundle_id: String,
    /// The program file, with symbolic links resolved.
    pub program: String,
    /// It is this process itself.
    pub ours: bool,
    /// The app lets others see the window.
    pub shared: bool,
    /// The title of the window now. Nothing when macOS does not tell it, as without the permission.
    pub title: Option<String>,
    /// Width and height of the window in points.
    pub size: Option<(f64, f64)>,
}

impl Owner {
    pub(crate) fn check(&self, target: &Target) -> Result<(), End> {
        let rule = judge(&self.bundle_id, &self.program, self.ours);
        if rule == Rule::Unidentified {
            return Err(End::TargetUnknown);
        }
        // The user chose every window of a task. So an app that may only be watched is fine here.
        if !rule.allows_reading(true) {
            return Err(End::Excluded);
        }
        // That no row says no is not enough.
        if !is_allowed(&self.bundle_id, &self.program) {
            return Err(End::NotAllowed);
        }
        let now = (self.pid, self.started, self.bundle_id.as_str());
        if now != (target.pid, target.started, target.bundle_id.as_str()) {
            return Err(End::TargetChanged);
        }
        self.shared.then_some(()).ok_or(End::NotShared)
    }
}
