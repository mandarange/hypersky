use hypersky_mock::{Action::*, Event::*, Priority::*, *};
fn sample(action: Action) -> Preview {
    Preview {
        action,
        target: 7,
        scope: 10,
        content_revision: 1,
    }
}
fn configured(v: Preview) -> Supervisor {
    Supervisor::with_policy(Policy {
        allow: vec![v],
        ..Default::default()
    })
}
fn begin(s: &mut Supervisor, v: Preview) -> Job {
    let id = s.submit(P1, v).unwrap();
    let j = s.start().unwrap();
    assert_eq!(j.id, id);
    j
}
#[test]
fn only_exact_b() {
    for a in [Save, Settings, Link] {
        let v = sample(a);
        let mut s = configured(v);
        let j = begin(&mut s, v);
        assert!(!s.approve(j));
        s.advance(29);
        assert!(s.commit(j.id, Some(v), true));
        assert!(!s.commit(j.id, Some(v), true));
        assert_eq!(s.inputs(), &[j.id]);
        assert_eq!(
            s.audit(),
            &[
                (1, Queued),
                (1, Started),
                (1, PolicyAllowed),
                (1, Done),
                (1, Cleaned)
            ]
        );
        for mut s in [
            Supervisor::default(),
            configured(Preview { target: 8, ..v }),
            configured(Preview { scope: 11, ..v }),
            configured(Preview {
                content_revision: 2,
                ..v
            }),
            configured(Preview {
                action: if a == Save { Link } else { Save },
                ..v
            }),
        ] {
            let j = begin(&mut s, v);
            assert!(!s.commit(j.id, Some(v), true));
            assert!(s.audit().contains(&(j.id, Waiting)));
            assert!(s.inputs().is_empty());
            assert!(s.approve(j));
            assert!(s.commit(j.id, Some(v), true));
        }
    }
}
#[test]
fn forbid_wins() {
    for a in [
        Save, Settings, Link, Send, Publish, Delete, Pay, Install, Permission,
    ] {
        let v = sample(a);
        let mut s = Supervisor::with_policy(Policy {
            allow: vec![v],
            forbid: vec![v],
        });
        for r in [1, 2] {
            let w = Preview {
                content_revision: r,
                ..v
            };
            let j = begin(&mut s, w);
            assert!(s.audit().contains(&(j.id, Blocked)));
            assert!(!s.approve(j));
            assert!(!s.commit(j.id, Some(w), true));
            assert!(s.inputs().is_empty());
        }
    }
}
#[test]
fn c_requires_each_consent() {
    for a in [Send, Publish, Delete, Pay, Install, Permission] {
        let v = sample(a);
        let mut s = configured(v);
        let db = Journal::default();
        s = s.with_journal(&db);
        let mut old = None;
        for separate in 1..=2 {
            s.submit_intent(P1, v, db.distinct_user_request(separate, v))
                .unwrap();
            let j = s.start().unwrap();
            if let Some(prev) = old {
                assert!(!s.approve(prev));
            }
            assert!(!s.commit(j.id, Some(v), true));
            assert!(s.approve(j));
            assert!(!s.approve(j));
            assert!(s.commit(j.id, Some(v), true));
            assert!(!s.commit(j.id, Some(v), true));
            old = Some(j);
        }
        assert_eq!(s.inputs(), &[1, 2]);
    }
}
#[test]
fn auto_never_bypasses_final_checks() {
    for a in [Save, Settings, Link] {
        let v = sample(a);
        for k in 0..12 {
            let mut s = configured(v);
            let j = begin(&mut s, v);
            let mut observed = Some(v);
            match k {
                0 => assert!(s.cancel(j.id)),
                1 => s.advance(30),
                2 => s.stop(),
                3 => observed = None,
                4 => observed.as_mut().unwrap().target += 1,
                5 => observed.as_mut().unwrap().scope += 1,
                6 => observed.as_mut().unwrap().action = Send,
                7 => observed.as_mut().unwrap().content_revision += 1,
                8 => assert!(s.deny(j)),
                9 => {
                    s.submit(P0, sample(Read)).unwrap();
                }
                10 => s.advance(31),
                _ => (),
            };
            assert!(!s.commit(j.id, observed, k != 11));
            assert!(!s.commit(j.id, Some(v), true));
            assert!(s.inputs().is_empty());
        }
    }
}
