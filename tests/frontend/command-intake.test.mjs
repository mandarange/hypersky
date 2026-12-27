import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { runInNewContext } from 'node:vm';

const script = readFileSync(new URL('../../apps/web/command.js', import.meta.url), 'utf8');
const SECRET = '비밀 문장 private-sentence';
const LIMIT = 16 * 1024;
const cmdEnter = { key: 'Enter', metaKey: true };

// The context has no network, storage, console, Date or timers: any use throws.
function setup({ text = SECRET, onChange = () => {}, send } = {}) {
  const create = runInNewContext(`${script}\ncreateCommandIntake`, { TextEncoder });
  const field = { value: text };
  const sent = [];
  const timers = new Map();
  const seen = [];
  let time = 1000;
  let timerId = 0;
  let reading = () => time;
  const clock = {
    now: () => reading(),
    setTimeout: (run, ms) => { timers.set(++timerId, { run, at: time + ms }); return timerId; },
    clearTimeout: id => timers.delete(id),
  };
  const intake = create({
    field,
    clock,
    session: 'page-a',
    send: send ?? (request => new Promise((resolve, reject) => sent.push({ ...request, resolve, reject }))),
    onChange: snapshot => { seen.push(snapshot); onChange(snapshot, intake); },
  });
  return {
    intake, field, sent, seen, timers,
    type(value) { field.value = value; intake.edited(); },
    // Replaces the clock reading; timers keep their own time.
    read(next = () => time) { reading = next; },
    // Moves the clock only, like a timer that the system delayed.
    skip(ms) { time += ms; },
    advance(ms) {
      time += ms;
      for (const [id, timer] of [...timers]) if (timer.at <= time) { timers.delete(id); timer.run(); }
    },
    is(state, reason = null) {
      const now = intake.snapshot();
      assert.deepEqual([now.state, now.reason], [state, reason]);
    },
  };
}
const settle = () => new Promise(resolve => setImmediate(resolve));
const accept = async request => { request.resolve({ id: request.id, accepted: true }); await settle(); };

test('one explicit submission is accepted once and clears the unchanged draft', async () => {
  const t = setup();
  t.is('draft');
  assert.equal(t.intake.submit().state, 'pending');
  assert.equal(t.sent.length, 1);
  assert.equal(t.sent[0].text, SECRET);
  assert.equal(t.field.value, SECRET);
  await accept(t.sent[0]);
  t.is('accepted');
  assert.equal(t.field.value, '');
  assert.equal(t.timers.size, 0);
  assert.deepEqual(t.seen.map(s => s.state), ['pending', 'accepted']);
});

test('the receiver can decline, and the draft stays', async () => {
  const t = setup();
  t.intake.submit();
  t.sent[0].resolve({ id: t.sent[0].id, accepted: false, reason: SECRET });
  await settle();
  t.is('rejected', 'refused');
  assert.equal(t.field.value, SECRET);
});

test('only Cmd+Enter submits; Enter and other combinations do not', () => {
  const t = setup();
  for (const event of [
    { key: 'Enter' }, { key: 'Enter', shiftKey: true }, { key: 'Enter', ctrlKey: true },
    { ...cmdEnter, shiftKey: true }, { ...cmdEnter, altKey: true }, { ...cmdEnter, ctrlKey: true },
    { key: 'a', metaKey: true },
  ]) assert.equal(t.intake.key(event), false);
  assert.equal(t.sent.length, 0);
  assert.equal(t.intake.key(cmdEnter), true);
  assert.equal(t.sent.length, 1);
});

test('composition blocks the button and the shortcut until it ends', () => {
  const t = setup();
  t.intake.compositionStart();
  t.intake.submit();
  t.intake.key(cmdEnter);
  t.is('draft');
  t.intake.compositionEnd();
  // WebKit can report the committing key after compositionend, with keyCode 229.
  t.intake.key({ ...cmdEnter, keyCode: 229 });
  t.intake.key({ ...cmdEnter, isComposing: true });
  assert.equal(t.sent.length, 0);
  t.intake.key(cmdEnter);
  assert.equal(t.sent.length, 1);
});

test('repeated presses while pending send one request', async () => {
  const t = setup();
  t.intake.submit();
  t.intake.submit();
  t.advance(1500);
  t.intake.submit();
  t.intake.key(cmdEnter);
  t.type('edited while pending');
  t.intake.submit();
  assert.equal(t.sent.length, 1);
  await accept(t.sent[0]);
  assert.equal(t.sent.length, 1);
});

test('a held shortcut never submits again', async () => {
  const t = setup();
  t.intake.key(cmdEnter);
  t.sent[0].reject(new Error());
  await settle();
  t.advance(600);
  assert.equal(t.intake.key({ ...cmdEnter, repeat: true }), true);
  assert.equal(t.sent.length, 1);
});

test('the second press of a double press does not resend after an instant outcome', async () => {
  const failed = setup();
  failed.intake.submit();
  failed.sent[0].reject(new Error());
  await settle();
  failed.advance(499);
  failed.intake.submit();
  assert.equal(failed.sent.length, 1);
  failed.is('unknown', 'failed');
  failed.advance(1000);
  failed.intake.submit(); // A separate, deliberate press.
  assert.equal(failed.sent.length, 2);

  for (const [ms, sent] of [[499, 1], [500, 2]]) {
    const refused = setup();
    refused.intake.submit();
    refused.sent[0].resolve({ id: refused.sent[0].id, accepted: false });
    await settle();
    refused.advance(ms);
    refused.intake.submit();
    assert.equal(refused.sent.length, sent, String(ms));
  }

  const accepted = setup();
  accepted.intake.submit();
  await accept(accepted.sent[0]);
  accepted.intake.submit();
  accepted.advance(5000);
  accepted.intake.submit();
  accepted.is('accepted'); // Not replaced by "empty".
  accepted.type('next');
  accepted.intake.submit();
  assert.equal(accepted.sent.length, 2);
});

// Every way to end as unknown, except a stop request, which blocks for good.
const unknowns = {
  timeout: t => t.advance(2000),
  disconnected: t => t.intake.disconnected(),
  failed: t => t.sent.at(-1).reject(new Error()),
  badReply: t => t.sent.at(-1).resolve({ id: t.sent.at(-1).id }),
};
async function unknown(reason, options) {
  const t = setup(options);
  t.intake.submit();
  unknowns[reason](t);
  await settle();
  t.is('unknown', reason);
  return t;
}
const presses = {
  button: t => t.intake.submit(),
  shortcut: t => t.intake.key(cmdEnter),
  mixed: (t, n) => (n % 2 ? t.intake.submit() : t.intake.key(cmdEnter)),
};

for (const [name, press] of Object.entries(presses)) {
  test(`pressing every 0.2 s (${name}) sends once until one second of rest`, () => {
    for (const edit of ['never', 'pending', 'unknown', 'always']) {
      const t = setup();
      for (let n = 0; n <= 50; n++) { // Ten seconds, past the 2 s deadline.
        if (edit === 'always' || (edit === 'pending' && n === 5) || (edit === 'unknown' && n === 12)) t.type(`edit ${n}`);
        press(t, n);
        t.advance(200);
      }
      assert.equal(t.sent.length, 1, edit);
      assert.equal(t.intake.snapshot().unresolved, 1);
      t.advance(800); // One second after the last press.
      press(t, 0);
      assert.equal(t.sent.length, 2, edit);
      assert.equal(t.sent[1].text, t.field.value);
      press(t, 1);
      assert.equal(t.sent.length, 2, edit);
    }
  });
}

test('after unknown, the rest is exactly one second from the result, for every reason', async () => {
  for (const reason of Object.keys(unknowns)) {
    for (const edit of [false, true]) {
      const early = await unknown(reason);
      if (edit) { early.type('edited'); early.is('draft'); }
      early.advance(999);
      early.intake.submit();
      assert.equal(early.sent.length, 1, reason);
      early.advance(999); // Measured from the ignored press.
      early.intake.submit();
      assert.equal(early.sent.length, 1, reason);
      early.advance(1000);
      early.intake.submit();
      assert.equal(early.sent.length, 2, reason);

      const exact = await unknown(reason);
      if (edit) exact.type('edited');
      exact.advance(1000);
      exact.intake.submit();
      assert.equal(exact.sent.length, 2, reason);
      assert.notEqual(exact.sent[0].id, exact.sent[1].id);
      await accept(exact.sent[1]);
      exact.is('accepted');
    }
  }
});

test('after unknown, held keys and presses during composition also restart the rest', async () => {
  for (const ignored of [
    t => t.intake.key({ ...cmdEnter, repeat: true }),
    t => t.intake.key({ ...cmdEnter, isComposing: true }),
    t => t.intake.key({ ...cmdEnter, keyCode: 229 }),
    t => { t.intake.compositionStart(); t.intake.submit(); t.intake.compositionEnd(); },
  ]) {
    const t = await unknown('timeout');
    t.advance(5000);
    ignored(t);
    t.advance(999);
    t.intake.submit();
    assert.equal(t.sent.length, 1);
    t.advance(1000);
    t.intake.submit();
    assert.equal(t.sent.length, 2);
  }
  const plain = await unknown('timeout');
  plain.advance(999);
  plain.intake.key({ key: 'Enter' }); // A line break is not a press.
  plain.advance(1);
  plain.intake.submit();
  assert.equal(plain.sent.length, 2);
});

test('a listener cannot resend at the moment of unknown', () => {
  const t = setup({ onChange: (now, intake) => { if (now.state === 'unknown') intake.submit(); } });
  t.intake.submit();
  t.advance(2000);
  assert.equal(t.sent.length, 1);
});

test('the rest ends with the next request, and does not affect accepted or rejected', async () => {
  const t = await unknown('timeout');
  for (let n = 0; n < 5; n++) t.intake.submit();
  assert.equal(t.timers.size, 1); // Ignored presses do not pile up timers.
  t.advance(1000);
  t.intake.submit();
  t.intake.submit(); // Ignored while pending; it must not start a rest again.
  await accept(t.sent[1]);
  t.type('next');
  t.intake.submit(); // At once, as before.
  assert.equal(t.sent.length, 3);
  t.sent[2].resolve({ id: t.sent[2].id, accepted: false });
  await settle();
  t.type('after refusal');
  t.intake.submit();
  assert.equal(t.sent.length, 4);

  const empty = await unknown('timeout');
  empty.type('');
  empty.intake.submit();
  empty.is('draft'); // Still resting: ignored, not declined.
  empty.advance(1000);
  empty.intake.submit();
  empty.is('rejected', 'empty');
  empty.type('filled');
  empty.intake.submit();
  assert.equal(empty.sent.length, 2);
});

test('after unknown, a stop request still declines every press', async () => {
  const t = await unknown('timeout');
  t.intake.stopRequested();
  t.intake.submit();
  t.is('rejected', 'stopRequested');
  t.advance(60_000);
  t.intake.submit();
  assert.equal(t.sent.length, 1);
  assert.equal(t.timers.size, 0);
});

test('after unknown, a broken clock does not send early and does not block for good', async () => {
  // Backwards, frozen at or near the first request, or not a usable number.
  for (const value of [0, -1, 1000, 1100, NaN, Infinity, -Infinity]) {
    const brief = await unknown('timeout'); // Wrong for one press, then correct.
    brief.read(() => value);
    brief.intake.submit();
    brief.read();
    brief.advance(999);
    brief.intake.submit();
    assert.equal(brief.sent.length, 1, String(value));
    brief.advance(1000);
    brief.intake.submit();
    assert.equal(brief.sent.length, 2, String(value));

    const lasting = await unknown('timeout'); // Wrong from now on.
    lasting.read(() => value);
    for (let n = 0; n < 20; n++) { lasting.intake.submit(); lasting.advance(200); }
    assert.equal(lasting.sent.length, 1, String(value));
    lasting.advance(800);
    lasting.intake.submit();
    assert.equal(lasting.sent.length, 2, String(value));
  }
  const late = await unknown('timeout'); // The clock jumps ahead of the timer.
  late.skip(60_000);
  late.intake.submit();
  assert.equal(late.sent.length, 1);
  late.advance(1000);
  late.intake.submit();
  assert.equal(late.sent.length, 2);
});

// The page shows `blocked` as it is and never measures the time itself.
const shown = t => t.seen.map(s => [s.state, s.blocked]);

test('the rest is announced with unknown, at the first ignored press, and when it ends', async () => {
  for (const reason of Object.keys(unknowns)) {
    const t = await unknown(reason);
    for (let n = 0; n < 5; n++) { t.advance(200); presses.mixed(t, n); }
    t.advance(999);
    assert.deepEqual(shown(t), [['pending', null], ['unknown', 'resting'], ['unknown', 'restingPressed']], reason);
    t.advance(1);
    assert.deepEqual(shown(t).slice(3), [['unknown', null]], reason);
    t.advance(60_000);
    assert.equal(t.seen.length, 4, reason);
    assert.deepEqual(t.intake.snapshot(), t.seen.at(-1));
  }
  const quiet = await unknown('timeout'); // Nobody pressed.
  quiet.advance(1000);
  assert.deepEqual(shown(quiet), [['pending', null], ['unknown', 'resting'], ['unknown', null]]);
});

test('a press after unknown is sent exactly when nothing is shown as blocked', () => {
  for (const gap of [100, 200, 999, 1000, 1001]) {
    const t = setup();
    t.intake.submit();
    t.advance(2000);
    for (let n = 0; n < 12; n++) {
      const { state, blocked } = t.intake.snapshot();
      const before = t.sent.length;
      const result = t.intake.submit();
      assert.equal(t.sent.length - before, state !== 'pending' && blocked === null ? 1 : 0, `${gap} ${n}`);
      assert.deepEqual(result, t.intake.snapshot());
      t.advance(gap);
    }
  }
});

test('an edit keeps the rest, and its end is announced on the draft', async () => {
  const t = await unknown('timeout');
  t.type('edited');
  t.intake.submit();
  t.type('edited again');
  t.advance(1000);
  assert.deepEqual(shown(t).slice(1), [
    ['unknown', 'resting'], ['draft', 'resting'], ['draft', 'restingPressed'], ['draft', null],
  ]);
});

test('an ignored press after the rest announces the new rest', async () => {
  const t = await unknown('timeout');
  t.advance(5000);
  t.intake.key({ ...cmdEnter, repeat: true });
  assert.equal(t.intake.snapshot().blocked, 'restingPressed');
  t.advance(1000);
  assert.deepEqual(shown(t).slice(2), [['unknown', null], ['unknown', 'restingPressed'], ['unknown', null]]);
});

test('nothing is blocked before, during and after a known outcome', async () => {
  for (const accepted of [true, false]) {
    const t = setup();
    t.intake.submit();
    t.intake.submit(); // Ignored while pending, without a notice.
    t.sent[0].resolve({ id: t.sent[0].id, accepted });
    await settle();
    t.advance(60_000);
    assert.deepEqual(shown(t), [['pending', null], [accepted ? 'accepted' : 'rejected', null]]);
  }
  const t = setup();
  t.intake.key({ ...cmdEnter, repeat: true });
  assert.equal(t.seen.length, 0);
});

test('after a stop request nothing ever looks open again', async () => {
  const cases = {
    idle: [async () => setup(), ['draft', 'stopRequested']],
    pending: [async () => { const t = setup(); t.intake.submit(); return t; }, ['unknown', 'stopRequested']],
    resting: [() => unknown('timeout'), ['unknown', 'stopRequested']],
    pressed: [async () => { const t = await unknown('timeout'); t.intake.submit(); return t; }, ['unknown', 'stopRequested']],
    rested: [async () => { const t = await unknown('timeout'); t.advance(1000); return t; }, ['unknown', 'stopRequested']],
  };
  for (const [name, [make, expected]] of Object.entries(cases)) {
    const t = await make();
    const before = t.seen.length;
    t.intake.stopRequested();
    assert.equal(t.timers.size, 0, name);
    t.intake.stopRequested(); // Not announced twice.
    t.advance(60_000);
    assert.deepEqual(shown(t).slice(before), [expected], name);
    const sent = t.sent.length;
    t.intake.key({ ...cmdEnter, repeat: true });
    t.intake.submit();
    t.type('new text');
    t.intake.submit();
    t.advance(60_000);
    assert.equal(t.sent.length, sent, name);
    assert.ok(t.seen.slice(before).every(s => s.blocked === 'stopRequested'), name);
    assert.equal(t.intake.snapshot().blocked, 'stopRequested', name);
  }
});

test('every request has a new id', async () => {
  const t = setup();
  for (let n = 0; n < 3; n++) {
    t.type(`command ${n}`);
    t.intake.submit();
    await accept(t.sent[n]);
  }
  assert.equal(new Set(t.sent.map(r => r.id)).size, 3);
  assert.ok(t.sent.every(r => r.id.startsWith('page-a')));
  const create = runInNewContext(`${script}\ncreateCommandIntake`, { TextEncoder });
  for (const session of [undefined, '']) assert.throws(() => create({ session }), /session/);
});

test('the deadline ends as unknown, without a resend, and late replies are dropped', async () => {
  const t = setup();
  t.intake.submit();
  t.advance(1999);
  t.is('pending');
  t.advance(1);
  t.is('unknown', 'timeout');
  await accept(t.sent[0]);
  t.is('unknown', 'timeout');
  t.advance(60_000);
  assert.equal(t.sent.length, 1);
  assert.equal(t.field.value, SECRET);
  assert.equal(t.intake.snapshot().unresolved, 1);
});

test('a reply after the deadline is late even when the timer has not run', async () => {
  for (const [ms, state] of [[1999, 'accepted'], [2000, 'unknown'], [-1, 'unknown'], [NaN, 'unknown']]) {
    const t = setup();
    t.intake.submit();
    t.skip(ms);
    await accept(t.sent[0]);
    assert.equal(t.intake.snapshot().state, state, String(ms));
  }
});

test('disconnection and errors end as unknown without a resend', async () => {
  const cut = setup();
  cut.intake.disconnected();
  cut.is('draft');
  cut.intake.submit();
  cut.intake.disconnected();
  cut.is('unknown', 'disconnected');
  await accept(cut.sent[0]);
  cut.is('unknown', 'disconnected');

  let calls = 0;
  const thrown = setup({ send: ({ text }) => { calls++; throw new Error(text); } });
  thrown.intake.submit();
  thrown.is('unknown', 'failed');

  const rejected = setup({ send: async ({ text }) => { calls++; throw new Error(text); } });
  rejected.intake.submit();
  await settle();
  rejected.is('unknown', 'failed');
  for (const t of [cut, thrown, rejected]) {
    t.advance(60_000);
    assert.equal(t.field.value, SECRET);
    assert.equal(t.timers.size, 0);
  }
  assert.equal(calls, 2);
  assert.equal(cut.sent.length, 1);
});

test('replies with another id are dropped and cannot decide the request', async () => {
  for (const reply of [undefined, null, 'ok', {}, { accepted: true }, { id: 'page-a-99', accepted: true }]) {
    const t = setup();
    t.intake.submit();
    t.sent[0].resolve(reply);
    await settle();
    t.is('pending');
    t.advance(2000);
    t.is('unknown', 'timeout');
  }
});

test('a finished request cannot decide a newer one', async () => {
  for (const owner of [0, 1]) { // The old reply carries its own id, then the newer one.
    for (const accepted of [true, false]) {
      const t = setup();
      t.intake.submit();
      t.advance(2000);
      t.advance(1000);
      t.intake.submit();
      t.sent[0].resolve({ id: t.sent[owner].id, accepted });
      await settle();
      t.is('pending');
      await accept(t.sent[1]);
      t.is('accepted');
      assert.equal(t.intake.snapshot().unresolved, 1); // The first outcome is still unknown.
    }
  }
  const t = setup();
  t.intake.submit();
  t.advance(2000);
  t.advance(1000);
  t.intake.submit();
  t.sent[0].reject(new Error());
  await settle();
  t.is('pending');
});

test('an unreadable reply to the right request is unknown', async () => {
  for (const extra of [{}, { accepted: 'true' }, { accepted: 1 }, { get accepted() { throw new Error(SECRET); } }]) {
    const t = setup();
    t.intake.submit();
    t.sent[0].resolve(Object.defineProperties({ id: t.sent[0].id }, Object.getOwnPropertyDescriptors(extra)));
    await settle();
    assert.equal(t.intake.snapshot().state, 'unknown');
    assert.equal(t.field.value, SECRET);
  }
});

test('edits made after submission survive acceptance', async () => {
  const edited = setup();
  edited.intake.submit();
  edited.type(SECRET + ' more');
  edited.is('pending');
  await accept(edited.sent[0]);
  edited.is('accepted');
  assert.equal(edited.field.value, SECRET + ' more');
  assert.equal(edited.sent[0].text, SECRET);

  const restored = setup(); // Edited, then typed back.
  restored.intake.submit();
  restored.type('x');
  restored.type(SECRET);
  await accept(restored.sent[0]);
  assert.equal(restored.field.value, SECRET);

  const missed = setup(); // The page did not report the edit.
  missed.intake.submit();
  missed.field.value = 'newer';
  await accept(missed.sent[0]);
  assert.equal(missed.field.value, 'newer');

  const composing = setup(); // The next syllable has just started.
  composing.intake.submit();
  composing.intake.compositionStart();
  await accept(composing.sent[0]);
  assert.equal(composing.field.value, SECRET);
});

test('editing starts a new draft but keeps the count of unknown outcomes', () => {
  const t = setup();
  t.intake.submit();
  t.advance(2000);
  t.type('next');
  t.is('draft');
  assert.equal(t.intake.snapshot().unresolved, 1);
});

test('a language switch does not change the state, id or draft', async () => {
  const t = setup();
  t.intake.submit();
  const before = t.intake.snapshot();
  t.intake.edited(); // i18n.js reruns its input handler on every switch.
  assert.deepEqual(t.intake.snapshot(), before);
  assert.equal(t.field.value, SECRET);
  await accept(t.sent[0]);
  assert.equal(t.field.value, '');
  t.intake.edited();
  t.is('accepted');
  assert.doesNotMatch(script, /[가-힣]|\blang\b|translate|i18n/);
});

test('a stop request blocks new submissions', () => {
  const t = setup();
  t.intake.stopRequested();
  t.intake.submit();
  t.intake.key(cmdEnter);
  t.type('another');
  t.intake.submit();
  t.is('rejected', 'stopRequested');
  assert.equal(t.sent.length, 0);
  assert.equal(t.field.value, 'another');
});

test('a stop request while pending ends as unknown and drops the reply', async () => {
  const t = setup();
  t.intake.submit();
  t.intake.stopRequested();
  t.is('unknown', 'stopRequested');
  assert.equal(t.timers.size, 0);
  await accept(t.sent[0]);
  t.is('unknown', 'stopRequested');
  t.intake.submit();
  assert.equal(t.sent.length, 1);
  assert.equal(t.field.value, SECRET);
  assert.equal(t.intake.snapshot().unresolved, 1);
});

test('a stop request made while pending is announced prevents the send', () => {
  const t = setup({ onChange: (now, intake) => { if (now.state === 'pending') intake.stopRequested(); } });
  t.intake.submit();
  assert.equal(t.sent.length, 0);
  t.is('unknown', 'stopRequested');
});

test('empty drafts are declined before sending', () => {
  for (const text of ['', ' ', '\n\t ', '\u3000']) {
    const t = setup({ text });
    t.intake.submit();
    t.is('rejected', 'empty');
    assert.equal(t.sent.length, 0);
    assert.equal(t.field.value, text);
    t.type('now filled');
    t.is('draft');
  }
});

test('the limit counts UTF-8 bytes: below, exact, over', () => {
  const hangul = '가'.repeat(5461); // 16383 bytes
  for (const [text, sent] of [
    ['a'.repeat(LIMIT - 1), 1], ['a'.repeat(LIMIT), 1], ['a'.repeat(LIMIT + 1), 0],
    [hangul, 1], [hangul + 'a', 1], [hangul + 'aa', 0], [hangul + '가', 0],
  ]) {
    const t = setup({ text });
    t.intake.submit();
    assert.equal(t.sent.length, sent);
    assert.equal(t.field.value, text);
    if (sent) assert.equal(t.sent[0].text, text);
    else t.is('rejected', 'tooLong');
  }
});

test('snapshots hold only state, reason, id and a count, never the sentence', async () => {
  const results = [];
  for (const finish of [
    r => r.resolve({ id: r.id, accepted: true, text: SECRET }),
    r => r.resolve({ id: r.id, accepted: false, reason: SECRET }),
    r => r.resolve({ id: SECRET, accepted: true }),
    r => r.reject(new Error(SECRET)),
  ]) {
    const t = setup();
    results.push(t.intake.submit());
    finish(t.sent[0]);
    await settle();
    t.advance(2000);
    results.push(t.intake.submit(), ...t.seen);
  }
  for (const result of results) {
    assert.deepEqual(Object.keys(result), ['state', 'reason', 'requestId', 'unresolved', 'blocked']);
    assert.ok(Object.isFrozen(result));
    assert.ok(!JSON.stringify(result).includes(SECRET));
  }
});

test('the module names no network, storage, log, address or screen source', () => {
  assert.doesNotMatch(script, /fetch|XMLHttpRequest|WebSocket|EventSource|sendBeacon|Storage|indexedDB|cookie|caches|console|location|history|navigator|document|window|globalThis|getSelection|__TAURI|import\b|eval|Function\(/);
});
