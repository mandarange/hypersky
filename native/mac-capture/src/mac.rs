//! ScreenCaptureKit and the few questions to macOS that the rules need. Never on the main thread:
//! `Watch` calls everything here except `now` on its own thread.
use crate::capture::{COMPLETE, IDLE, STARTED};
use crate::{
    picture_size, End, Mode, Owner, Running, Sink, Source, Target, Time, Title,
    PICTURES_PER_SECOND, QUEUE, SEC,
};
use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchQueueAttr, DispatchRetained};
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{available, define_class, msg_send, AnyThread, DefinedClass};
use objc2_app_kit::NSRunningApplication;
use objc2_core_foundation::{
    CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGRect,
};
use objc2_core_graphics::{
    kCGWindowBounds, kCGWindowName, kCGWindowNumber, kCGWindowOwnerPID, kCGWindowSharingState,
    CGPreflightScreenCaptureAccess, CGRectMakeWithDictionaryRepresentation,
    CGWindowListCopyWindowInfo, CGWindowListOption, CGWindowSharingType,
};
use objc2_core_media::{CMClock, CMSampleBuffer, CMTime, CMTimeFlags};
use objc2_core_video::{
    kCVPixelFormatType_32BGRA, CVPixelBuffer, CVPixelBufferGetBaseAddress,
    CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight, CVPixelBufferGetPixelFormatType,
    CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress,
};
use objc2_foundation::{NSError, NSString};
use objc2_screen_capture_kit::{
    SCContentFilter, SCFrameStatus, SCScreenshotManager, SCShareableContent, SCStream,
    SCStreamConfiguration, SCStreamDelegate, SCStreamFrameInfoDisplayTime, SCStreamFrameInfoStatus,
    SCStreamOutput, SCStreamOutputType, SCWindow,
};
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{mpsc, Arc, OnceLock};
use std::time::Duration;

/// How long macOS may take to list the windows.
const LIST_WAIT: Duration = Duration::from_secs(2);
const _: () = assert!(
    SCFrameStatus::Complete.0 as i64 == COMPLETE
        && SCFrameStatus::Idle.0 as i64 == IDLE
        && SCFrameStatus::Started.0 as i64 == STARTED
);

/// The Mac that this runs on.
#[derive(Default)]
pub struct System;

impl Source for System {
    type Picture = Picture;
    type Running = OnMac;

    fn now(&self) -> Time {
        loop {
            let uptime = clock(libc::CLOCK_UPTIME_RAW);
            let with_sleep = clock(libc::CLOCK_MONOTONIC_RAW);
            let wall = clock(libc::CLOCK_REALTIME);
            // A pause between the readings would look like sleep or like a changed time of day.
            if clock(libc::CLOCK_UPTIME_RAW) - uptime < SEC / 1000 {
                return Time {
                    uptime,
                    slept: with_sleep.saturating_sub(uptime),
                    wall_ms: wall as f64 / 1e6,
                };
            }
        }
    }

    fn supported(&self) -> bool {
        available!(macos = 12.3)
    }

    fn permitted(&self) -> bool {
        CGPreflightScreenCaptureAccess()
    }

    fn owner(&self, window_id: u32) -> Result<Owner, End> {
        autoreleasepool(|_| owner(window_id))
    }

    fn begin(
        &self,
        target: &Target,
        title: &Title,
        mode: Mode,
        sink: Sink<Picture>,
    ) -> Result<OnMac, End> {
        autoreleasepool(|_| {
            let window = window(target, title)?;
            let asked = self.now().uptime;
            // The list can take a while. This is the last look at the stop before the start.
            if !sink.is_open(self.now()) {
                return Err(End::Failed); // The reason is already written down and stays.
            }
            let (filter, config) = plan(&window)?;
            if mode == Mode::Once && available!(macos = 14.0) {
                Ok(picture_once(&filter, &config, sink, asked))
            } else {
                stream(&filter, &config, sink)
            }
        })
    }
}

fn clock(id: libc::clockid_t) -> u64 {
    // SAFETY: the structure holds only numbers, for which zero is valid.
    let mut t: libc::timespec = unsafe { std::mem::zeroed() };
    // SAFETY: `t` is a valid place for the result.
    let failed = unsafe { libc::clock_gettime(id, &mut t) } != 0;
    assert!(!failed, "no clock");
    t.tv_sec as u64 * SEC + t.tv_nsec as u64
}

/// Turns ticks of the clock of the display times into nanoseconds.
#[allow(deprecated)] // libc points to another crate for the same system call.
fn from_ticks(ticks: u64) -> Option<u64> {
    static BASE: OnceLock<(u32, u32)> = OnceLock::new();
    let (n, d) = *BASE.get_or_init(|| {
        let mut info = libc::mach_timebase_info { numer: 0, denom: 0 };
        // SAFETY: `info` is a valid place for the result.
        unsafe {
            libc::mach_timebase_info(&mut info);
        }
        (info.numer, info.denom)
    });
    let ns = (u128::from(ticks) * u128::from(n)).checked_div(u128::from(d))?;
    u64::try_from(ns).ok()
}

type Info = CFDictionary<CFString, CFType>;

fn number(info: &Info, key: &CFString) -> Option<i64> {
    info.get(key)?.downcast::<CFNumber>().ok()?.as_i64()
}

fn text(info: &Info, key: &CFString) -> Option<String> {
    let text = info.get(key)?.downcast::<CFString>().ok()?;
    Some(text.to_string())
}

fn size(info: &Info, key: &CFString) -> Option<(f64, f64)> {
    let bounds = info.get(key)?.downcast::<CFDictionary>().ok()?;
    let mut rect = CGRect::default();
    // SAFETY: `rect` is a valid place for the result, and the function checks what the dictionary holds.
    unsafe { CGRectMakeWithDictionaryRepresentation(Some(&bounds), &mut rect) }
        .then_some((rect.size.width, rect.size.height))
}

fn owner(window_id: u32) -> Result<Owner, End> {
    let list = CGWindowListCopyWindowInfo(CGWindowListOption::OptionIncludingWindow, window_id)
        .ok_or(End::TargetUnknown)?;
    // SAFETY: the list is documented to hold dictionaries with text keys.
    let list: CFRetained<CFArray<Info>> = unsafe { CFRetained::cast_unchecked(list) };
    // SAFETY: constants of the CoreGraphics framework.
    let (id, pid, sharing) = unsafe { (kCGWindowNumber, kCGWindowOwnerPID, kCGWindowSharingState) };
    let mut same = list
        .iter()
        .filter(|info| number(info, id) == Some(i64::from(window_id)));
    let info = same.next().ok_or(End::TargetChanged)?;
    if same.next().is_some() {
        return Err(End::TargetUnknown);
    }
    let pid = number(&info, pid)
        .and_then(|n| i32::try_from(n).ok())
        .ok_or(End::TargetUnknown)?;
    let sharing = number(&info, sharing).ok_or(End::TargetUnknown)?;
    let mut owner = process(pid).ok_or(End::TargetUnknown)?;
    owner.shared = sharing != i64::from(CGWindowSharingType::None.0);
    // SAFETY: constants of the CoreGraphics framework.
    let (name, bounds) = unsafe { (kCGWindowName, kCGWindowBounds) };
    owner.title = text(&info, name);
    owner.size = size(&info, bounds);
    Ok(owner)
}

/// Everything but the window. The start time is read on both sides, so that it is all about one process.
fn process(pid: i32) -> Option<Owner> {
    let started = started(pid)?;
    let app = NSRunningApplication::runningApplicationWithProcessIdentifier(pid)?;
    let owner = Owner {
        pid,
        started,
        bundle_id: app.bundleIdentifier()?.to_string(),
        program: program(pid)?,
        // SAFETY: only returns a number.
        ours: pid == unsafe { libc::getpid() },
        shared: false,
        title: None,
        size: None,
    };
    (self::started(pid)? == started).then_some(owner)
}

fn started(pid: i32) -> Option<u64> {
    // SAFETY: the structure holds only numbers, for which zero is valid.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = size_of::<libc::proc_bsdinfo>() as libc::c_int;
    let place = std::ptr::from_mut(&mut info).cast();
    // SAFETY: the place has the given size.
    let read = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, place, size) };
    (read == size && info.pbi_start_tvsec > 0)
        .then(|| info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec)
}

/// The kernel gives the path of the file itself, so symbolic links are already resolved.
fn program(pid: i32) -> Option<String> {
    let mut path = [0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: the place has the given size.
    let read = unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32) };
    let read = usize::try_from(read).ok().filter(|&n| n > 0)?;
    String::from_utf8(path.get(..read)?.to_vec()).ok()
}

fn end_of(error: *mut NSError) -> Option<End> {
    // SAFETY: the pointer is null or valid while the callback that got it runs.
    unsafe { error.as_ref() }.map(|e| End::of_error(e.code()))
}

/// The window object on its way from the queue of macOS to the watch.
struct Handed(Retained<SCWindow>);
// SAFETY: the object describes a window at one moment and only has read-only properties. It is
// handed over once, and the queue that made it keeps no reference of ours.
unsafe impl Send for Handed {}

/// The one window with this number, process, app and title. The list is complete, not cut off.
fn window(target: &Target, title: &Title) -> Result<Retained<SCWindow>, End> {
    let (tell, hear) = mpsc::channel();
    let block = RcBlock::new(
        move |content: *mut SCShareableContent, error: *mut NSError| {
            // SAFETY: the pointer is null or valid during this call.
            let all = unsafe { content.as_ref() }
                // SAFETY: a plain property read.
                .map(|content| unsafe { content.windows() }.into_iter().map(Handed));
            let answer = all.map(Iterator::collect::<Vec<_>>);
            // Nobody listens after the time limit.
            let _ = tell.send(answer.ok_or(end_of(error).unwrap_or(End::TargetUnknown)));
        },
    );
    // SAFETY: the block only uses values that may move between threads.
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
            true, false, &block,
        );
    }
    let all = hear
        .recv_timeout(LIST_WAIT)
        .unwrap_or(Err(End::TargetUnknown))?;
    // SAFETY: plain reads of read-only properties.
    let mut same = all.into_iter().map(|w| w.0).filter(|w| unsafe {
        w.windowID() == target.window_id
            && w.title().is_some_and(|t| title.is(&t.to_string()))
            && w.owningApplication().is_some_and(|app| {
                app.processID() == target.pid
                    && app.bundleIdentifier().to_string() == target.bundle_id
            })
    });
    let first = same.next().ok_or(End::TargetUnknown)?;
    same.next()
        .is_none()
        .then_some(first)
        .ok_or(End::TargetUnknown)
}

type Plan = (Retained<SCContentFilter>, Retained<SCStreamConfiguration>);

fn plan(window: &SCWindow) -> Result<Plan, End> {
    // SAFETY: reads and setters with plain values on objects that only this thread uses. What
    // came after macOS 12.3 is asked for first.
    unsafe {
        let filter =
            SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), window);
        let config = SCStreamConfiguration::new();
        let newer = available!(macos = 14.0);
        let scale = if newer {
            config.setIgnoreShadowsSingleWindow(true);
            f64::from(filter.pointPixelScale())
        } else {
            2.0 // Only decides how sharp the picture is.
        };
        if available!(macos = 13.0) {
            config.setCapturesAudio(false);
        }
        if available!(macos = 14.2) {
            // macOS adds them unless told otherwise. An open or save panel can name other files.
            config.setIncludeChildWindows(false);
        }
        let points = window.frame().size;
        let (width, height) =
            picture_size(points.width, points.height, scale).ok_or(End::TargetUnknown)?;
        config.setWidth(width);
        config.setHeight(height);
        config.setScalesToFit(true);
        config.setMinimumFrameInterval(CMTime::new(1, PICTURES_PER_SECOND));
        config.setQueueDepth(QUEUE);
        config.setPixelFormat(kCVPixelFormatType_32BGRA);
        config.setShowsCursor(false);
        Ok((filter, config))
    }
}

/// What macOS answered. The callbacks write it, the watch reads it.
#[derive(Default)]
struct Answers {
    start: AtomicBool,
    ended: AtomicBool,
    end_failed: AtomicBool,
}

/// One capture that macOS is doing for us. It is not `Send`: the watch that began it also ends it.
pub struct OnMac {
    answers: Arc<Answers>,
    /// Nothing for a single picture, which macOS ends by itself.
    stream: Option<Live>,
}

struct Live {
    stream: Retained<SCStream>,
    _output: Retained<Output>,
    _queue: DispatchRetained<DispatchQueue>,
}

impl Running for OnMac {
    fn answered(&self) -> bool {
        self.answers.start.load(SeqCst)
    }

    fn end(&self) {
        let Some(live) = &self.stream else {
            return;
        };
        let answers = self.answers.clone();
        let block = RcBlock::new(move |error: *mut NSError| {
            let ended = error.is_null();
            answers.ended.store(ended, SeqCst);
            answers.end_failed.store(!ended, SeqCst);
        });
        // SAFETY: the block only uses values that may move between threads.
        unsafe { live.stream.stopCaptureWithCompletionHandler(Some(&block)) };
    }

    fn ended(&self) -> Option<bool> {
        let done = match self.stream {
            Some(_) => self.answers.ended.load(SeqCst),
            None => self.answered(),
        };
        (done || self.answers.end_failed.load(SeqCst)).then_some(done)
    }
}

fn picture_once(
    filter: &SCContentFilter,
    config: &SCStreamConfiguration,
    sink: Sink<Picture>,
    asked: u64,
) -> OnMac {
    let answers = Arc::new(Answers::default());
    let told = answers.clone();
    let block = RcBlock::new(move |sample: *mut CMSampleBuffer, error: *mut NSError| {
        // SAFETY: the pointer is null or valid during this call.
        let picture = unsafe { sample.as_ref() }.and_then(picture);
        if picture.is_some() {
            // The window looked like this when we asked or later, so it is never called too new.
            sink.notice(System.now(), Some(COMPLETE), Some(asked), || picture);
        } else {
            sink.gone(end_of(error).unwrap_or(End::Failed));
        }
        told.start.store(true, SeqCst);
    });
    // SAFETY: the block only uses values that may move between threads. macOS 14 was asked for.
    unsafe {
        SCScreenshotManager::captureSampleBufferWithFilter_configuration_completionHandler(
            filter,
            config,
            Some(&block),
        );
    }
    OnMac {
        answers,
        stream: None,
    }
}

fn stream(
    filter: &SCContentFilter,
    config: &SCStreamConfiguration,
    sink: Sink<Picture>,
) -> Result<OnMac, End> {
    let output = Output::alloc().set_ivars(sink.clone());
    // SAFETY: NSObject's init takes no argument and returns the object.
    let output: Retained<Output> = unsafe { msg_send![super(output), init] };
    let queue = DispatchQueue::new("window-capture.pictures", DispatchQueueAttr::SERIAL);
    let answers = Arc::new(Answers::default());
    let told = answers.clone();
    let started = RcBlock::new(move |error: *mut NSError| {
        if let Some(end) = end_of(error) {
            sink.gone(end);
        }
        told.start.store(true, SeqCst);
    });
    // SAFETY: `OnMac` keeps output, queue and stream together. The block only uses values that may
    // move between threads.
    let stream = unsafe {
        let stream = SCStream::initWithFilter_configuration_delegate(
            SCStream::alloc(),
            filter,
            config,
            Some(ProtocolObject::from_ref(&*output)),
        );
        stream
            .addStreamOutput_type_sampleHandlerQueue_error(
                ProtocolObject::from_ref(&*output),
                SCStreamOutputType::Screen,
                Some(&queue),
            )
            .map_err(|e| End::of_error(e.code()))?;
        stream.startCaptureWithCompletionHandler(Some(&started));
        stream
    };
    Ok(OnMac {
        answers,
        stream: Some(Live {
            stream,
            _output: output,
            _queue: queue,
        }),
    })
}

define_class!(
    // SAFETY: NSObject has no rules for subclasses and this class has no Drop.
    #[unsafe(super(NSObject))]
    #[name = "HyperskyWindowCaptureOutput"]
    #[ivars = Sink<Picture>]
    struct Output;

    unsafe impl NSObjectProtocol for Output {}

    // SAFETY: the method has the declared types.
    unsafe impl SCStreamOutput for Output {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn sample(&self, _: &SCStream, sample: &CMSampleBuffer, _: SCStreamOutputType) {
            let info = info(sample);
            // SAFETY: constants of the ScreenCaptureKit framework.
            let (status, at) = unsafe { (SCStreamFrameInfoStatus, SCStreamFrameInfoDisplayTime) };
            let read = |key| number(info.as_ref()?, text_key(key));
            let at = read(at)
                .and_then(|t| u64::try_from(t).ok())
                .or_else(|| ticks(sample))
                .and_then(from_ticks);
            self.ivars()
                .notice(System.now(), read(status), at, || picture(sample));
        }
    }

    // SAFETY: the method has the declared types.
    unsafe impl SCStreamDelegate for Output {
        #[unsafe(method(stream:didStopWithError:))]
        fn stopped(&self, _: &SCStream, error: &NSError) {
            self.ivars().gone(End::of_error(error.code()));
        }
    }
);

fn info(sample: &CMSampleBuffer) -> Option<CFRetained<Info>> {
    // SAFETY: the sample is valid during the callback; false means nothing is created.
    let list = unsafe { sample.sample_attachments_array(false) }?;
    // SAFETY: the attachments are documented as dictionaries with text keys.
    let list: CFRetained<CFArray<Info>> = unsafe { CFRetained::cast_unchecked(list) };
    list.get(0)
}

fn text_key(key: &NSString) -> &CFString {
    // SAFETY: NSString and CFString are the same object type by Apple's bridging rules.
    unsafe { &*std::ptr::from_ref(key).cast::<CFString>() }
}

/// The time of the sample itself, for a notice that carries no display time.
fn ticks(sample: &CMSampleBuffer) -> Option<u64> {
    // SAFETY: the sample is valid during the callback.
    let time = unsafe { sample.presentation_time_stamp() };
    // SAFETY: plain arithmetic on a time that was checked to be a number.
    (time.flags.0 & (CMTimeFlags::Valid.0 | CMTimeFlags::ImpliedValueFlagsMask.0)
        == CMTimeFlags::Valid.0)
        .then(|| unsafe { CMClock::convert_host_time_to_system_units(time) })
}

/// The picture in the memory that macOS filled. It is kept, not copied.
pub struct Picture(CFRetained<CVPixelBuffer>);
// SAFETY: the buffer is counted by thread-safe references, macOS does not write to it while it is
// kept, and we only read.
unsafe impl Send for Picture {}

fn picture(sample: &CMSampleBuffer) -> Option<(usize, usize, Picture)> {
    // SAFETY: the sample is valid during the callback that calls this.
    let image = unsafe { sample.image_buffer() }?;
    if CVPixelBufferGetPixelFormatType(&image) != kCVPixelFormatType_32BGRA {
        return None;
    }
    let size = (
        CVPixelBufferGetWidth(&image),
        CVPixelBufferGetHeight(&image),
    );
    Some((size.0, size.1, Picture(image)))
}

struct Locked<'a>(&'a CVPixelBuffer);

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        // SAFETY: `Picture::read` made this right after the matching lock.
        unsafe { CVPixelBufferUnlockBaseAddress(self.0, CVPixelBufferLockFlags::ReadOnly) };
    }
}

impl Picture {
    /// Lends the bytes: blue, green, red and one more for each pixel, and the length of a row.
    /// Nothing when macOS does not let us read them.
    pub fn read<R>(&self, look: impl FnOnce(&[u8], usize) -> R) -> Option<R> {
        // SAFETY: `Locked` releases it.
        if unsafe { CVPixelBufferLockBaseAddress(&self.0, CVPixelBufferLockFlags::ReadOnly) } != 0 {
            return None;
        }
        let locked = Locked(&self.0);
        let start = CVPixelBufferGetBaseAddress(locked.0).cast::<u8>();
        let row = CVPixelBufferGetBytesPerRow(locked.0);
        let length = row.checked_mul(CVPixelBufferGetHeight(locked.0))?;
        if start.is_null() || row < CVPixelBufferGetWidth(locked.0) * 4 {
            return None;
        }
        // SAFETY: the locked buffer has this many bytes and nobody writes to it while it is locked.
        let bytes = unsafe { std::slice::from_raw_parts(start, length) };
        Some(look(bytes, row))
    }
}
