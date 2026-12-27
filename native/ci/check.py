"""Source rules for native/. Python 3.9+, standard library only.

  python3 -I native/ci/check.py              check the tracked files under native/ and where its packages come from
  python3 -I native/ci/check.py --self-test  prove that every rule catches its samples
  python3 -I native/ci/check.py --objects A  check the imported names and the texts of compiled libraries
  python3 -I native/ci/check.py --programs P check that finished programs also start without ScreenCaptureKit

Comments are checked too, so a rule cannot be dodged by where the text sits. When a harmless comment is caught,
change its words and leave the rule alone. Rust files are also checked without their comments, and then without the
blanks around `!` and `::`, because the compiler does not mind any of these between two parts of the same expression.
A rule is a tripwire for review, not a sandbox.
"""
import posixpath
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

# name -> (pattern, samples that must be caught)
RULES = {
    'private macOS API': (
        r'SkyLight|\bSLS?[A-Z]\w+|_AXUIElement\w+|\bCGS[A-Z]\w+|PrivateFrameworks',
        ['SLEventPostToPid(pid, e)', 'SLSMainConnectionID()', '_AXUIElementGetWindow(e, &mut id)',
         'CGSMainConnectionID()', '"/System/Library/PrivateFrameworks/X"', 'SkyLight']),
    'way around the typed bindings': (
        r'\bextern\s*(?:"[^"]*"\s*)?\{|#\s*!?\[\s*(?:unsafe\s*\(\s*)?link\b|\blink_name\b|\bdl(?:open|sym)\b|libloading'
        r'|NSClassFromString|NSSelectorFromString|objc_getClass|sel_registerName|AnyClass::get|Sel::register'
        r'|\bmsg_send\w*!(?!\[super\(\w+\), init\])|\bsel!|\bextern_methods!|\basm!|\binclude(?:_str|_bytes)?!|CFBundleGetFunctionPointer',
        ['extern "C" {', 'unsafe extern "C-unwind" {', 'extern {', '#[link(name = "x")]', '#[unsafe(link(name = "x"))]',
         '#[link_name = "x"]', 'dlsym(h, n)', 'dlopen(p, 1)', 'libloading::Library', 'AnyClass::get(c"X")',
         'msg_send![x, y]', 'msg_send_id![x, y]',
         'msg_send![super(x), setValue: y]', 'msg_send![super(x), initWithX: y]', 'sel!(x)', 'include!("x")', 'asm!("")', 'NSClassFromString(x)']),
    'permission prompt': (
        r'\b(?:CG)?Request\w*Access\b|\brequest\w*Access\w*|TrustedWithOptions|\bis_process_trusted_with_options\b'
        r'|TrustedCheckOptionPrompt|SCContentSharingPicker|requestAuthorization',
        ['CGRequestScreenCaptureAccess()', 'CGRequestPostEventAccess()', 'AXIsProcessTrustedWithOptions(o)',
         'kAXTrustedCheckOptionPrompt', 'requestAccessForMediaType', 'SCContentSharingPicker::sharedPicker()']),
    'switch that changes another app': (
        r'AXManualAccessibility|AXEnhancedUserInterface', ['AXManualAccessibility', '"AXEnhancedUserInterface"']),
    'image or data leaving memory': (
        r'\bstd\s*::\s*(?:fs|net|io|process)\b|\bstd\s*::\s*\{[^}]*\b(?:fs|net|io|process)\b|\bstd\s*::\s*os\s*::\s*unix'
        r'|\bFile::(?:create|options)\b|\bOpenOptions\b|CGImageDestination|\bwriteTo(?:File|URL)\w*|\bcreateFileAt\w*'
        r'|SCRecordingOutput|AVAssetWriter|setFileURL|NSBitmapImageRep|NSPasteboard|NSUserDefaults|\bNSURL\w*'
        r'|CGDataConsumer|UIImage(?:PNG|JPEG)|representationUsingType|TIFFRepresentation|IOSurfaceCreateMachPort|IOSurfaceCreateXPC',
        ['std::fs::write(p, b)', 'use std::{fs, sync::Mutex};', 'std::net::TcpStream', 'std::io::stdout()',
         'std::process::Command::new("x")', 'std::os::unix::net::UnixStream', 'File::create(p)', 'OpenOptions::new()',
         'CGImageDestination::with_url(u)', 'data.writeToFile_atomically(p, true)', 'SCRecordingOutput::new()',
         'AVAssetWriter::new()', 'NSPasteboard::generalPasteboard()', 'config.setFileURL(Some(&u))', 'NSURLSession::new()',
         'NSBitmapImageRep::new()']),
    'log output': (
        r'\be?print(?:ln)?!|\bdbg!|\bNSLog\w*|\bos_log\w*|\blog::|\btracing::',
        ['println!("x")', 'eprintln!("x")', 'print!("x")', 'dbg!(x)', 'NSLog(x)', 'os_log(x)', 'tracing::info!()']),
    'operating system input': (
        r'\bCGEvent\w*Post\w*|\bCGEvent\s*::\s*(?:post|tap)\w*|\bCGPost\w+|\bCGWarp\w+|\bCGDisplayMoveCursor\w*'
        r'|\bCGAssociateMouse\w*|\bIOHIDPost\w*|\bpost_to_pid\b|\bCGEventTapCreate\w*',
        ['CGEventPost(t, e)', 'CGEventPostToPid(p, e)', 'CGEvent::post(t, e)', 'CGEvent::post_to_pid(p, e)',
         'CGWarpMouseCursorPosition(p)', 'CGPostKeyboardEvent(a, b, c)', 'CGEvent::tap_create()']),
}

# Texts that a compiled library must not hold: a name can also be looked up while the program runs.
TEXTS = (r'SkyLight|SLEvent|SLSMain|_AXUIElementGetWindow|CGSMain|CGSConnection|AXManualAccessibility|AXEnhancedUserInterface'
         r'|CGRequest\w*Access|TrustedCheckOptionPrompt|TrustedWithOptions')

# Ordinary code that the rules must leave alone.
CLEAN = [
    'CGPreflightScreenCaptureAccess()', 'AXIsProcessTrusted()', 'extern "C-unwind" fn callback(x: u8) {}',
    'use std::sync::{Arc, Mutex};', 'SCStream::alloc()', 'let request = stop.request();', 'std::time::Instant::now()',
    'SCStreamConfiguration::new()', 'objc2::available!(macos = 12.3)', 'fn process_id(&self) -> i32', 'CGWindowID',
    'msg_send![super(output), init]',
    # Nothing here is a macro or a path of a rule, also when the blanks around `!` and `::` are gone.
    'msg_send ![super(output), init]', 'if sel != asm {}', 'let dbg = !sel;', 'fn a(log: ::core::ffi::c_int) {}',
    'let a = "sel !(x), log :: x";',
]

# macOS 12.2 and older have no ScreenCaptureKit. A program that needs it for sure does not even start there.
# Only the last link step of a program can say that it may be missing, so the app has to do it.
FRAMEWORK = 'ScreenCaptureKit'
MAY_BE_MISSING = f'-weak_framework,{FRAMEWORK}'
LINKS = """Load command 9
          cmd {}
      cmdsize 112
         name /System/Library/Frameworks/{}.framework/Versions/A/{} (offset 24)
   time stamp 2 Thu Jan  1 09:00:02 1970
"""
FILES = {'.rs', '.toml', '.lock', '.md', '.py', ''}

# Our own packages, each with the only folder that it may come from. A new one needs the approval of the user.
LOCAL = {'mac-capture': 'native/mac-capture', 'os-control': 'native/os-control',
         'hypersky-emergency': 'crates/emergency'}
LOCK = 'native/Cargo.lock'
# The one way to write a dependency on such a package, so that nothing has to guess what a line means.
LINK = r'^([\w-]+) = \{ path = "([\w./-]+)" \}$'
MEMBERS = r'^\[workspace\]\n(?:[\w-]+ = .*\n)*members = \["([\w", -]+)"\]$'
PACKAGE = r'^\[package\]\nname = "([^"\n]+)"$'
LOCK_LINE = (r'#.*|version = \d+|\[\[package\]\]|(?:name|version|source|checksum) = "[^"]+"'
             r'|dependencies = \[| "[^"]+",|\]')

# For what is left of a Cargo.toml without its LINK lines.
MANIFEST_RULES = {
    'text that hides its meaning': (
        r'\\|"""|\'\'\'', ['x = { "p\\u0061th" = "x" }', 'description = """', "description = '''"]),
    'file from another place': (
        r'\.\.|["\']/|\bpath\b',
        ['members = ["../crates/input-place"]', 'members = ["/tmp/x"]', "members = ['/tmp/x']", '[lib]\npath = "other.rs"',
         '[patch.crates-io.libc]\npath = "libc"', 'os-control = { path = "os-control", package = "x" }']),
    'build script': (r'\bbuild\b', ['build = "src/setup.rs"', '[build-dependencies]']),
}
MANIFEST_CLEAN = [
    'version = "0.1.0"', 'edition.workspace = true', 'libc = "=0.2.191"',
    '[target.\'cfg(target_os = "macos")\'.dependencies]',
    'dispatch2 = { version = "=0.3.1", default-features = false, features = ["std", "objc2"] }',
]

# For the .rs files of every package in LOCAL.
SOURCE_RULES = {
    'source file from another place': (
        r'\bpath\s*=\s*r?#*"|\binclude(?:_str|_bytes)?(?:\s*!|\s+as\b)',
        ['#[path = "../../x.rs"] mod x;', '#[cfg_attr(unix, path = "x.rs")] mod x;', '#[path = r"x.rs"] mod x;',
         '#[path = r#"x.rs"#] mod x;', 'include!("x")', 'include_str !("x")', 'include_bytes!("x")', 'use std::include as x;']),
}
SOURCE_CLEAN = [
    'use std::path::Path;', 'let mut path = [0_u8; 4];', 'path == "x"', 'path => "x"',
    '/// This does not include a file.',
    # Two halves with a comment between them are two words.
    'in/* x */clude!("x")', 'path /* = */ == "x"',
]
# Only caught without the comments.
HIDDEN = [
    '#[path /* x */ = "x.rs"] mod x;', '#[path // x\n = "x.rs"] mod x;', '#[path = /* x */ "x.rs"] mod x;',
    '#[path /* a /* b */ c */ = "x.rs"] mod x;', 'include /* x */ !("x")', 'include_str // x\n!("x")',
    'use std::include /* x */ as x;', '#[path\u200e= "x.rs"] mod x;', '#[path\u200f= "x.rs"] mod x;',
    '#[path /* x */ = r"x.rs"] mod x;',
    # What looks like a comment inside a text or a character is none, and a quote inside a comment opens no text.
    'let a = "//"; include /* x */ !("x")', 'let a = "/*"; include /* x */ !("x")',
    'let a = "\\"//"; include /* x */ !("x")', 'let a = r"\\"; include /* "*/ !("x")',
    'let a = br"\\"; include /* "*/ !("x")', 'let a = r"\n\\"; include /* "*/ !("x")',
    'let a = r#"" //"#; include /* x */ !("x")', 'let a = \'"\'; include /* x */ !("x")',
    'let a = \'\\"\'; include /* x */ !("x")', 'fn f<\'a>() { include /* \' */ !("x") }',
    '// "\ninclude /* x */ !("x")', '// x\r "\ninclude /* x */ !("x")',
]
# The same for RULES: only caught without the comments and without the blanks around `!` and `::`.
SPREAD = [
    'sel !(x)', 'sel/* x */!(x)', 'msg_send ![x, y]', 'asm !("")', 'extern_methods !(x)', 'AnyClass :: get(c"X")',
    'Sel ::register(c"x")', '# ! [link(name = "x")]', 'File :: create(p)', 'File::\n    options()', 'println !("x")',
    'dbg // x\n!(x)', 'log :: info!("x")', 'tracing\n    ::info!("x")',
]

# These tests read the source of the engine, but only as a text that they compare. No code comes in this way. Exactly
# these lines may stand in exactly these files, each of them once. Anything else like them is caught as before.
READS = [f'        include_str!("../{name}.rs"),'
         for name in ('action', 'control', 'exclude', 'facts', 'lib', 'report', 'text')]
READS_CONTROL = ['    let words: Vec<&str> = include_str!("../control.rs").split_whitespace().collect();']
ALLOWED = {
    'native/os-control/src/tests/opening.rs': READS,
    'native/os-control/src/tests/body.rs': [*READS, '        ("include!", 0),'],
    'native/os-control/src/tests/lists.rs': READS_CONTROL,
    'native/os-control/src/tests/sendable.rs': READS_CONTROL,
}

# Rust does not read a first line like `#!/bin/sh`, and what stands in it could make this check read the rest wrongly.
# Between the `#!` and the `[` of an attribute it takes blanks, new lines and comments, but no documentation.
FIRST_LINES = [
    '#!/bin/sh\n', '#!', '#! x [\n', '\ufeff#!/bin/sh\n', '#!\xa0[no_std]', '#! // x\r[no_std]\n',
    '#! /// x\n[no_std]', '#! //! x\n[no_std]', '#! /** x */ [no_std]', '#! /*! x */ [no_std]', '#! /* x [no_std]',
]
ATTRIBUTES = [
    '#![no_std]', '\ufeff#![no_std]', '#! \n\u200e[no_std]', '#! // x\n[no_std]', '#! //// x\n[no_std]',
    '#! /* x /* y */ */ [no_std]', '#! /**/ [no_std]', '#! /*** x */ [no_std]', '\n#!/bin/sh\n', '//! x\n',
]
BETWEEN = re.compile(r'[\t\n\v\f\r \x85\u200e\u200f\u2028\u2029]+|//(?:(?![/!])|//)[^\n]*|/\*(?![*!])|/\*(?=\*[*/])')

# No test reaches this file, so only its text can show that an open or save panel is not asked for.
PICTURES = 'native/mac-capture/src/mac.rs'
CHILD_WINDOWS = r'if available!\(macos = 14\.2\) \{\s*config\.setIncludeChildWindows\(false\);\s*\}'
CONFIG = 'let config = SCStreamConfiguration::new();\n'
LEFT_OUT = 'if available!(macos = 14.2) {\n    // x\n    config.setIncludeChildWindows(false);\n}\n'
NOT_LEFT_OUT = [
    '', CONFIG, LEFT_OUT, CONFIG + LEFT_OUT.replace('false', 'true'), CONFIG + LEFT_OUT.replace('14.2', '14.0'),
    CONFIG + 'config.setIncludeChildWindows(false);\n', CONFIG + f'/* {LEFT_OUT} */',
    CONFIG + LEFT_OUT + 'config.setIncludeChildWindows(true);\n', CONFIG + CONFIG + LEFT_OUT,
]

# Raw text, text and character. What stands inside them is no code.
TEXT = r"""(?s:\b[bc]?r(#*)".*?"\1|"(?:\\.|[^"\\])*"|'(?:\\.[^'\n]*|[^\\'\n])')"""
# Also the comment to the end of the line, the start of a comment that can hold others, and the two invisible signs
# that Rust takes for a blank and Python does not.
TOKEN = re.compile(TEXT + r'|//[^\n]*|/\*|[\u200e\u200f]')
# Also `::` and `!` with the blanks around them. `!=` is something else, and in `log: ::x` the name is not in the path.
JOINT = re.compile(TEXT + r'|(?<!:)\s*(?P<part>::|!(?!=))\s*')


def found(text, rules=RULES):
    return [name for name, (pattern, _) in rules.items() if re.search(pattern, text)]


def as_rust_reads(data):
    """The text of a source file. A single `\\r` ends no line in Rust, but Python would make one of it."""
    return data.decode('utf-8').replace('\r\n', '\n')


def comment_end(text, at):
    """Where the comment ends that was opened just before `at`."""
    depth = 1
    while depth and (edge := re.compile(r'/\*|\*/').search(text, at)):
        depth += 1 if edge.group(0) == '/*' else -1
        at = edge.end()
    return len(text) if depth else at


def first_line_unread(text):
    """Whether Rust leaves out the first line of this source."""
    text = text[1:] if text.startswith('\ufeff') else text
    at = 2
    while skipped := BETWEEN.match(text, at):
        at = comment_end(text, skipped.end()) if skipped.group(0) == '/*' else skipped.end()
    return text.startswith('#!') and text[at:at + 1] != '['


def without_comments(text):
    """Rust source with a blank for every comment. Texts and characters stay as they are."""
    kept, at = [], 0
    while token := TOKEN.search(text, at):
        start, end = token.span()
        if token.group(0) == '/*':
            end = comment_end(text, end)
        kept += [text[at:start], token.group(0) if token.group(0)[0] in 'bcr"\'' else ' ']
        at = end
    return ''.join(kept) + text[at:]


def joined(text):
    """Rust source without comments, now also without the blanks around `!` and `::`."""
    return JOINT.sub(lambda m: m['part'] or m[0], text)


def hidden(text, rules):
    """The rules that catch Rust source only without its comments, or only without the blanks as well."""
    seen, plain = found(text, rules), without_comments(text)
    more = found(plain, rules) + found(joined(plain), rules)
    return [name for name in rules if name in more and name not in seen]


def without_allowed(name, text):
    """The text of this file with an empty line for each line of ALLOWED, so the other lines keep their numbers.

    `name` is a path from the top of the repository. If one of the lines is missing or there twice, all of them stay."""
    allowed, lines = ALLOWED.get(name, []), text.split('\n')
    if any(lines.count(line) != 1 for line in allowed):
        return text
    return '\n'.join('' if line in allowed else line for line in lines)


def refused(name, text):
    """The rules for Rust source that catch something in this file."""
    text = without_allowed(name, text)
    return [rule for rules in (RULES, SOURCE_RULES) for rule in found(text, rules) + hidden(text, rules)]


def not_allowed():
    """Files that are close to ALLOWED and still have to be caught, each with its text."""
    for file, lines in ALLOWED.items():
        text = '\n'.join(lines)
        yield file.replace('/tests/', '/'), text  # the same text outside of the tests
        yield file.replace('.rs', '_2.rs'), text  # and in another test
        yield file, text.replace('.rs"', '_2.rs"')  # another file is read
        yield file, f'{text}\n{lines[0]}'  # one line is there twice
        yield file, f'{text}\ninclude!("x")'  # something else comes in as well
        if lines[1:]:
            yield file, '\n'.join(lines[1:])  # one line is gone


def leaves_child_windows_out(text):
    """Whether the one place that sets up a picture also leaves out the windows that belong to the window."""
    text = without_comments(text)
    return (text.count('SCStreamConfiguration::') == text.count('setIncludeChildWindows') == 1
            and re.search(CHILD_WINDOWS, text) is not None)


def file_problem(name, plain):
    """`name` is a path from the top of the repository, `plain` says that it is a real file and no link leads to it.

    A Mac does not tell `Build.rs` from `build.rs`, so capital letters do not help."""
    parts = name.lower().split('/')
    return not plain or posixpath.splitext(name)[1] not in FILES or parts[-1] == 'build.rs' or '.cargo' in parts


def package_problems(files):
    """What is wrong with where our own packages come from.

    `files` holds the texts of LOCK and of every Cargo.toml in native/ and in the folders of LOCAL."""
    problems, linked = [], set()
    for file, text in files.items():
        if file == LOCK:
            continue
        folder = posixpath.dirname(file)
        if folder != 'native' and folder not in LOCAL.values():
            problems.append(f'{file}: this package is not on the list')
        for name, path in re.findall(LINK, text, re.M):
            linked.add(name)
            if posixpath.normpath(posixpath.join(folder, path)) != LOCAL.get(name):
                problems.append(f'{file}: {name} comes from {path}')
        problems += [f'{file}: {rule}. If it is only a comment, change its words'
                     for rule in found(re.sub(LINK, '', text, flags=re.M), MANIFEST_RULES)]
    own = {name for name, folder in LOCAL.items() if folder.startswith('native/') and f'{folder}/Cargo.toml' in files}
    members = re.search(MEMBERS, files.get('native/Cargo.toml', ''), re.M)
    if not members or {f'native/{m}' for m in members.group(1).split('", "')} != {LOCAL[name] for name in own}:
        problems.append('native/Cargo.toml: the members are not our packages in native/')
    for name in sorted(own | (linked & set(LOCAL))):
        if re.findall(PACKAGE, files.get(f'{LOCAL[name]}/Cargo.toml', ''), re.M) != [name]:
            problems.append(f'{LOCAL[name]}/Cargo.toml: this is not {name}')
    lock = files.get(LOCK, '')
    problems += [f'{LOCK}: Cargo does not write {line!r}' for line in lock.splitlines()
                 if line and not re.fullmatch(LOCK_LINE, line)]
    # Cargo writes no source for a package from a folder. One of our names with a source is somebody else's package.
    ours = sorted(p.get('name', '?') + (f" from {p['source']}" if 'source' in p else '')
                  for p in lock_packages(lock) if 'source' not in p or p.get('name') in LOCAL)
    if ours != sorted(own | linked):
        problems.append(f'{LOCK}: the packages from folders are {ours}, but Cargo.toml asks for {sorted(own | linked)}')
    return problems


def link_problem(listing):
    """What is wrong with the output of `otool -l` for a program, or nothing."""
    pattern = r'^ *cmd (LC_\w+)\n *cmdsize \d+\n *name (\S.*) \(offset \d+\)$'
    kinds = {kind for kind, name in re.findall(pattern, listing, re.M) if name.split('/')[-1] == FRAMEWORK}
    if not kinds:
        return f'{FRAMEWORK} is not linked, so this proves nothing'
    if kinds != {'LC_LOAD_WEAK_DYLIB'}:
        return f'does not start on a Mac without {FRAMEWORK}: {sorted(kinds)}'
    return None


def app_problem(manifests, build):
    """`manifests` are the Cargo.toml texts outside native/, `build` is the build script of the app."""
    if any('mac-capture' in text for text in manifests) and MAY_BE_MISSING not in build:
        return f'apps/desktop/build.rs: mac-capture is used without {MAY_BE_MISSING!r}'
    return None


def lock_block(name, rest=''):
    return f'\n[[package]]\nname = "{name}"\nversion = "0.1.0"\n{rest}'


# A small copy of native/ that must pass, and one change at a time that must not.
EMERGENCY = 'hypersky-emergency = { path = "../../crates/emergency" }\n'
CONTROL = 'os-control = { path = "../os-control" }\n'
REGISTRY = 'source = "registry+https://github.com/rust-lang/crates.io-index"\n'
TREE = {
    'native/Cargo.toml': '[workspace]\nresolver = "2"\nmembers = ["mac-capture", "os-control"]\n',
    'native/mac-capture/Cargo.toml': '[package]\nname = "mac-capture"\n\n[dependencies]\n'
                                     f'{EMERGENCY}libc = "=0.2.191"\n{CONTROL}',
    'native/os-control/Cargo.toml': f'[package]\nname = "os-control"\n\n[dependencies]\n{EMERGENCY}',
    'crates/emergency/Cargo.toml': '[package]\nname = "hypersky-emergency"\n',
    LOCK: '# This file is written by Cargo.\nversion = 4\n' + lock_block('hypersky-emergency')
          + lock_block('libc', REGISTRY + 'checksum = "65cd"\n')
          + lock_block('mac-capture', 'dependencies = [\n "hypersky-emergency",\n "libc",\n "os-control",\n]\n')
          + lock_block('os-control', 'dependencies = [\n "hypersky-emergency",\n]\n'),
}
CAPTURE, TOP = 'native/mac-capture/Cargo.toml', 'native/Cargo.toml'
# (file, old text, new text, what the check must say). Without an old text the new text is added at the end.
CASES = [
    (CAPTURE, '"../../crates/emergency"', '"../emergency"', 'hypersky-emergency comes from ../emergency'),
    (CAPTURE, '"../../crates/emergency"', '"/../../crates/emergency"', 'hypersky-emergency comes from /'),
    (CAPTURE, '', 'input-place = { path = "../../crates/input-place" }\n', 'input-place comes from'),
    (CAPTURE, '"../os-control" }', '"../os-control", package = "x" }', 'file from another place'),
    (TOP, '', '\n[patch.crates-io]\nlibc = { path = "libc" }\n', 'libc comes from'),
    ('native/input-place/Cargo.toml', '', '[package]\nname = "input-place"\n', 'this package is not on the list'),
    (TOP, ', "os-control"', '', 'the members are not'),
    (TOP, '"os-control"', '"os-control", "input-place"', 'the members are not'),
    (TOP, '"mac-capture", "os-control"', '"*"', 'the members are not'),
    ('crates/emergency/Cargo.toml', 'hypersky-emergency', 'other', 'this is not hypersky-emergency'),
    ('native/os-control/Cargo.toml', '"os-control"', '"other"', 'this is not os-control'),
    (LOCK, '', lock_block('nix'), 'the packages from folders are'),
    (LOCK, '', lock_block('os-control', REGISTRY), 'the packages from folders are'),
    (LOCK, '', lock_block('os-control'), 'the packages from folders are'),
    (LOCK, lock_block('hypersky-emergency'), '', 'the packages from folders are'),
    (LOCK, '', '\n[[ package ]]\n', 'Cargo does not write'),
    (LOCK, '', "source = 'x'\n", 'Cargo does not write'),
]
# (path, whether it is a real file that no link leads to)
FILES_BAD = [('native/x.rs', False), ('crates/emergency', False), ('native/x.sh', True), ('crates/emergency/Build.rs', True),
             ('native/.Cargo/config.toml', True), ('.cargo', True)]
FILES_GOOD = ['native/.gitignore', 'native/mac-capture/src/mac.rs', 'native/ci/check.py', 'crates/emergency/Cargo.toml', LOCK]


def package_self_test():
    alone = {}  # the same copy without os-control
    for file, text in TREE.items():
        if file != 'native/os-control/Cargo.toml':
            text = text.split(lock_block('os-control'))[0]
            for part in (', "os-control"', CONTROL, ' "os-control",\n'):
                text = text.replace(part, '')
            alone[file] = text
    bad = [('must pass', package_problems(tree)) for tree in (TREE, alone) if package_problems(tree)]
    for file, old, new, says in CASES:
        text = TREE.get(file, '')
        if old not in text:
            bad.append(('case changes nothing', file, old))
        changed = {**TREE, file: text.replace(old, new) if old else text + new}
        if not any(says in problem for problem in package_problems(changed)):
            bad.append((file, old, new, says))
    bad += [x for x in FILES_BAD if not file_problem(*x)] + [x for x in FILES_GOOD if file_problem(x, True)]
    if bad:
        raise SystemExit(f'package self-test failed: {bad}')
    print(f'self-test: {len(CASES) + len(FILES_BAD)} other places caught, {2 + len(FILES_GOOD)} good ones passed')


def self_test():
    strong, weak, other = (LINKS.format(kind, name, name) for kind, name in [
        ('LC_LOAD_DYLIB', FRAMEWORK), ('LC_LOAD_WEAK_DYLIB', FRAMEWORK), ('LC_LOAD_DYLIB', 'AppKit')])
    uses, says = 'mac-capture = { path = "x" }', f'cargo:rustc-link-arg-bins=-Wl,{MAY_BE_MISSING}'
    links = [link_problem(x) is None for x in (strong, other, '', strong + weak, weak, other + weak)]
    links += [app_problem(*x) is None for x in (([uses], ''), ([''], ''), (['', uses], says))]
    if links != [False, False, False, False, True, True, False, True, True]:
        raise SystemExit(f'link self-test failed: {links}')
    groups = [(RULES, CLEAN), (MANIFEST_RULES, MANIFEST_CLEAN), (SOURCE_RULES, SOURCE_CLEAN)]
    bad = [(name, s) for rules, _ in groups for name, (_, samples) in rules.items() for s in samples
           if name not in found(s, rules)]
    bad += [('clean', s) for rules, lines in groups for s in lines if found(s, rules)]
    bad += [('hidden', s) for rules, lines in ((SOURCE_RULES, HIDDEN), (RULES, SPREAD)) for s in lines
            if found(s, rules) or not hidden(s, rules)]
    bad += [('clean without comments', s) for rules in (RULES, SOURCE_RULES) for s in CLEAN + SOURCE_CLEAN
            if hidden(s, rules)]
    bad += [('first line', s) for s in FIRST_LINES if not first_line_unread(s)]
    bad += [('attribute', s) for s in ATTRIBUTES if first_line_unread(s)]
    bad += [('child windows', s) for s in NOT_LEFT_OUT if leaves_child_windows_out(s)]
    bad += [('child windows', s) for s in [CONFIG + LEFT_OUT] if not leaves_child_windows_out(s)]
    bad += [('line ends', s) for s in [as_rust_reads(b'a\r\nb\rc')] if s != 'a\nb\rc']
    bad += [('allowed', file) for file, lines in ALLOWED.items() if refused(file, '\n'.join(lines))]
    bad += [('not allowed', *close) for close in not_allowed() if not refused(*close)]
    if bad:
        raise SystemExit(f'rule self-test failed: {bad}')
    package_self_test()
    samples = sum(len(s) for rules, _ in groups for _, s in rules.values())
    samples += len(HIDDEN) + len(SPREAD) + len(FIRST_LINES) + len(NOT_LEFT_OUT) + len(list(not_allowed()))
    clean = sum(len(lines) for _, lines in groups) + len(ATTRIBUTES) + len(ALLOWED) + 1
    print(f'self-test: {samples} samples caught, {clean} clean lines passed')


def lock_packages(text):
    for block in text.split('[[package]]')[1:]:
        yield {k: v for k, v in re.findall(r'^(name|version|source) = "([^"]+)"$', block, re.M)}


def check():
    listed = subprocess.run(['git', '-C', str(ROOT), 'ls-files', '-co', '--exclude-standard', '-z', '.'],
                            check=True, capture_output=True, text=True).stdout.split('\0')
    problems, sources = [], 0
    for name in filter(None, listed):
        path = ROOT / name
        if path.is_symlink() or path.suffix not in FILES or path.name == 'build.rs' or '.cargo' in path.parts:
            problems.append(f'{name}: this kind of file is not allowed here')
        elif path.suffix in ('.rs', '.toml'):
            sources += 1
            text = without_allowed(f'native/{name}', as_rust_reads(path.read_bytes()))
            for rule, (pattern, _) in RULES.items():
                problems += [f'{name}:{text.count(chr(10), 0, m.start()) + 1}: {rule}: {m.group(0)!r}'
                             for m in re.finditer(pattern, text)]
            if path.suffix == '.rs':
                problems += [f'{name}: {rule}, seen without comments and blanks' for rule in hidden(text, RULES)]
    if not sources:
        problems.append('no source files were found')
    notices = (ROOT / 'THIRD_PARTY.md').read_text(encoding='utf-8')
    for p in lock_packages((ROOT / 'Cargo.lock').read_text(encoding='utf-8')):
        source = p.get('source')
        if source is None:
            continue
        if source != 'registry+https://github.com/rust-lang/crates.io-index':
            problems.append(f"Cargo.lock: {p['name']} comes from {source}")
        if f"| `{p['name']}` | {p['version']} |" not in notices:
            problems.append(f"THIRD_PARTY.md: {p['name']} {p['version']} is missing")
    repo = ROOT.parent
    # Cargo reads settings from every folder above native/ too, and those can swap a package for a folder.
    shared = subprocess.run(['git', '-C', str(repo), 'ls-files', '-co', '--exclude-standard', '-z', '--',
                             *(folder for folder in LOCAL.values() if not folder.startswith('native/'))],
                            check=True, capture_output=True, text=True).stdout.split('\0')
    used = [f'native/{name}' for name in listed if name] + [name for name in shared if name]
    files = {}
    for name in used + ['.cargo'] * (repo / '.cargo').exists():
        path = repo / name
        if file_problem(name, path.is_file() and path.resolve() == path):
            problems.append(f'{name}: this kind of file is not allowed here')
        elif name.endswith('.rs'):
            text = as_rust_reads(path.read_bytes())
            if first_line_unread(text):
                problems.append(f'{name}: Rust does not read the first line')
            text = without_allowed(name, text)
            problems += [f'{name}: {rule}' for rule in found(text, SOURCE_RULES)]
            problems += [f'{name}: {rule}, seen without comments and blanks' for rule in hidden(text, SOURCE_RULES)]
        elif name == LOCK or name.lower().endswith('/cargo.toml'):
            files[name] = path.read_text(encoding='utf-8')
    if PICTURES not in used or not leaves_child_windows_out(as_rust_reads((repo / PICTURES).read_bytes())):
        problems.append(f'{PICTURES}: the windows that belong to the window are not left out')
    problems += package_problems(files)
    outside = subprocess.run(['git', '-C', str(repo), 'ls-files', '-co', '--exclude-standard', '-z', '--',
                              '*Cargo.toml', ':!native'], check=True, capture_output=True, text=True).stdout.split('\0')
    texts = [(repo / name).read_text(encoding='utf-8') for name in filter(None, outside)]
    build = repo / 'apps/desktop/build.rs'
    if not texts or not build.is_file():
        problems.append('the app was not found')
    elif problem := app_problem(texts, build.read_text(encoding='utf-8')):
        problems.append(problem)
    if problems:
        raise SystemExit('\n'.join(problems))
    print(f'{sources} source files passed')


def check_objects(files):
    """The compiler's own list of imported names, so an alias in the source does not hide a call."""
    rules = [RULES[n][0] for n in ('private macOS API', 'permission prompt', 'operating system input')]
    if not files:
        raise SystemExit('no compiled libraries were given')
    for file in files:
        names = subprocess.run(['nm', '-u', '-j', file], check=True, capture_output=True, text=True).stdout.split()
        if not names:
            raise SystemExit(f'{file}: no imported names were read')
        # C names carry one extra leading underscore in a Mach-O file. Rust names (__R, __Z) are not C calls.
        hits = [n for n in names if not n.startswith(('__R', '__Z')) and any(re.search(r, n[1:]) for r in rules)]
        if hits:
            raise SystemExit(f'{file}: {sorted(set(hits))}')
        texts = subprocess.run(['strings', '-a', file], check=True, capture_output=True, text=True).stdout.splitlines()
        if not texts:
            raise SystemExit(f'{file}: no texts were read')
        hits = sorted({m.group(0) for line in texts for m in re.finditer(TEXTS, line)})
        if hits:
            raise SystemExit(f'{file}: texts {hits}')
        print(f'{Path(file).name}: {len(names)} imported names and {len(texts)} texts passed')


def check_programs(files):
    """What macOS itself reads before it starts a program."""
    if not files:
        raise SystemExit('no programs were given')
    for file in files:
        listing = subprocess.run(['otool', '-arch', 'all', '-l', file], check=True, capture_output=True, text=True).stdout
        if problem := link_problem(listing):
            raise SystemExit(f'{file}: {problem}')
        print(f'{Path(file).name}: also starts without {FRAMEWORK}')


if __name__ == '__main__':
    if sys.argv[1:] == ['--self-test']:
        self_test()
    elif sys.argv[1:2] == ['--objects']:
        check_objects(sys.argv[2:])
    elif sys.argv[1:2] == ['--programs']:
        check_programs(sys.argv[2:])
    elif not sys.argv[1:]:
        check()
    else:
        raise SystemExit(__doc__)
