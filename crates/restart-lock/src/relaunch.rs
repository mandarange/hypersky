//! Records written by one test process and read by another, really started one.
//! Only files in a temporary folder, no input and no app data.
use super::*;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
const DIR: &str = "RESTART_LOCK_TEST_DIR";
const STEP: &str = "RESTART_LOCK_TEST_STEP";
const CHILD: &str = "tests::relaunch::every_new_process_returns_to_ready";

struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("restart-lock-{}-{name}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    /// Starts a new process for one step and returns its pid and what it saw.
    fn launch(&self, step: &str) -> Seen {
        let out = Command::new(std::env::current_exe().unwrap())
            .args([CHILD, "--exact", "--test-threads=1"])
            .env(DIR, &self.0)
            .env(STEP, step)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{step}: child process died\n{}",
            String::from_utf8_lossy(&out.stdout)
        );
        let text = fs::read_to_string(self.0.join("seen")).unwrap();
        fs::remove_file(self.0.join("seen")).unwrap();
        let v: Vec<_> = text.lines().map(str::to_owned).collect();
        assert_ne!(v[0], std::process::id().to_string());
        Seen {
            pid: v[0].clone(),
            decided: v[1].clone(),
            done: v[2].clone(),
            after: v[3].clone(),
            inputs: v[4].parse().unwrap(),
            run: v[5].parse().unwrap(),
            nonce: v[6].parse().unwrap(),
        }
    }
    fn memory(&self) -> Memory {
        load(&self.0)
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[derive(Debug)]
struct Seen {
    pid: String,
    decided: String,
    done: String,
    after: String,
    inputs: usize,
    run: Id,
    nonce: Id,
}
impl Seen {
    fn is(&self, decided: State, done: &str, after: State, inputs: usize) {
        assert_eq!(
            (&*self.decided, &*self.done, &*self.after, self.inputs),
            (
                &*format!("{decided:?}"),
                done,
                &*format!("{after:?}"),
                inputs
            ),
            "{self:?}"
        );
    }
}

fn save_pair(dir: &Path, book: &Option<Book>, mark: &Option<Mark>) {
    fs::create_dir_all(dir).unwrap();
    for (name, bytes) in [
        (
            "book",
            book.as_ref()
                .map(|b| b.lines.iter().flat_map(|l| l.raw.clone()).collect()),
        ),
        ("mark", mark.map(Mark::bytes)),
    ] {
        match bytes {
            Some(bytes) => fs::write(dir.join(name), bytes).unwrap(),
            None => drop(fs::remove_file(dir.join(name))),
        }
    }
}
fn save(dir: &Path, m: &Memory) {
    assert!(m.temp.is_none() && m.stage.is_none() && m.moving.is_none());
    save_pair(dir, &m.book, &m.mark);
    for (i, mode) in m.modes.iter().enumerate() {
        fs::write(dir.join(format!("mode{i}")), mode.bytes()).unwrap()
    }
    for (id, (book, mark)) in &m.saved {
        save_pair(&dir.join("saved").join(id.to_string()), book, mark)
    }
}
fn load_pair(dir: &Path) -> (Option<Book>, Option<Mark>) {
    let book = fs::read(dir.join("book")).ok().map(|bytes| {
        let id = Id::from_le_bytes(bytes[6..22].try_into().unwrap());
        let lines = bytes
            .chunks(ROW)
            // A damaged row keeps its bytes only: nobody can read its numbers.
            .map(|raw| {
                Line::parse(id, raw).unwrap_or(Line {
                    seq: 0,
                    run: 0,
                    item: 0,
                    event: Event::Erase,
                    raw: raw.to_vec(),
                    build: 0,
                    mode: 0,
                })
            })
            .collect();
        Book { id, lines }
    });
    let mark = fs::read(dir.join("mark"))
        .ok()
        .map(|b| Mark::parse(&b).unwrap());
    (book, mark)
}
fn load(dir: &Path) -> Memory {
    let (book, mark) = load_pair(dir);
    let mut m = Memory {
        book,
        mark,
        modes: [0, 1]
            .map(|i| Mode::parse(&fs::read(dir.join(format!("mode{i}"))).unwrap_or_default())),
        ..Memory::default()
    };
    for e in fs::read_dir(dir.join("saved")).into_iter().flatten() {
        let e = e.unwrap();
        let id = e.file_name().to_str().unwrap().parse().unwrap();
        m.saved.insert(id, load_pair(&e.path()));
    }
    m
}
/// Stands for the caller's secure random value. Test use only.
pub(super) fn random() -> Id {
    use std::hash::{BuildHasher, Hasher, RandomState};
    let n = || Id::from(RandomState::new().build_hasher().finish());
    n() << 64 | n()
}
/// The target app was opened again after every closed item and replacement, so
/// the reopen rule never explains a refusal here.
fn target(m: &Machine) -> (Details, Proof) {
    let closed: Vec<Id> = m
        .items()
        .into_iter()
        .flatten()
        .filter(|(_, x)| x.closed)
        .map(|(id, _)| id)
        .collect();
    let mut p = proof(&closed);
    p.start = Tick::Value(Elapsed(800000));
    let process = p.current;
    (Details { process, ..d() }, p)
}
fn child(dir: &Path, step: &str) {
    let mut m = Machine::default();
    m.facts.archive_id = Some(random());
    m.mem = load(dir);
    let run = m.restart();
    let decided = m.decide(run, SAFE, OkWrite);
    let mut nonce = 0;
    let done = match step {
        "known" | "unknown" => {
            let (d, p) = target(&m);
            let t = [Timing::NoStop, Timing::DuringRead][usize::from(step == "unknown")];
            match m.begin(Human, true, d, &p) {
                Some(a) => format!("{:?}", m.drive(a, Human, &p, exact(t), OkWrite))
                    .split('(')
                    .next()
                    .unwrap()
                    .to_owned(),
                None => "Refused".into(),
            }
        }
        "answer" => match m.show(SAFE) {
            Some(t) => {
                nonce = t.nonce;
                format!("{:?}", press(&mut m, t, OkWrite))
            }
            None => "Refused".into(),
        },
        _ => "Looked".into(),
    };
    save(dir, &m.mem);
    let seen = format!(
        "{}\n{decided:?}\n{done}\n{:?}\n{}\n{run}\n{nonce}\n",
        std::process::id(),
        m.state(),
        m.simulated_requests().len()
    );
    fs::write(dir.join("seen"), seen).unwrap()
}
/// Every run, item, record and folder number, in the current record and in all
/// kept originals. A number used for two different things appears twice.
fn numbers(m: &Memory) -> Vec<Id> {
    let mut v: Vec<Id> = m.saved.keys().copied().collect();
    for b in m
        .book
        .iter()
        .chain(m.saved.values().filter_map(|x| x.0.as_ref()))
    {
        v.push(b.id);
        for l in &b.lines {
            match l.event {
                Event::Start(_) | Event::Header => v.push(l.run),
                Event::Before(_) => v.push(l.item),
                _ => (),
            }
        }
    }
    v
}
fn all_different(m: &Memory, seen: &[Seen]) {
    let mut v = numbers(m);
    v.extend(seen.iter().map(|s| s.nonce).filter(|n| *n != 0));
    let n = v.len();
    v.sort();
    v.dedup();
    assert_eq!(v.len(), n, "a number was used twice");
    for x in [0, 1] {
        let mut v: Vec<_> = seen
            .iter()
            .map(|s| (s.run, s.pid.parse().unwrap()))
            .collect();
        v.sort_by_key(|k: &(Id, Id)| if x == 0 { k.0 } else { k.1 });
        v.dedup_by_key(|k| if x == 0 { k.0 } else { k.1 });
        assert_eq!(v.len(), seen.len(), "a run number or process was reused");
    }
}

#[test]
fn every_new_process_returns_to_ready() {
    if let (Some(dir), Ok(step)) = (std::env::var_os(DIR), std::env::var(STEP)) {
        return child(Path::new(&dir), &step);
    }
    let f = Folder::new("ready");
    let mut seen = vec![];
    for n in 1..=4 {
        let s = f.launch("known");
        eprintln!("process {n}: {s:?}");
        s.is(Ready, "Known", Ready, 1);
        assert_eq!(f.memory().book.unwrap().scan().unwrap().len(), n);
        seen.push(s)
    }
    all_different(&f.memory(), &seen);
}
#[test]
fn unfinished_item_is_closed_by_the_next_process() {
    let f = Folder::new("close");
    let a = f.launch("unknown");
    eprintln!("process 1: {a:?}");
    a.is(Ready, "SentUnconfirmed", Stopped, 1);
    let b = f.launch("answer");
    eprintln!("process 2: {b:?}");
    b.is(Review, "Closed", RestartRequired, 0);
    let c = f.launch("look");
    c.is(Ready, "Looked", Ready, 0);
    let e = f.launch("known");
    e.is(Ready, "Known", Ready, 1);
    all_different(&f.memory(), &[a, b, c, e]);
}
#[test]
fn kept_originals_share_no_number_with_later_processes() {
    let f = Folder::new("originals");
    let mut seen = vec![];
    for round in 0..3 {
        for step in ["known", "known"] {
            let s = f.launch(step);
            eprintln!("round {round} {step}: {s:?}");
            s.is(Ready, "Known", Ready, 1);
            seen.push(s)
        }
        let book = f.0.join("book");
        let mut bytes = fs::read(&book).unwrap();
        *bytes.last_mut().unwrap() ^= 1;
        fs::write(&book, &bytes).unwrap();
        let s = f.launch("answer");
        eprintln!("round {round} replace: {s:?}");
        s.is(Reset, "Replaced", RestartRequired, 0);
        seen.push(s);
        assert_eq!(f.memory().saved.len(), round + 1);
        assert!(f
            .memory()
            .saved
            .values()
            .any(|x| x.0.as_ref().is_some_and(|b| b
                .lines
                .iter()
                .flat_map(|l| l.raw.clone())
                .eq(bytes.iter().copied()))));
    }
    let s = f.launch("look");
    s.is(Ready, "Looked", Ready, 0);
    seen.push(s);
    all_different(&f.memory(), &seen);
}
