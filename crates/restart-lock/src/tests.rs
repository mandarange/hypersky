use super::*;
#[path = "direct.rs"]
mod direct;
#[path = "ids.rs"]
mod ids;
#[path = "r4.rs"]
mod r4;
#[path = "r5.rs"]
mod r5;
#[path = "r6.rs"]
mod r6;
#[path = "reasons.rs"]
mod reasons;
#[path = "regression.rs"]
mod regression;
#[path = "relaunch.rs"]
mod relaunch;
use Check::Yes;
use Fault::{Crash, Fail, None as OkWrite};
use Origin::LocalHuman as Human;
use State::*;
use Step::*;
const SAFE: Safety = Safety {
    previous_ended: Yes,
    released: Yes,
    stop_ready: Yes,
    writable: Yes,
    readable: Yes,
    current_format: Yes,
};
const OLD: Process = Process {
    pid: Some(41),
    started: Some(Calendar {
        seconds: 543210,
        micros: 1,
    }),
};
const NEW: Process = Process {
    pid: Some(41),
    started: Some(Calendar {
        seconds: 943210,
        micros: 1,
    }),
};
fn d() -> Details {
    Details {
        process: OLD,
        app: "APP_SECRET".into(),
        kind: 77,
        pieces: 2,
        attempted: 654321,
        reason: Cause::Button,
    }
}
#[path = "cut_tests.rs"]
mod cuts;
#[path = "format_tests.rs"]
mod matrix;
/// Fixture numbers stay tiny (group 0), and no run may use group 0.
pub(super) fn fresh() -> Id {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed).into()
}
impl Machine {
    fn restart(&mut self) -> Id {
        self.restart_with(Some(relaunch::random()))
    }
}
impl Right {
    fn new(run: Id, item: Id) -> Self {
        Self::with(run, item, fresh())
    }
}
impl Default for Machine {
    fn default() -> Self {
        Self::new(
            Limit::new::<{ ROW * 64 }>(),
            Facts {
                translation: Translation::Value(0, 4),
                boot: BootRead::Value(Boot(1)),
                elapsed: Tick::Value(Elapsed(765432)),
                inventory: Yes,
                builds: BTreeMap::from([(1, Yes)]),
                current: 1,
                signed_self: Yes,
                lock: Yes,
                same_path: Yes,
                non_inherited: Yes,
                processes: Some(1),
                product: Acl::Clear,
                ancestor: Acl::Deny,
                paths: Yes,
                archive_read: Yes,
                target_bound: Yes,
                archive_id: Some(fresh()),
                storage_error: None,
                erase_again: None,
            },
        )
    }
}
fn proof(ids: &[Id]) -> Proof {
    Proof {
        after: Read::Present(if ids.is_empty() { OLD } else { NEW }),
        boot: BootRead::Value(Boot(1)),
        start: Tick::Value(Elapsed(1)),
        now_after_start: Tick::Value(Elapsed(999999)),
        signed: Yes,
        bound: Yes,
        app: d().app,
        current: if ids.is_empty() { OLD } else { NEW },
        checks: ids
            .iter()
            .map(|&item| Clearance {
                item,
                previous: OLD,
                read: Read::Present(NEW),
            })
            .collect(),
    }
}
fn exact(timing: Timing) -> Evidence {
    Evidence::Requested {
        timing,
        no_sleep: Yes,
        exact: Yes,
    }
}
fn boot(m: &mut Machine, want: State) {
    let before = m.simulated_requests().to_vec();
    let run = m.restart();
    assert!(m.begin(Human, true, d(), &proof(&[])).is_none());
    assert_eq!(m.decide(run, SAFE, OkWrite), want);
    if want != Ready {
        assert!(m.begin(Human, true, d(), &proof(&[])).is_none())
    }
    assert_eq!(m.simulated_requests(), before)
}
fn empty() -> Machine {
    let mut m = Machine::default();
    boot(&mut m, Ready);
    m
}
fn act(m: &mut Machine, e: Evidence, f: Fault) -> Id {
    let a = m.begin(Human, true, d(), &proof(&[])).unwrap();
    let id = a.id;
    m.simulate(a, Human, e, f);
    id
}
fn pending() -> (Machine, Id) {
    let mut m = empty();
    let id = act(&mut m, exact(Timing::DuringRead), OkWrite);
    boot(&mut m, Review);
    (m, id)
}
fn two() -> (Machine, Id, Id) {
    let (mut m, id) = pending();
    let b = fresh();
    let run = m.run();
    m.mem.book.as_mut().unwrap().push(run, 0, Event::Header);
    m.mem
        .book
        .as_mut()
        .unwrap()
        .push(run, b, Event::Before(Some(d())));
    m.mem.sync();
    boot(&mut m, Review);
    (m, id, b)
}
fn press(m: &mut Machine, t: Ticket, f: Fault) -> Reply {
    m.confirm(t, Human, SAFE, Wall(765432), f)
}
fn close(m: &mut Machine) -> Id {
    let t = m.show(SAFE).unwrap();
    let id = t.item().unwrap();
    assert_eq!(press(m, t, OkWrite), Reply::Closed);
    assert_eq!(m.items().unwrap()[&id].result, Outcome::Unknown);
    assert!(m.begin(Human, true, d(), &proof(&[])).is_none());
    id
}
fn closed() -> (Machine, Id) {
    let (mut m, id) = pending();
    close(&mut m);
    assert_eq!(m.state(), RestartRequired);
    boot(&mut m, Ready);
    (m, id)
}
fn lost() -> Machine {
    let (mut m, _) = pending();
    m.damage(Damage::ChangedByte);
    boot(&mut m, Reset);
    m
}
fn erase(m: &mut Machine, id: Id, f: Fault) -> Reply {
    m.facts.erase_again = Some(proof(&[id]));
    let t = m.ask_erase(id, Human, &proof(&[id])).unwrap();
    press(m, t, f)
}
#[test]
fn normal() {
    for t in [Timing::NoStop, Timing::AfterRecord] {
        let mut m = empty();
        let id = act(&mut m, exact(t), OkWrite);
        m.stop();
        boot(&mut m, Ready);
        assert_eq!(m.items().unwrap()[&id].result, Outcome::Known)
    }
}
#[test]
fn repeat() {
    let (mut m, id) = pending();
    for _ in 0..4 {
        boot(&mut m, Review);
        assert_eq!(m.show(SAFE).unwrap().item(), Some(id))
    }
    close(&mut m);
    for _ in 0..4 {
        boot(&mut m, Ready);
        assert!(m.items().unwrap()[&id].closed)
    }
    assert_eq!(m.simulated_requests(), [id])
}
#[test]
fn one_only() {
    let (mut m, a, b) = two();
    assert_eq!(close(&mut m), a);
    boot(&mut m, Review);
    assert_eq!(m.show(SAFE).unwrap().item(), Some(b));
    assert!(m.items().unwrap()[&a].closed)
}
#[test]
fn request_cuts() {
    for (step, state, count) in [
        (Before, Ready, 0),
        (BeforeMark, Review, 0),
        (Request, Review, 0),
        (Result, Review, 1),
        (ResultMark, Ready, 1),
    ] {
        for f in [Crash(step), Fail(step)] {
            let mut m = empty();
            let id = act(&mut m, exact(Timing::AfterDecision), f);
            assert_eq!(m.simulated_requests().len(), count);
            boot(&mut m, state);
            if state == Review {
                assert_eq!(m.items().unwrap()[&id].result, Outcome::Unknown)
            }
        }
    }
}
#[test]
fn close_cuts() {
    for (f, state) in [
        (Crash(Close), Review),
        (Crash(CloseMark), Ready),
        (OkWrite, Ready),
    ] {
        let (mut m, id) = pending();
        let t = m.show(SAFE).unwrap();
        press(&mut m, t, f);
        boot(&mut m, state);
        assert_eq!(m.items().unwrap()[&id].closed, state == Ready)
    }
}
#[test]
fn stale() {
    let (mut m, id) = pending();
    let old = m.show(SAFE).unwrap();
    boot(&mut m, Review);
    let t = m.show(SAFE).unwrap();
    assert_eq!(press(&mut m, old, OkWrite), Reply::Rejected);
    m.dismiss();
    assert_eq!(press(&mut m, t, OkWrite), Reply::Rejected);
    let t = m.show(SAFE).unwrap();
    assert!(!m.late(id, OkWrite));
    m.dismiss();
    assert_eq!(press(&mut m, t, OkWrite), Reply::Rejected);
    let t = m.show(SAFE).unwrap();
    assert_eq!(press(&mut m, t, OkWrite), Reply::Closed);
    assert_eq!(press(&mut m, t, OkWrite), Reply::Rejected);
    assert_eq!(m.mem.book.unwrap().lines.len(), 4)
}
#[test]
fn priority() {
    for mut m in [pending().0, lost()] {
        let t = m.show(SAFE).unwrap();
        m.stop();
        assert_eq!(press(&mut m, t, OkWrite), Reply::Rejected);
        assert_eq!(m.state(), Stopped)
    }
}
#[test]
fn damage() {
    for x in [
        Damage::MissingBook,
        Damage::Torn,
        Damage::ChangedByte,
        Damage::Backward,
        Damage::BadMark,
        Damage::MissingMark,
        Damage::WrongBook,
        Damage::Ahead,
    ] {
        let (mut m, _) = pending();
        m.damage(x);
        let old = m.mem.book.clone();
        let key = m.mem.original();
        boot(&mut m, Reset);
        assert!(m.items().is_none());
        let t = m.show(SAFE).unwrap();
        assert_eq!(press(&mut m, t, OkWrite), Reply::Replaced);
        if let Some(b) = old {
            assert_eq!(m.mem.saved[&m.facts.archive_id.unwrap()].0, Some(b))
        }
        assert!(
            matches!(m.mem.book.as_ref().unwrap().lines[0].event,Event::Start(Some((o,_))) if o.old==key.1&&o.had_book==key.0.is_some()&&Some(o.archive)==m.facts.archive_id)
        );
        boot(&mut m, Ready)
    }
}
#[test]
fn unavailable() {
    for c in [Check::Unknown, Check::No] {
        for s in [
            Safety {
                previous_ended: c,
                ..SAFE
            },
            Safety {
                released: c,
                ..SAFE
            },
            Safety {
                stop_ready: c,
                ..SAFE
            },
            Safety {
                readable: c,
                ..SAFE
            },
            Safety {
                writable: c,
                ..SAFE
            },
            Safety {
                current_format: c,
                ..SAFE
            },
        ] {
            for mut m in [empty(), pending().0, lost()] {
                let run = m.restart();
                assert_eq!(m.decide(run, s, OkWrite), Unavailable);
                assert!(m.items().is_none());
                assert!(m.show(SAFE).is_none());
                assert_eq!(m.decide(run, SAFE, OkWrite), Unavailable)
            }
        }
    }
}
#[test]
fn late_success() {
    let (mut m, id) = closed();
    assert!(!m.late(id, OkWrite));
    boot(&mut m, Ready);
    assert_eq!(m.items().unwrap()[&id].result, Outcome::Unknown);
    assert_eq!(m.simulated_requests(), [id])
}
#[test]
fn new_approval() {
    let (mut m, id) = closed();
    let p = proof(&[id]);
    let next = Details {
        process: NEW,
        ..d()
    };
    assert!(m.begin(Human, false, next.clone(), &p).is_none());
    let a = m.begin(Human, true, next.clone(), &p).unwrap();
    assert!(a.requires_unknown_warning());
    boot(&mut m, Ready);
    assert!(m
        .simulate(a, Human, exact(Timing::NoStop), OkWrite)
        .is_none());
    let a = m.begin(Human, true, next, &p).unwrap();
    let b = m
        .simulate(a, Human, Evidence::CallUnknown, OkWrite)
        .unwrap();
    assert_ne!(b, id);
    boot(&mut m, Review);
    assert_eq!(m.show(SAFE).unwrap().item(), Some(b));
    assert_eq!(m.simulated_requests(), [id])
}
#[test]
fn origin() {
    for mut m in [pending().0, lost()] {
        let t = m.show(SAFE).unwrap();
        for o in [
            Origin::Web,
            Origin::Model,
            Origin::Cli,
            Origin::Setting,
            Origin::Remote,
            Origin::Bot,
            Origin::Automation,
        ] {
            assert_eq!(m.confirm(t, o, SAFE, Wall(1), OkWrite), Reply::Rejected)
        }
    }
}
#[test]
fn first() {
    for f in [
        Crash(Start),
        Crash(StartMark),
        Fail(Start),
        Fail(StartMark),
        OkWrite,
    ] {
        let mut m = Machine::default();
        let run = m.restart();
        let state = m.decide(run, SAFE, f);
        assert_eq!(state, if f == OkWrite { Ready } else { Unavailable });
        assert!(m.simulated_requests().is_empty());
        boot(&mut m, Ready);
        assert!(m.mem.aligned());
        assert_eq!(m.mem.mark.unwrap().1, 1)
    }
}
#[test]
fn reset_cuts() {
    for missing in [false, true] {
        for step in [Archive, Start, StartMark] {
            let mut m = lost();
            if missing {
                m.damage(Damage::MissingMark);
                boot(&mut m, Reset)
            }
            let old = m.mem.book.clone().unwrap();
            let t = m.show(SAFE).unwrap();
            assert_eq!(press(&mut m, t, Crash(step)), Reply::Interrupted);
            boot(&mut m, Reset);
            assert!(
                m.mem.book.as_ref() == Some(&old)
                    || m.mem.saved.values().any(|v| v.0.as_ref() == Some(&old))
            );
            m.facts.archive_id = Some(fresh());
            let t = m.show(SAFE).unwrap();
            assert_eq!(press(&mut m, t, OkWrite), Reply::Replaced);
            boot(&mut m, Ready);
            assert!(m.mem.saved.values().any(|v| v.0.as_ref() == Some(&old)))
        }
    }
}
#[test]
fn marks() {
    for (n, state) in [(1, Ready), (2, Reset)] {
        let (mut m, _) = closed();
        m.damage(Damage::Behind(n));
        boot(&mut m, state)
    }
    let (mut m, _) = pending();
    m.damage(Damage::Behind(1));
    let run = m.restart();
    assert_eq!(m.decide(run, SAFE, Fail(Repair)), Unavailable);
    boot(&mut m, Review)
}
#[test]
fn twice() {
    for s in [
        Safety {
            released: Check::Unknown,
            ..SAFE
        },
        Safety {
            previous_ended: Check::No,
            ..SAFE
        },
    ] {
        for mut m in [lost(), pending().0] {
            let before = m.mem.original();
            let t = m.show(SAFE).unwrap();
            assert_eq!(m.confirm(t, Human, s, Wall(1), OkWrite), Reply::Interrupted);
            assert_eq!(m.state(), Unavailable);
            assert!(before == m.mem.original());
            m.restart();
            let run = m.run();
            m.decide(run, SAFE, OkWrite);
            assert!(m.show(s).is_none());
            assert_eq!(m.state(), Unavailable)
        }
    }
}
#[test]
fn erase_cuts() {
    for step in [Copy, VerifyCopy, Swap, EraseMark, Reread, NoOldCopy] {
        let (mut m, id, b) = two();
        close(&mut m);
        close(&mut m);
        boot(&mut m, Ready);
        let other = m.items().unwrap()[&b].clone();
        assert_eq!(erase(&mut m, id, Crash(step)), Reply::Interrupted);
        boot(&mut m, Ready);
        assert!(m.mem.temp.is_none());
        let items = m.items().unwrap();
        assert_eq!(
            items[&id].erased,
            matches!(step, EraseMark | Reread | NoOldCopy)
        );
        assert_eq!(other, items[&b]);
        assert_eq!(items[&id].result, Outcome::Unknown)
    }
}
#[test]
fn scrub() {
    let (mut m, id) = closed();
    let n = m.mem.mark.unwrap().1;
    assert_eq!(erase(&mut m, id, OkWrite), Reply::Erased);
    assert_eq!(m.mem.mark.unwrap().1, n + 1);
    assert!(!m.late(id, OkWrite));
    boot(&mut m, Ready);
    assert!(m.mem.temp.is_none() && m.mem.saved.is_empty());
    let b = m.mem.book.as_ref().unwrap();
    for l in &b.lines[1..] {
        assert_eq!(l.item, id);
        assert!(matches!(
            l.event,
            Event::Before(None)
                | Event::Result(Outcome::Unknown)
                | Event::Close(None)
                | Event::Erase
                | Event::Late
        ))
    }
    assert!(m.mem.aligned());
    assert_eq!(m.items().unwrap()[&id].result, Outcome::Unknown);
    assert!(m
        .begin(Human, true, d(), &proof(&[]))
        .is_some_and(|a| !a.requires_unknown_warning()))
}
#[test]
fn erase_denied() {
    let (mut m, id) = pending();
    let p = proof(&[id]);
    assert!(m.ask_erase(id, Human, &p).is_none());
    close(&mut m);
    assert!(m.ask_erase(id, Human, &p).is_none());
    boot(&mut m, Ready);
    let t = m.ask_erase(id, Human, &p).unwrap();
    m.begin(
        Human,
        true,
        Details {
            process: NEW,
            ..d()
        },
        &p,
    )
    .unwrap();
    assert_eq!(press(&mut m, t, OkWrite), Reply::Rejected);
    assert!(m.ask_erase(id, Human, &p).is_none());
    let mut m = lost();
    let t = m.show(SAFE).unwrap();
    press(&mut m, t, OkWrite);
    boot(&mut m, Ready);
    assert!(m
        .ask_erase(
            m.mem.saved.values().next().unwrap().0.as_ref().unwrap().id,
            Human,
            &p
        )
        .is_none())
}
#[test]
fn erase_uncertain() {
    for step in [Swap, EraseMark, Reread, NoOldCopy] {
        let (mut m, id) = closed();
        assert_eq!(erase(&mut m, id, Fail(step)), Reply::Interrupted);
        m.dismiss();
        assert_eq!(m.decide(m.run(), SAFE, OkWrite), Unavailable);
        assert!(m.items().is_none());
        boot(&mut m, Ready)
    }
    let (mut m, id) = closed();
    assert_eq!(erase(&mut m, id, Fail(Copy)), Reply::Unchanged);
    assert_eq!(m.state(), Ready);
    assert_eq!(erase(&mut m, id, Fault::Stop(Swap)), Reply::Erased);
    assert_eq!(m.state(), Stopped)
}
#[test]
fn order() {
    use Timing::*;
    for reason in [
        Cause::Sleep,
        Cause::Button,
        Cause::Menu,
        Cause::Esc,
        Cause::Permission,
        Cause::Unknown,
    ] {
        for timing in [
            BeforeRead,
            DuringRead,
            AfterDecision,
            AfterRecord,
            Unknown,
            NoStop,
        ] {
            for sleep in [Yes, Check::No, Check::Unknown] {
                let mut m = empty();
                let a = m
                    .begin(Human, true, Details { reason, ..d() }, &proof(&[]))
                    .unwrap();
                let id = m
                    .simulate(
                        a,
                        Human,
                        Evidence::Requested {
                            timing,
                            no_sleep: sleep,
                            exact: Yes,
                        },
                        OkWrite,
                    )
                    .unwrap();
                let known = sleep == Yes && matches!(timing, AfterDecision | AfterRecord | NoStop);
                boot(&mut m, if known { Ready } else { Review });
                assert_eq!(
                    m.items().unwrap()[&id].result,
                    if known {
                        Outcome::Known
                    } else {
                        Outcome::Unknown
                    }
                );
                assert_eq!(m.simulated_requests(), [id])
            }
        }
    }
}
#[test]
fn blocked() {
    for (e, f, r) in [
        (Evidence::BlockedBeforeCall, OkWrite, Outcome::NotSent),
        (Evidence::BlockedBeforeCall, Crash(Result), Outcome::Unknown),
        (
            Evidence::BlockedBeforeCall,
            Crash(ResultMark),
            Outcome::NotSent,
        ),
        (Evidence::CallUnknown, OkWrite, Outcome::Unknown),
        (exact(Timing::BeforeRead), OkWrite, Outcome::Unknown),
        (
            Evidence::Requested {
                timing: Timing::NoStop,
                no_sleep: Yes,
                exact: Check::No,
            },
            OkWrite,
            Outcome::Unknown,
        ),
    ] {
        let mut m = empty();
        let id = act(&mut m, e, f);
        boot(&mut m, if r == Outcome::Unknown { Review } else { Ready });
        assert_eq!(m.items().unwrap()[&id].result, r);
        assert_eq!(
            m.simulated_requests().len(),
            usize::from(matches!(e, Evidence::Requested { .. }))
        )
    }
}
#[test]
fn process_gate() {
    let (mut m, id) = closed();
    let mut p = proof(&[id]);
    let next = Details {
        process: NEW,
        ..d()
    };
    assert!(m.can_start(&next, &p));
    p.current = OLD;
    p.after = Read::Present(OLD);
    p.checks[0].read = Read::Present(OLD);
    assert!(!m.can_start(&d(), &p));
    assert!(m.ask_erase(id, Human, &p).is_none());
    p.current = NEW;
    p.after = Read::Present(NEW);
    p.checks[0].read = Read::Failed;
    assert!(!m.can_start(&next, &p));
    assert!(m.ask_erase(id, Human, &p).is_none());
    p.checks[0].read = Read::Absent;
    assert!(m.can_start(&next, &p));
    for x in [
        Process {
            started: None,
            ..NEW
        },
        Process { pid: None, ..NEW },
    ] {
        p.current = x;
        assert!(!m.can_start(&Details { process: x, ..d() }, &p));
        assert!(m.ask_erase(id, Human, &p).is_some())
    }
}
#[test]
fn reset_time() {
    let mut m = lost();
    let t = m.show(SAFE).unwrap();
    press(&mut m, t, OkWrite);
    boot(&mut m, Ready);
    for at in [None, Some(1), Some(765432), Some(765433)] {
        let mut p = proof(&[]);
        p.start = at.map_or(Tick::Failed, |x| Tick::Value(Elapsed(x)));
        assert_eq!(
            m.can_start(
                &Details {
                    process: p.current,
                    ..d()
                },
                &p
            ),
            at == Some(765433)
        )
    }
}
#[test]
fn incomplete_old_identity() {
    for process in [
        Process {
            pid: Some(0),
            ..OLD
        },
        Process {
            started: Some(Calendar::default()),
            ..OLD
        },
        Process { pid: None, ..OLD },
        Process {
            started: None,
            ..OLD
        },
    ] {
        let mut m = empty();
        let id = act(&mut m, exact(Timing::NoStop), OkWrite);
        let b = m.mem.book.as_mut().unwrap();
        let l = &mut b.lines[1];
        if let Event::Before(Some(v)) = &mut l.event {
            v.process = process
        }
        l.seal(b.id);
        boot(&mut m, Reset);
        assert!(m.items().is_none());
        assert!(m.show(SAFE).unwrap().item().is_none());
        let mut p = proof(&[id]);
        p.checks[0].previous = process;
        assert!(!m.can_start(
            &Details {
                process: NEW,
                ..d()
            },
            &p
        ));
        assert!(m.ask_erase(id, Human, &p).is_none())
    }
}
#[test]
fn every_old_process() {
    let (mut m, a, b) = two();
    close(&mut m);
    close(&mut m);
    boot(&mut m, Ready);
    let next = Details {
        process: NEW,
        kind: 44,
        ..d()
    };
    assert!(!m.can_start(&next, &proof(&[a])));
    assert!(m.can_start(&next, &proof(&[a, b])));
    let mut p = proof(&[a, b]);
    p.checks[0].read = Read::Present(OLD);
    assert!(!m.can_start(&next, &p));
    assert!(m.begin(Human, true, next, &p).is_none());
    assert_eq!(m.simulated_requests(), [a]);
}
#[test]
fn mixed_erase() {
    for closed_first in [true, false] {
        let (mut m, id) = pending();
        if closed_first {
            close(&mut m);
        }
        let run = m.run();
        m.mem.book.as_mut().unwrap().push(run, id, Event::Erase);
        m.mem.sync();
        boot(&mut m, Reset);
        assert!(m.items().is_none())
    }
}
#[test]
fn changed_snapshot() {
    let (mut machine, id) = pending();
    let shown = machine.show(SAFE).unwrap();
    let book = machine.mem.book.as_mut().unwrap();
    let line = &mut book.lines[1];
    if let Event::Before(Some(details)) = &mut line.event {
        details.kind += 1;
    }
    line.seal(book.id);
    assert_eq!(press(&mut machine, shown, OkWrite), Reply::Rejected);
    assert!(machine.items().unwrap()[&id].pending());
    for mut m in [lost(), pending().0] {
        let t = m.show(SAFE).unwrap();
        m.mem.damage(Damage::WrongBook);
        assert_eq!(press(&mut m, t, OkWrite), Reply::Rejected);
        assert_eq!(m.original_count(), 0)
    }
    let (mut m, _) = pending();
    m.damage(Damage::MissingBook);
    boot(&mut m, Reset);
    let t = m.show(SAFE).unwrap();
    m.mem.damage(Damage::Ahead);
    assert_eq!(press(&mut m, t, OkWrite), Reply::Rejected)
}
#[test]
fn redaction() {
    let (mut m, id) = closed();
    let p = proof(&[id]);
    let t = m.ask_erase(id, Human, &p).unwrap();
    let items = m.items();
    for out in [
        format!("{m:?}{p:?}{t:?}{items:?}{:?}{:?}{:?}", d(), OLD, m.mem.book),
        format!(
            "{m:#?}{p:#?}{t:#?}{items:#?}{:#?}{:#?}{:#?}",
            d(),
            OLD,
            m.mem.book
        ),
    ] {
        for marker in ["APP_SECRET", "543210", "654321", "765432", "943210"] {
            assert!(!out.contains(marker))
        }
    }
}
