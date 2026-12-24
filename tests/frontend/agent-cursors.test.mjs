import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { runInNewContext } from 'node:vm';

// AGENT_CURSORS_DIR points the same tests at a changed copy.
const root = process.env.AGENT_CURSORS_DIR ? new URL(`file://${process.env.AGENT_CURSORS_DIR}/`) : new URL('../../apps/web/', import.meta.url);
const read = name => readFileSync(new URL(name, root), 'utf8');
const script = read('agent-cursors.js');
const css = read('agent-cursors.css');
// The context has no page, network, storage, console, Date or timers: any use throws.
const load = () => runInNewContext(`${script}\n({ createAgentCursors, createAgentCursorView, AGENT_CURSORS })`, {});
const { AGENT_CURSORS: VALUES } = load();
const FRAME = 16;
const TAG = { width: 176, height: 44 };
const TAGS = { small: VALUES.tag, ...VALUES.largerTag };
const at = (x, y) => ({ x, y });
const distance = (a, b) => Math.hypot(a.x - b.x, a.y - b.y);
const plain = value => JSON.parse(JSON.stringify(value));

function setup({ width = 1280, height = 820, areas = [], reduced = false, text = 16, view, ...options } = {}) {
  const frames = new Map();
  const timers = new Map();
  let time = 1000;
  let next = 0;
  const t = {
    frames, timers, areas, reduced, bounds: { width, height }, text, scenes: [],
    now: () => time,
    pass(ms) {
      time += ms;
      for (const [id, timer] of [...timers]) if (timer.at <= time) { timers.delete(id); timer.run(); }
    },
    // One screen refresh after `ms`.
    frame(ms = FRAME) {
      t.pass(ms);
      const due = [...frames];
      frames.clear();
      for (const [, run] of due) run();
    },
    settle() { for (let n = 0; n < 200 && frames.size; n++) t.frame(); assert.equal(frames.size, 0); },
    items: () => t.scenes.at(-1)?.items ?? [],
    get: id => t.items().find(item => item.id === id),
    shown: () => t.items().filter(item => item.shown),
    look: (id, x, y) => t.cursors.update({ id, state: 'looking', target: at(x, y) }),
    set: (id, state, target) => t.cursors.update({ id, state, target }),
    // What was drawn after every frame until the move ends.
    track(id, ms = FRAME) {
      const path = [t.get(id)];
      for (let n = 0; n < 700 && frames.size; n++) { t.frame(ms); path.push(t.get(id)); }
      return path;
    },
  };
  t.view = {
    bounds: () => (view ? view.bounds() : t.bounds),
    avoid: () => (view ? view.avoid() : t.areas),
    textSize: () => (view ? view.textSize() : t.text),
    draw(scene) { t.scenes.push(plain(scene)); view?.draw(scene); },
  };
  t.clock = {
    now: () => t.now(),
    setTimeout: (run, ms) => { timers.set(++next, { run, at: time + ms }); return next; },
    clearTimeout: id => timers.delete(id),
  };
  t.cursors = load().createAgentCursors({
    view: t.view, clock: t.clock,
    requestFrame: run => { frames.set(++next, run); return next; },
    cancelFrame: id => frames.delete(id),
    reducedMotion: () => t.reduced,
    ...options,
  });
  return t;
}

const places = t => t.items().map(({ x, y }) => [x, y]);
const near = (a, b, gap = 0) => a.x < b.x + b.width + gap && b.x < a.x + a.width + gap && a.y < b.y + b.height + gap && b.y < a.y + a.height + gap;
const tagOf = ({ tag, size = 'small' }) => ({ ...tag, width: TAGS[size].width, height: TAGS[size].height });
const bodyOf = item => ({ x: item.x - 16, y: item.y - 16, width: 32, height: 32 });

// In every frame nothing covers a protected area or leaves the window. At rest nothing covers a name tag either.
function check(t, note = '') {
  const shown = t.shown();
  for (const [n, item] of shown.entries()) {
    const tag = tagOf(item);
    assert.ok(tag.x >= 0 && tag.y >= 0 && tag.x + tag.width <= t.bounds.width && tag.y + tag.height <= t.bounds.height, `${note}: a tag is outside`);
    for (const area of t.areas) assert.ok(!near(tag, area) && !near(bodyOf(item), area), `${note}: covers a protected area`);
    if (item.moving) continue;
    if (!t.frames.size) for (const area of t.areas) assert.ok(!near(tag, area, 8), `${note}: too near a protected area`);
    if (t.frames.size) continue;
    for (const other of shown) assert.ok(!near(tag, bodyOf(other), 2), `${note}: a tag covers a cursor`);
    for (const other of shown.slice(n + 1)) assert.ok(!near(tag, tagOf(other), 4), `${note}: tags overlap`);
  }
}

// ---- Movement

test('the first place appears without a move, and later changes are one continuous move', () => {
  const t = setup();
  t.look('a', 100, 100);
  assert.equal(t.frames.size, 0);
  assert.deepEqual([t.get('a').x, t.get('a').y, t.get('a').moving, t.get('a').shown], [100, 100, false, true]);
  t.look('a', 900, 600);
  assert.deepEqual([t.get('a').x, t.get('a').y, t.get('a').moving], [100, 100, true]); // Nothing jumps in the call.
  const path = t.track('a');
  assert.ok(path.length > 20);
  for (let n = 1; n < path.length; n++) {
    assert.ok(distance(path[n], path[n - 1]) < 65, `step ${n}`);
    assert.ok(distance(path[n].tag, path[n - 1].tag) < 65, `tag step ${n}`);
  }
  assert.deepEqual([path.at(-1).x, path.at(-1).y, path.at(-1).moving], [900, 600, false]);
});

test('a move starts and ends slowly, goes straight and never passes the target', () => {
  const t = setup();
  t.look('a', 50, 50);
  t.look('a', 950, 350);
  const path = t.track('a');
  const steps = path.slice(1).map((p, n) => p.x - path[n].x);
  const fastest = Math.max(...steps);
  assert.ok(steps.every(step => step >= 0));
  assert.ok(path.every(p => p.x <= 950 && Math.abs((p.y - 50) * 3 - (p.x - 50)) < 1e-6));
  assert.ok(steps[0] < fastest / 10 && steps.at(-1) < fastest / 10);
  const middle = steps.indexOf(fastest) / steps.length;
  assert.ok(middle > 0.3 && middle < 0.7);
});

test('the duration follows the distance, from 180 to 600 ms', () => {
  const duration = length => {
    const t = setup({ width: 5000 });
    t.look('a', 0, 100);
    t.look('a', length, 100);
    let ms = 0;
    while (t.get('a').moving) { t.frame(1); ms++; }
    return ms;
  };
  for (const [length, ms] of [[1, 180], [20, 183], [100, 260], [300, 363], [600, 463], [900, 540], [1175, 600], [5000, 600]]) {
    assert.ok(Math.abs(duration(length) - ms) <= 1, `${length}: ${duration(length)}`);
  }
});

test('positions depend on time, not on the number of frames', () => {
  const x = (...frames) => {
    const t = setup();
    t.look('a', 0, 0);
    t.look('a', 800, 400);
    for (const ms of frames) t.frame(ms);
    return t.get('a').x;
  };
  const expected = x(200);
  assert.ok(expected > 0 && expected < 800);
  assert.ok(Math.abs(x(...Array(200).fill(1)) - expected) < 1e-6);
  assert.ok(Math.abs(x(7, 93, 100) - expected) < 1e-6);
  assert.equal(x(100_000), 800);
});

test('a new target during a move goes on from the visible place, straight and without passing it', () => {
  for (const target of [at(950, 350), at(700, 350), at(50, 350), at(500, 20), at(500, 690), at(520, 360), at(851, 350)]) {
    for (const ms of [16, 100, 200, 300, 400]) {
      const t = setup();
      t.look('a', 50, 350);
      t.look('a', 850, 350);
      t.frame(ms);
      const from = t.get('a');
      t.pass(9); // The new target arrives between two frames.
      t.look('a', target.x, target.y);
      assert.deepEqual([t.get('a').x, t.get('a').y, t.get('a').tag], [from.x, from.y, from.tag]);
      const length = distance(from, target);
      const path = t.track('a', 4);
      let before = 0;
      for (let n = 1; n < path.length; n++) {
        const p = path[n];
        const along = ((p.x - from.x) * (target.x - from.x) + (p.y - from.y) * (target.y - from.y)) / length;
        const aside = Math.abs((p.x - from.x) * (target.y - from.y) - (p.y - from.y) * (target.x - from.x)) / length;
        assert.ok(distance(p, path[n - 1]) < 17, `jump ${target.x},${target.y} ${ms} ${n}`);
        assert.ok(along <= length + 1e-6 && along >= before - 1e-6 && aside < 1e-6, `detour ${target.x},${target.y} ${ms} ${n}`);
        assert.ok(!p.moving || distance(p, target) > 0, `arrives at speed and waits ${target.x},${target.y} ${ms} ${n}`);
        before = along;
      }
      assert.deepEqual([path.at(-1).x, path.at(-1).y], [target.x, target.y]);
    }
  }
});

test('a new target ahead keeps the speed, and going back before the first frame leaves no move', () => {
  const t = setup({ width: 3000 });
  t.look('a', 0, 100);
  t.look('a', 900, 100);
  let last = 0;
  let speed = 0;
  for (let n = 0; n < 240; n++) { t.frame(1); speed = t.get('a').x - last; last = t.get('a').x; }
  t.look('a', 1800, 100);
  t.frame(1);
  const after = t.get('a').x - last;
  assert.ok(Math.abs(after - speed) < speed * 0.1, `${speed} ${after}`);

  const back = setup();
  back.look('a', 500, 300);
  const { tag } = back.get('a');
  back.look('a', 900, 300);
  back.look('a', 500, 300);
  back.frame(50);
  back.settle();
  assert.deepEqual([back.get('a').x, back.get('a').y, back.get('a').tag], [500, 300, tag]);
});

test('the same target again does not restart the move', () => {
  const t = setup();
  t.look('a', 0, 0);
  t.look('a', 800, 0);
  let ms = 0;
  while (t.get('a').moving) { t.look('a', 800, 0); t.frame(10); ms += 10; }
  assert.ok(ms <= 600);
  t.look('a', 800, 0);
  assert.equal(t.frames.size, 0);
});

test('a bad or outside position moves nothing', () => {
  const bad = [{}, at(NaN, 1), at(1, Infinity), at('5', 5), at(-1, 5), at(5, -0.1), at(1281, 5), at(5, 821), [5, 5], 'x', 5];
  const t = setup();
  for (const target of [...bad, null, undefined]) t.set('new', 'looking', target);
  assert.equal(t.shown().length, 0);
  assert.equal(t.get('new').present, false);
  t.look('a', 100, 100);
  for (const target of bad) {
    t.set('a', 'waitingApproval', target); // The state is still true.
    assert.deepEqual([t.get('a').x, t.get('a').y, t.get('a').state, t.frames.size], [100, 100, 'waitingApproval', 0]);
    t.set('a', 'acting', target); // But input at another place is not shown at this one.
    assert.equal(t.get('a').state, 'waitingApproval');
  }
  t.look('a', 1280, 820); // The edge itself is inside.
  assert.equal(t.get('a').moving, true);
});

test('unknown states, names and shapes change nothing', () => {
  const t = setup();
  t.look('a', 100, 100);
  const before = t.scenes.length;
  const hostile = { id: 'a', get state() { throw new Error('no'); } };
  for (const job of [undefined, null, 5, {}, { id: 'a' }, { id: 'a', state: 'done' }, { id: 'a', state: '승인됨' }, { id: 'a', state: 'stopRequested' },
    { id: 'a', state: 'userTookOver' }, { id: 'a', state: 'constructor' }, { id: 'a', state: '__proto__' }, { id: 'a', state: ['looking'] }, hostile]) {
    assert.doesNotThrow(() => t.cursors.update(job));
  }
  for (const id of ['', 1.5, NaN, null, {}, ['a']]) t.look(id, 5, 5);
  for (const state of ['finished', 'failed']) t.set('never-seen', state, at(5, 5));
  assert.equal(t.scenes.length, before);
  t.look('__proto__', 300, 300);
  t.look(7, 500, 500);
  assert.equal(t.shown().length, 3);
  assert.equal(t.get('a').state, 'looking');
});

test('a clock that goes back, freezes or is not a number moves nothing', () => {
  for (const value of [0, -5000, NaN, Infinity, -Infinity, undefined, 'x']) {
    const t = setup();
    const { now } = t;
    t.look('a', 0, 100);
    t.look('a', 800, 100);
    for (let n = 0; n < 10; n++) t.frame();
    const before = t.get('a').x;
    t.now = () => value;
    for (let n = 0; n < 5; n++) t.frame();
    assert.equal(t.get('a').x, before, String(value));
    t.now = now;
    const path = t.track('a');
    assert.ok(path.every((p, n) => !n || p.x >= path[n - 1].x));
    assert.equal(path.at(-1).x, 800);
  }
});

// ---- Reduced motion

test('with reduced motion the place changes only while the cursor is invisible', () => {
  const t = setup({ reduced: true });
  t.look('a', 100, 100);
  t.look('a', 900, 600);
  let previous = t.get('a');
  let hidden = false;
  let ms = 0;
  while (t.get('a').moving) {
    t.frame(5); ms += 5;
    const now = t.get('a');
    assert.ok((now.x === 100 && now.y === 100) || (now.x === 900 && now.y === 600));
    if (now.x !== previous.x) { hidden = true; assert.ok(now.opacity < 0.1 && previous.opacity < 0.1); }
    previous = now;
  }
  assert.ok(hidden);
  assert.equal(ms, 160);
  assert.equal(previous.opacity, 1);
});

test('with reduced motion a new target, a stop or a user in the middle does not blink or hide the cursor', () => {
  for (const ms of [30, 60, 90]) {
    for (const end of ['stopRequested', 'userTookOver']) {
      const t = setup({ reduced: true });
      t.look('a', 100, 100);
      t.look('a', 900, 600);
      t.frame(ms);
      const before = t.get('a');
      t.look('a', 500, 300);
      t.frame(1);
      const after = t.get('a');
      assert.deepEqual([after.x, after.y], [before.x, before.y]);
      assert.ok(Math.abs(after.opacity - before.opacity) < 0.05);
      t.frame(20);
      const { x, y } = t.get('a');
      t.cursors[end]();
      assert.deepEqual([t.get('a').x, t.get('a').y, t.get('a').opacity], [x, y, 1]);
    }
  }
});

// ---- Colour and alias

test('a task keeps its colour and alias; visible ones never repeat; there are never more than six', () => {
  let seed = 7;
  const random = n => { seed = (seed * 48271) % 2147483647; return seed % n; };
  const t = setup({ areas: [{ x: 500, y: 300, width: 200, height: 120 }] });
  const known = new Map();
  let most = 0;
  for (let n = 0; n < 3000; n++) {
    const state = ['looking', 'looking', 'waitingApproval', 'acting', 'unknown', 'finished', 'failed'][random(7)];
    t.set(`job-${random(9)}`, state, random(2) ? at(random(1280), random(820)) : undefined);
    if (random(4) === 0) t.cursors.refresh(); // A language switch or a new window size.
    if (random(9) === 0) { t.cursors.userTookOver(); if (random(2)) t.frame(random(300)); t.cursors.resume(); }
    t.frame(random(300));
    check(t, `round ${n}`);
    const paired = t.items().filter(item => item.pair !== null);
    const present = t.items().filter(item => item.present);
    most = Math.max(most, present.length);
    assert.ok(present.length <= 6);
    assert.equal(new Set(paired.map(item => item.pair)).size, paired.length); // The text list has no double either.
    assert.ok(t.items().filter(item => item.state === 'acting').length <= 1);
    for (const id of known.keys()) if (!paired.some(item => item.id === id)) known.delete(id);
    for (const item of paired) {
      if (known.has(item.id)) assert.equal(item.pair, known.get(item.id));
      known.set(item.id, item.pair);
    }
  }
  assert.equal(most, 6);
});

test('pairs are given in the order of the tasks, and a retry has its own pair back', () => {
  const t = setup();
  for (const id of ['a', 'b', 'c']) t.look(id, 300, 300);
  assert.deepEqual(t.items().map(item => item.pair), [0, 1, 2]);
  t.set('a', 'failed');
  t.look('a', 200, 200); // Retried before it disappeared.
  t.frame(60_000); t.settle();
  assert.deepEqual([t.get('a').pair, t.get('a').shown, t.get('a').opacity], [0, true, 1]);
  t.set('a', 'failed');
  t.pass(2000);
  t.frame(80);
  t.look('a', 200, 200); // Or while it faded out.
  t.frame(60_000); t.settle();
  assert.deepEqual([t.get('a').pair, t.get('a').shown, t.get('a').opacity], [0, true, 1]);
  t.set('a', 'finished');
  t.frame(2000); t.settle();
  assert.equal(t.get('a').present, false);
  assert.equal(t.get('a').state, 'finished'); // Its line stays in the list.
  t.look('d', 300, 300);
  assert.equal(t.get('d').pair, 3);
  t.look('a', 700, 100);
  assert.deepEqual([t.get('a').pair, t.get('a').x, t.get('a').y, t.get('a').moving], [0, 700, 100, false]);
});

test('the seventh task has no cursor, and the first one waiting gets the first pair that is free', () => {
  const t = setup();
  for (let n = 1; n <= 8; n++) t.look(`job-${n}`, 100 + n * 100, 400);
  assert.deepEqual(t.items().map(item => item.pair), [0, 1, 2, 3, 4, 5, null, null]);
  assert.equal(t.shown().length, 6);
  t.set('job-8', 'waitingApproval');
  assert.deepEqual([t.get('job-8').state, t.get('job-8').present], ['waitingApproval', false]);
  t.set('job-3', 'finished');
  t.frame(1999);
  assert.equal(t.get('job-7').pair, null);
  t.frame(1); t.settle();
  assert.equal(t.get('job-3'), undefined);
  assert.deepEqual([t.get('job-7').pair, t.get('job-7').x, t.get('job-8').pair], [2, 800, null]);
  t.set('job-8', 'finished'); // Without a cursor and an alias there is no line to keep.
  t.pass(2000);
  assert.equal(t.get('job-8'), undefined);
});

test('a thousand tasks leave no cursor, no frame, no timer and no more than six lines', () => {
  const t = setup();
  for (let n = 0; n < 1000; n++) {
    t.look(`job-${n}`, n % 1280, n % 820);
    t.look(`job-${n}`, (n * 7) % 1280, (n * 3) % 820);
    t.set(`job-${n}`, n % 2 ? 'finished' : 'failed');
    t.frame(n % 400);
  }
  t.pass(5000); t.settle();
  assert.equal(t.items().filter(item => item.present).length, 0);
  assert.ok(t.items().length <= 6);
  assert.equal(t.frames.size + t.timers.size, 0);
});

// ---- States

test('only one task is shown as acting, and only where its cursor already is', () => {
  const t = setup();
  t.look('a', 100, 100);
  t.look('b', 300, 300);
  t.set('a', 'acting', at(200, 200)); // It has to move there first.
  assert.deepEqual([t.get('a').state, t.frames.size], ['looking', 0]);
  t.look('a', 200, 200);
  t.frame();
  t.set('a', 'acting');
  assert.equal(t.get('a').state, 'looking'); // Still moving.
  t.settle();
  assert.equal(t.get('a').state, 'looking'); // Arriving is not input.
  t.set('a', 'acting', at(200, 200));
  assert.equal(t.get('a').state, 'acting');
  t.set('b', 'acting');
  assert.equal(t.get('b').state, 'looking');
  t.set('c', 'acting', at(5, 5));
  assert.equal(t.get('c'), undefined);
  t.look('b', 400, 400); // Reading tasks still move at the same time.
  assert.equal(t.get('b').moving, true);
  t.settle();
  t.set('a', 'unknown');
  t.set('b', 'acting');
  assert.deepEqual([t.get('a').state, t.get('b').state], ['unknown', 'acting']);
});

test('an ended cursor leaves after two seconds and a short fade; an unknown result stays', () => {
  const t = setup();
  for (const [id, state] of [['a', 'finished'], ['b', 'failed'], ['c', 'unknown']]) { t.look(id, 300, 300); t.set(id, state); }
  t.pass(1999);
  t.set('a', 'finished'); // A repeated result does not start the wait again.
  assert.equal(t.shown().length, 3);
  assert.equal(t.frames.size, 0);
  t.pass(1);
  t.frame(80);
  assert.ok(Math.abs(t.get('a').opacity - 0.5) < 1e-9);
  t.frame(80);
  assert.deepEqual(t.shown().map(item => item.id), ['c']);
  t.pass(600_000);
  assert.deepEqual([t.get('c').state, t.get('c').shown, t.frames.size], ['unknown', true, 0]);
});

// ---- Stop and user control

// What is drawn for a task that is told only after a stop: no pair, no place, no move.
const WORDS_ONLY = id => ({ id, pair: null, state: 'stopRequested', unknown: true, hidden: false, shown: false, present: false, moving: false });

test('a stop request freezes everything inside the same call, for good', () => {
  for (const reduced of [false, true]) {
    const t = setup({ reduced });
    for (const [id, x] of [['a', 100], ['b', 300], ['c', 500], ['d', 700], ['e', 900]]) t.look(id, x, 100);
    t.set('c', 'unknown');
    t.set('e', 'acting');
    t.set('d', 'finished');
    t.pass(2000); // d is leaving.
    t.look('a', 900, 600);
    t.look('b', 800, 400);
    t.frame(60);
    const visible = places(t);
    const late = [...t.frames.values(), ...[...t.timers.values()].map(timer => timer.run)];
    t.pass(50); // Time went on since the last frame.
    t.cursors.stopRequested();
    assert.equal(t.frames.size + t.timers.size, 0);
    assert.deepEqual(places(t), visible);
    assert.ok(t.items().every(item => item.state === 'stopRequested' && item.opacity === 1 && !item.moving));
    assert.deepEqual(t.items().map(item => item.unknown), [false, false, true, false, false]); // The open question is kept.
    const last = t.scenes.at(-1);
    const count = t.scenes.length;
    for (const run of late) run(); // A frame or timer that could not be cancelled.
    t.look('a', 1, 1);
    t.look('new', 1, 1);
    for (const id of ['a', 'new']) for (const state of ['finished', 'failed', 'acting', 'waitingApproval']) t.set(id, state, at(1, 1));
    t.cursors.userTookOver();
    t.cursors.resume();
    t.cursors.stopRequested();
    t.look('a', 1, 1);
    t.frame(600_000);
    assert.equal(t.scenes.length, count);
    t.cursors.refresh();
    assert.deepEqual(t.scenes.at(-1), last);
    t.set('e', 'unknown', at(1, 1)); // Its input was on its way. Words only.
    assert.deepEqual([t.get('e').state, t.get('e').unknown], ['stopRequested', true]);
    assert.deepEqual(places(t), visible);
    assert.equal(t.frames.size + t.timers.size, 0);
    const before = t.items();
    t.set('new', 'unknown', at(1, 1)); // Seen for the first time: one more line, and nothing else.
    assert.deepEqual(t.items(), [...before, WORDS_ONLY('new')]);
    assert.equal(t.frames.size + t.timers.size, 0);
  }
});

test('user control freezes every cursor, also reading ones, and old moves do not continue', () => {
  const t = setup();
  for (const [id, x] of [['a', 100], ['b', 400], ['c', 700], ['d', 1000]]) t.look(id, x, 100);
  for (let n = 0; n < 3; n++) t.look(`more-${n}`, 500, 500);
  t.set('b', 'acting');
  t.set('c', 'unknown');
  t.look('a', 900, 600);
  t.look('d', 900, 400);
  t.frame(100);
  const visible = places(t);
  t.cursors.userTookOver();
  assert.equal(t.frames.size, 0);
  assert.deepEqual(places(t), visible);
  assert.deepEqual(t.items().map(item => item.state), ['userTookOver', 'userTookOver', 'unknown', 'userTookOver', 'userTookOver', 'userTookOver', 'userTookOver']);
  t.look('a', 5, 5);
  t.look('new', 5, 5);
  t.set('a', 'acting');
  assert.equal(t.get('a').state, 'userTookOver');
  assert.equal(t.get('new'), undefined);
  t.set('b', 'unknown', at(5, 5)); // A result is still told.
  assert.equal(t.get('b').state, 'unknown');
  t.frame(1000);
  assert.deepEqual(places(t), visible);

  t.cursors.resume();
  t.frame(1000);
  t.cursors.refresh();
  assert.equal(t.frames.size, 0);
  assert.deepEqual(places(t), visible);
  assert.equal(t.get('a').state, 'userTookOver'); // Until its task reports again.
  t.set('more-0', 'finished');
  t.frame(2000); t.settle();
  assert.equal(t.get('more-2').present, false); // It waited with an old target.
  t.look('a', 50, 50);
  assert.deepEqual([t.get('a').state, t.get('a').x, t.get('a').y], ['looking', ...visible[0]]);
  t.settle();
  assert.deepEqual([t.get('a').x, t.get('a').y], [50, 50]);
});

test('a stop and a user together show the stop, in either order', () => {
  for (const order of [['stopRequested', 'userTookOver', 'resume'], ['userTookOver', 'stopRequested', 'resume'], ['userTookOver', 'resume', 'stopRequested', 'userTookOver']]) {
    const t = setup();
    t.look('a', 100, 100);
    t.look('b', 300, 100);
    t.set('b', 'unknown');
    t.look('a', 900, 600);
    t.frame(100);
    const visible = places(t);
    for (const call of order) t.cursors[call]();
    t.look('a', 5, 5);
    t.frame(1000);
    assert.deepEqual(t.items().map(item => [item.state, item.unknown]), [['stopRequested', false], ['stopRequested', true]]);
    assert.deepEqual(places(t), visible);
  }
});

test('no failure around the module escapes, and a stop request still blocks it', () => {
  const broken = () => { throw new Error('broken'); };
  const t = setup();
  t.look('a', 0, 0);
  t.look('a', 500, 500);
  const [late] = t.frames.values();
  for (const name of ['bounds', 'avoid', 'draw']) {
    const { [name]: original } = t.view;
    t.view[name] = broken;
    assert.doesNotThrow(() => { t.look('b', 5, 5); t.set('a', 'waitingApproval'); t.frame(); t.cursors.refresh(); }, name);
    t.view[name] = original;
  }
  t.now = broken;
  assert.doesNotThrow(() => { t.frame(); t.look('a', 300, 300); });
  const { draw } = t.view;
  Object.assign(t.view, { bounds: broken, avoid: broken, draw: broken });
  assert.doesNotThrow(() => { t.cursors.userTookOver(); t.cursors.resume(); t.cursors.stopRequested(); late(); });
  t.view.draw = draw;
  t.look('a', 1, 1);
  t.cursors.refresh();
  assert.ok(t.items().every(item => item.state === 'stopRequested' && !item.moving));

  const once = setup(); // One failed drawing does not end the move.
  once.look('a', 0, 0);
  once.look('a', 500, 500);
  const { draw: works } = once.view;
  once.view.draw = broken;
  once.frame();
  once.view.draw = works;
  once.settle();
  assert.deepEqual([once.get('a').x, once.get('a').moving], [500, false]);

  const all = load().createAgentCursors({
    view: t.view, clock: { now: broken, setTimeout: broken, clearTimeout: broken }, requestFrame: broken, cancelFrame: broken, reducedMotion: broken,
  });
  assert.doesNotThrow(() => {
    all.update({ id: 'a', state: 'looking', target: at(1, 1) }); all.update({ id: 'a', state: 'finished' });
    all.refresh(); all.userTookOver(); all.resume(); all.stopRequested();
  });
  assert.doesNotThrow(() => load().createAgentCursors({}).stopRequested());

  const noCancel = setup({ cancelFrame: broken });
  noCancel.look('a', 0, 0);
  noCancel.look('a', 500, 500);
  noCancel.frame(100);
  const { x } = noCancel.get('a');
  noCancel.cursors.stopRequested();
  noCancel.frame(100);
  assert.equal(noCancel.get('a').x, x);
});

test('nothing the module returns could be taken for an approval, a permission or a position', () => {
  const t = setup();
  assert.deepEqual(Object.keys(t.cursors).sort(), ['refresh', 'resume', 'stopRequested', 'update', 'userTookOver']);
  assert.ok(Object.isFrozen(t.cursors));
  const results = [t.look('a', 5, 5), t.set('a', 'acting'), t.set('b', 'acting'), t.cursors.refresh(), t.cursors.userTookOver(),
    t.cursors.resume(), t.cursors.stopRequested(), t.cursors.resume()];
  assert.ok(results.every(result => result === undefined));
});

// ---- Name tags and protected areas

const crowds = (width, height) => [at(width / 2, height / 2), at(0, 0), at(width, 0), at(0, height), at(width, height), at(width / 2, 0), at(width, height / 2)];
test('at rest name tags stay on screen and apart: 1, 3 and 6 cursors, one target, corners and edges', () => {
  for (const [width, height, all] of [[1280, 820, true], [390, 844, false], [640, 410, false]]) {
    for (const count of [1, 3, 6]) {
      for (const spot of crowds(width, height)) {
        const t = setup({ width, height });
        for (let n = 0; n < count; n++) t.look(`job-${n}`, spot.x, spot.y);
        t.settle();
        check(t, `${width} ${count} ${spot.x},${spot.y}`);
        if (all || count === 1) assert.equal(t.shown().length, count, `${width} ${count} ${spot.x},${spot.y}`);
        // One without room is hidden and says so.
        assert.ok(t.items().every(item => item.hidden === !item.shown));
      }
    }
  }
});

test('one cursor has its tag on the right, then on the left, then lower or higher with a line', () => {
  const place = (x, y) => { const t = setup(); t.look('a', x, y); return t.get('a'); };
  assert.deepEqual([place(500, 400).tag, place(500, 400).side, place(500, 400).line], [at(518, 378), 0, null]);
  assert.deepEqual([place(1200, 400).tag, place(1200, 400).side, place(1200, 400).line], [at(1006, 378), 1, null]);
  assert.deepEqual([place(500, 0).tag, place(500, 0).line], [at(518, 26), at(518, 48)]);
  assert.deepEqual([place(500, 820).tag, place(500, 820).line], [at(518, 750), at(518, 772)]);
  const t = setup({ areas: [{ x: 506, y: 19, width: 3, height: 3 }] }); // Only the line would touch it.
  t.look('a', 500, 0);
  assert.deepEqual([t.get('a').shown, t.get('a').tag, t.get('a').line], [true, at(518, 26), null]);
});

test('the line to a tag is as thick as it is drawn when it is compared with a protected area', () => {
  const [, height, outline] = css.match(/\.agent-cursor-line \{ height: ([\d.]+)px;.*box-shadow: 0 0 0 ([\d.]+)px/).map(Number);
  const half = height / 2 + outline;
  const [from, to] = [at(500, 0), at(518, 48)];
  const long = distance(from, to);
  const line = gap => { // An area whose corner is `gap` away from the middle of the line.
    const corner = at(500 + 18 * 19 / 48 - gap * long / 48, 19);
    const t = setup({ areas: [{ x: corner.x - 3, y: corner.y, width: 3, height: 3 }] });
    t.look('a', 500, 0);
    assert.deepEqual([t.get('a').shown, t.get('a').tag], [true, at(518, 26)]);
    return t.get('a').line;
  };
  for (const gap of [0.1, 1, half - 0.1]) assert.equal(line(gap), null, `${gap}`);
  assert.deepEqual(line(half + 1), at(518, 48));
});

test('crossing moves stay inside and off the protected areas in every frame, and rest apart', () => {
  const t = setup({ areas: [{ x: 900, y: 20, width: 340, height: 120 }, { x: 500, y: 350, width: 280, height: 160 }] });
  const points = [at(60, 60), at(1240, 250), at(640, 790), at(20, 800), at(1270, 810), at(640, 30)];
  let hidden = 0;
  points.forEach((p, n) => t.look(`job-${n}`, p.x, p.y));
  for (let round = 1; round < 6; round++) {
    points.forEach((p, n) => { const to = points[(n + round) % 6]; t.look(`job-${n}`, to.x, to.y); });
    while (t.frames.size) {
      t.frame(8);
      check(t, `round ${round}`);
      hidden += t.items().filter(item => !item.shown).length;
      assert.ok(t.items().every(item => !item.moving || !item.hidden)); // Passing behind an area is not told.
    }
    assert.equal(t.shown().length, 6);
  }
  assert.ok(hidden > 0); // Some paths really crossed one.
});

test('an area that appears, grows or holds the target hides the cursor at once', () => {
  const t = setup();
  t.look('a', 100, 400);
  t.look('b', 600, 700);
  t.look('a', 1100, 400);
  t.frame(200);
  assert.equal(t.get('a').shown, true);
  const { x } = t.get('a');
  t.areas = [{ x: x - 100, y: 300, width: 300, height: 200 }]; // A warning, during the move.
  t.frame(1);
  assert.equal(t.get('a').shown, false);
  t.settle();
  assert.equal(t.get('a').shown, true); // It came out on the other side.
  check(t);
  t.areas = [{ x: 590, y: 690, width: 20, height: 20 }]; // Over a resting cursor.
  t.cursors.refresh();
  assert.deepEqual([t.get('b').shown, t.get('b').hidden], [false, true]);
  t.areas = [{ x: 640, y: 690, width: 100, height: 40 }]; // Over its tag only: the tag goes elsewhere.
  t.cursors.refresh(); t.settle();
  assert.equal(t.get('b').shown, true);
  check(t);
  t.look('b', 660, 700); // The target is inside.
  t.settle();
  assert.deepEqual([t.get('b').shown, t.get('b').hidden, t.get('b').x], [false, true, 660]);
  t.areas = [];
  t.cursors.refresh();
  assert.deepEqual([t.get('b').shown, t.get('b').hidden, t.get('b').x], [true, false, 660]);
});

test('an area that appears after a stop hides the cursor and moves nothing', () => {
  const t = setup();
  t.look('a', 300, 300);
  t.cursors.stopRequested();
  const before = t.get('a');
  t.areas = [{ x: 330, y: 280, width: 100, height: 40 }];
  t.cursors.refresh();
  assert.deepEqual([t.get('a').shown, t.get('a').hidden, t.get('a').x, t.get('a').tag], [false, true, 300, before.tag]);
});

test('without a correct list of protected areas, or in a low window, every cursor is hidden', () => {
  const rect = { x: 1, y: 1, width: 5, height: 5 };
  const lists = [undefined, null, {}, 'x', 5, [null], [{}], [rect, { ...rect, x: NaN }], [{ ...rect, width: -1 }], [{ ...rect, height: Infinity }], [{ ...rect, y: '1' }]];
  for (const areas of lists) {
    const t = setup();
    t.look('a', 300, 300);
    t.look('b', 600, 300);
    t.set('b', 'unknown');
    t.areas = areas;
    t.look('a', 900, 300);
    t.frame(100);
    t.cursors.refresh();
    assert.equal(t.shown().length, 0);
    assert.equal(t.scenes.at(-1).allHidden, true);
    assert.ok(t.items().every(item => item.hidden));
    t.areas = [rect];
    t.settle();
    t.cursors.refresh();
    assert.equal(t.shown().length, 2);
    assert.equal(t.scenes.at(-1).allHidden, false);
    check(t);
  }
  const low = setup({ width: 640, height: 300 });
  low.look('a', 300, 150);
  assert.deepEqual([low.shown().length, low.get('a').hidden, low.scenes.at(-1).allHidden], [0, true, false]);
  for (const bounds of [null, {}, { width: NaN, height: 5 }, { width: 0, height: 0 }]) {
    const t = setup();
    t.look('a', 300, 300);
    t.bounds = bounds;
    t.cursors.refresh();
    assert.equal(t.shown().length, 0);
  }
});

test('a tag stays while it fits, and when another cursor needs its place it moves there smoothly', () => {
  const t = setup();
  t.look('a', 500, 300);
  t.look('b', 500, 300);
  const { tag } = t.get('b');
  t.look('a', 100, 600);
  t.settle();
  assert.deepEqual(t.get('b').tag, tag);
  t.look('a', 600, 300);
  t.settle();
  t.look('b', 700, 300); // Under the tag of a.
  let last = t.get('a');
  let moved = 0;
  while (t.frames.size) {
    t.frame(4);
    const now = t.get('a');
    assert.deepEqual([now.x, now.y, now.moving], [600, 300, false]);
    const step = distance(now.tag, last.tag);
    assert.ok(step < 12, `${step}`);
    moved += step;
    last = now;
  }
  assert.ok(moved > 40);
  check(t);
});

test('a stop in the middle of crossing moves leaves no overlap', () => {
  for (const call of ['stopRequested', 'userTookOver']) {
    for (let ms = 20; ms < 500; ms += 20) {
      const t = setup();
      const points = [at(100, 400), at(1100, 400), at(600, 100), at(600, 750), at(200, 200), at(1000, 700)];
      points.forEach((p, n) => t.look(`job-${n}`, p.x, p.y));
      points.forEach((p, n) => { const to = points[n ^ 1]; t.look(`job-${n}`, to.x, to.y); });
      t.frame(ms);
      const visible = places(t);
      t.cursors[call]();
      assert.equal(t.frames.size, 0);
      assert.deepEqual(places(t), visible);
      check(t, `${call} ${ms}`);
    }
  }
});

test('if there is too little room, input and unknown results keep their cursor', () => {
  // Room for two tags only: left and right of the cursors.
  const t = setup({ width: 420, height: 320, areas: [{ x: 0, y: 130, width: 420, height: 190 }] });
  for (const id of ['a', 'b', 'c', 'd', 'e']) t.look(id, 210, 60);
  assert.deepEqual(t.shown().map(item => item.id), ['a', 'b']);
  t.set('d', 'unknown');
  t.set('e', 'acting');
  t.settle();
  assert.deepEqual(t.shown().map(item => item.id), ['d', 'e']);
  assert.deepEqual(t.items().map(item => item.hidden), [true, true, true, false, false]);
  check(t);
});

// ---- After a stop or user control nothing changes its place

const CALLS = ['stopRequested', 'userTookOver'];
const fixed = t => t.items().map(({ id, x, y, tag, size, moving }) => ({ id, x, y, tag, size, moving }));
const showing = t => t.shown().map(item => item.id);
const LOW = { width: 1280, height: 300 };

// Six cursors that cross each other, `ms` after they started to move.
function crossing(ms, options) {
  const t = setup(options);
  const points = [at(100, 400), at(1100, 400), at(600, 100), at(600, 750), at(200, 200), at(1000, 700)];
  points.forEach((p, n) => t.look(`job-${n}`, p.x, p.y));
  points.forEach((p, n) => { const to = points[n ^ 1]; t.look(`job-${n}`, to.x, to.y); });
  t.frame(ms);
  return t;
}

// A shown cursor touches nothing. A hidden one has a reason, and what covers it is not less important.
function checkFixed(t, note, important = []) {
  const weight = item => (important.includes(item.id) ? 0 : item.state === 'unknown' || item.unknown ? 1 : 2);
  const all = t.items().filter(item => item.present);
  const clash = (a, b) => near(tagOf(a), tagOf(b), 4) || near(tagOf(a), bodyOf(b), 2) || near(tagOf(b), bodyOf(a), 2);
  const out = ({ x, y, ...item }) => tagOf(item).x < 0 || tagOf(item).y < 0 || tagOf(item).x + tagOf(item).width > t.bounds.width || tagOf(item).y + tagOf(item).height > t.bounds.height || x < 0 || y < 0 || x > t.bounds.width || y > t.bounds.height;
  for (const [n, item] of all.entries()) {
    const blocked = !t.areas?.every(area => Object.values(area).every(Number.isFinite)) || t.bounds.height <= 300 || out(item) || t.areas.some(area => near(tagOf(item), area, 2) || near(bodyOf(item), area));
    if (item.shown) {
      assert.ok(!blocked, `${note}: ${item.id} covers something`);
      assert.ok(!all.some(other => other !== item && other.shown && clash(item, other)), `${note}: ${item.id} overlaps`);
    } else {
      assert.ok(item.hidden, `${note}: ${item.id} is hidden and the list does not say so`);
      const winner = all.some((other, m) => other.shown && clash(item, other) && (weight(other) - weight(item) || m - n) < 0);
      assert.ok(blocked || winner, `${note}: ${item.id} is hidden without a reason`);
    }
  }
}

test('after the call no area, window or late result moves a cursor or its tag, and the same ones come back', () => {
  for (const call of CALLS) {
    for (const ms of [0, 60, 140, 220, 300, 420, 2000]) {
      const t = crossing(ms);
      t.cursors[call]();
      const [places, seen, { bounds }] = [fixed(t), showing(t), t];
      assert.ok(places.every(item => !item.moving));
      const first = t.items()[0];
      const steps = [
        { areas: [{ ...first.tag, ...TAG }] }, // On a tag.
        { areas: [{ x: first.x - 5, y: first.y - 5, width: 10, height: 10 }] }, // On a cursor.
        { areas: t.items().map(item => ({ x: item.tag.x + 80, y: item.tag.y + 10, width: 9, height: 9 })) },
        { areas: null }, { areas: [{ x: NaN, y: 0, width: 1, height: 1 }] },
        { bounds: { width: 640, height: 410 } }, { bounds: LOW }, { bounds: null }, { bounds: { width: 2000, height: 1200 } },
      ];
      for (const [n, step] of steps.entries()) {
        const note = `${call} ${ms} ${n}`;
        Object.assign(t, { areas: [], bounds }, step);
        t.cursors.refresh();
        t.frame(500);
        assert.deepEqual(fixed(t), places, note);
        if (t.bounds) checkFixed(t, note);
        Object.assign(t, { areas: [], bounds });
        t.cursors.refresh();
        assert.deepEqual(fixed(t), places, note);
        assert.deepEqual(showing(t), seen, `${note}: back`);
      }
      t.areas = [{ ...first.tag, ...TAG }];
      t.set('job-0', 'unknown', at(5, 5));
      t.set('job-3', 'unknown');
      assert.deepEqual(fixed(t), places);
      checkFixed(t, `${call} ${ms} late`);
      assert.equal(t.frames.size, 0);
    }
  }
});

test('if the areas or the window were unknown inside the call, the places are not chosen later either', () => {
  const broken = [{ areas: null }, { areas: [{ x: 'x' }] }, { bounds: LOW }, { bounds: null }];
  let covered = 0;
  for (const call of CALLS) {
    for (const wrong of broken) {
      for (let ms = 20; ms < 500; ms += 20) {
        const t = crossing(ms);
        const { bounds } = t;
        const visible = fixed(t).map(({ x, y, tag }) => ({ x, y, tag }));
        Object.assign(t, wrong);
        t.cursors[call]();
        assert.equal(t.shown().length, 0);
        assert.deepEqual(fixed(t).map(({ x, y, tag }) => ({ x, y, tag })), visible); // Nothing to choose with: all stay.
        Object.assign(t, { areas: [], bounds });
        for (let n = 0; n < 3; n++) {
          t.cursors.refresh();
          t.frame(300);
          assert.deepEqual(fixed(t).map(({ x, y, tag }) => ({ x, y, tag })), visible, `${call} ${ms}`);
          checkFixed(t, `${call} ${ms}`);
        }
        covered += t.items().filter(item => item.hidden).length;
      }
    }
  }
  assert.ok(covered > 0); // Some really lay on each other.
});

// Two tags on each other, fixed while the areas were unknown.
function overlapping(call, prepare = () => {}) {
  const t = setup();
  t.look('a', 300, 300);
  t.look('b', 900, 310);
  prepare(t);
  t.look('b', 60, 310); // Its tag passes over the tag of a.
  while (t.get('b').x > 340) t.frame(1);
  t.areas = null;
  t.cursors[call]();
  t.areas = [];
  t.cursors.refresh();
  assert.ok(near(tagOf(t.get('a')), tagOf(t.get('b'))), `${call}: a tag got a new place after the call`);
  return t;
}

test('of two fixed tags on each other the more important one is shown; the other comes back at the same place', () => {
  for (const call of CALLS) {
    const t = overlapping(call);
    const places = fixed(t);
    assert.deepEqual(showing(t), ['a']); // The order of the tasks.
    assert.equal(t.get('b').hidden, true);
    t.areas = [{ x: t.get('a').x - 14, y: t.get('a').y - 14, width: 5, height: 5 }];
    t.cursors.refresh();
    assert.deepEqual(showing(t), ['b']);
    t.areas = [];
    t.cursors.refresh();
    assert.deepEqual(showing(t), ['a']);
    t.set('b', 'unknown'); // A late unknown result is more important.
    assert.deepEqual(showing(t), ['b']);
    assert.deepEqual(fixed(t), places);

    const input = overlapping(call, s => { s.look('c', 300, 700); s.set('a', 'unknown'); });
    assert.deepEqual(showing(input), ['a', 'c']);
  }
});

test('the cursor that was sending input stays the most important one after the call', () => {
  for (const call of CALLS) {
    const t = setup();
    t.look('a', 900, 310);
    t.look('b', 300, 300);
    t.set('b', 'acting');
    t.look('a', 60, 310);
    while (t.get('a').x > 340) t.frame(1);
    t.areas = null;
    t.cursors[call]();
    t.areas = [];
    t.cursors.refresh();
    assert.ok(near(tagOf(t.get('a')), tagOf(t.get('b'))), `${call}: a tag got a new place after the call`);
    assert.deepEqual(showing(t), ['b']);
    checkFixed(t, call, ['b']);
  }
});

test('a late unknown result does not take the first place from the cursor that was sending input', () => {
  for (const calls of [['userTookOver'], ['stopRequested'], ['userTookOver', 'stopRequested']]) {
    const t = setup();
    t.look('a', 900, 310); // It started first and its result is unknown already.
    t.look('b', 300, 300);
    t.set('b', 'acting');
    t.look('a', 60, 310);
    while (t.get('a').x > 340) t.frame(1);
    t.set('a', 'unknown');
    t.areas = null;
    for (const call of calls) t.cursors[call]();
    t.areas = [];
    t.cursors.refresh();
    assert.ok(near(tagOf(t.get('a')), tagOf(t.get('b'))), `${calls}: a tag got a new place after the call`);
    assert.deepEqual(showing(t), ['b']);
    const places = fixed(t);
    t.set('b', 'unknown');
    t.set('b', 'unknown'); // Also if it is told twice.
    t.cursors.refresh();
    assert.deepEqual([showing(t), fixed(t)], [['b'], places], `${calls}`);
    if (calls.length > 1 || calls[0] === 'stopRequested') continue;
    t.areas = null; // A stop that follows cannot choose here either. The order stays.
    t.cursors.stopRequested();
    t.areas = [];
    t.cursors.refresh();
    assert.deepEqual([showing(t), fixed(t)], [['b'], places]);
  }
  const t = overlapping('userTookOver', s => { s.look('c', 300, 700); s.set('b', 'waitingApproval'); s.set('a', 'acting'); });
  assert.deepEqual(showing(t), ['a', 'c']);
  t.set('b', 'unknown');
  assert.deepEqual(showing(t), ['a', 'c']);
  t.set('a', 'finished'); // Input that ended needs the first place no more.
  assert.deepEqual(showing(t), ['b', 'c']);
});

test('a late unknown result of a task whose cursor is gone keeps its line and alias', () => {
  for (const call of [null, ...CALLS]) {
    const p = page();
    const t = setup({ view: p.view });
    for (let n = 0; n < 6; n++) t.look(`job-${n}`, 100 + 180 * n, 300);
    t.set('job-2', 'finished');
    t.pass(2000);
    t.settle();
    assert.equal(t.get('job-2').present, false);
    if (call) t.cursors[call]();
    t.set('job-2', 'unknown');
    const line = `Moose · ${call === 'stopRequested' ? '정지 요청됨 · ' : ''}결과 모름 · 커서 숨김`;
    assert.equal(p.lines()[2], line);
    if (call === 'userTookOver') t.cursors.resume();
    t.look('new', 600, 600);
    assert.equal(p.lines()[2], line);
    assert.deepEqual([t.get('job-2').pair, t.get('job-2').present], [2, false]);
    if (call === 'stopRequested') continue; // After a stop only an unknown result is told.
    assert.equal(t.get('new').pair, null);
    assert.equal(p.lines().at(-1), '커서 없는 작업 1개 · 보는 중 1');
    t.set('job-4', 'failed'); // The next pair that is free goes to the new task.
    t.pass(2000);
    t.settle();
    assert.equal(t.get('new').pair, 4);
    assert.equal(p.lines()[2], line);
  }
});

test('a stop after user control may choose the tags once more, and only inside its call', () => {
  const t = overlapping('userTookOver');
  const before = fixed(t);
  t.cursors.userTookOver(); // The same call again chooses nothing.
  t.cursors.refresh();
  assert.deepEqual(fixed(t), before);
  t.cursors.stopRequested();
  assert.deepEqual(showing(t), ['a', 'b']);
  const after = fixed(t);
  assert.deepEqual(after.map(({ x, y }) => [x, y]), before.map(({ x, y }) => [x, y]));
  assert.notDeepEqual(after, before);
  t.areas = [{ ...t.get('b').tag, ...TAG }];
  t.cursors.refresh();
  assert.deepEqual([fixed(t), showing(t)], [after, ['a']]);
  t.cursors.resume();
  t.cursors.userTookOver();
  t.cursors.refresh();
  assert.deepEqual([fixed(t), showing(t)], [after, ['a']]);
  t.areas = [];
  t.cursors.refresh();
  assert.deepEqual([fixed(t), showing(t)], [after, ['a', 'b']]);
});

test('a second call of the same kind chooses nothing, whatever changed in between', () => {
  for (const call of CALLS) {
    const t = overlapping(call);
    const before = fixed(t);
    for (const areas of [[], [{ ...t.get('a').tag, ...TAG }], null, []]) {
      t.areas = areas;
      t.cursors[call]();
      assert.deepEqual(fixed(t), before);
      t.cursors.refresh();
      assert.deepEqual(fixed(t), before);
    }
    if (call === 'stopRequested') t.cursors.userTookOver();
    t.cursors.refresh();
    assert.deepEqual(fixed(t), before);
  }
});

test('after resume a tag still waits for a new target of its own task', () => {
  const t = overlapping('userTookOver', s => s.look('c', 300, 700));
  const before = fixed(t);
  t.look('a', 700, 700); // Ignored: the user is still in control.
  t.set('b', 'waitingApproval');
  assert.deepEqual(fixed(t), before);
  t.cursors.resume();
  for (const areas of [[], null, [{ ...t.get('a').tag, ...TAG }], []]) {
    t.areas = areas;
    t.cursors.refresh();
    t.frame(500);
    assert.deepEqual(fixed(t), before);
    if (areas) checkFixed(t, 'resumed');
  }
  t.set('b', 'waitingApproval'); // A new state without a target.
  t.set('b', 'looking');
  t.look('c', 900, 700); // The target of another task.
  t.settle();
  assert.deepEqual(fixed(t).slice(0, 2), before.slice(0, 2));
  assert.deepEqual(showing(t), ['a', 'c']);
  t.look('b', 900, 300);
  t.settle();
  assert.deepEqual(showing(t), ['a', 'b', 'c']);
  assert.deepEqual([t.get('b').x, t.get('b').y], [900, 300]);
  assert.deepEqual(fixed(t)[0], before[0]);
  t.look('a', 890, 300); // Free again, and next to the other one.
  t.settle();
  check(t);
  assert.equal(t.shown().length, 3);
  t.cursors.userTookOver(); // A new call after a resume may choose once.
  const again = fixed(t);
  t.areas = [{ ...t.get('b').tag, ...TAG }];
  t.cursors.refresh();
  assert.deepEqual(fixed(t), again);
});

test('after resume the same target again frees the tag of its task, but not its neighbour', () => {
  const t = overlapping('userTookOver');
  const [a, b] = fixed(t);
  t.cursors.resume();
  t.look('a', a.x, a.y);
  t.settle();
  assert.deepEqual(showing(t), ['a', 'b']);
  assert.deepEqual([t.get('a').x, t.get('a').y], [a.x, a.y]);
  assert.notDeepEqual(t.get('a').tag, a.tag);
  assert.deepEqual(fixed(t)[1], b);
  check(t);
});

test('input before user control stays the most important after a stop follows', () => {
  const t = setup();
  t.look('a', 900, 310);
  t.look('b', 300, 300);
  t.set('b', 'acting');
  t.look('a', 60, 310);
  while (t.get('a').x > 340) t.frame(1);
  t.areas = null;
  t.cursors.userTookOver();
  t.cursors.stopRequested(); // Still without areas: nothing moves.
  t.areas = [];
  t.cursors.refresh();
  assert.deepEqual(showing(t), ['b']);
});

test('if fixed tags leave no room, new input is seen and the tag below it waits at its place', () => {
  const t = setup({ width: 420, height: 310, areas: [{ x: 300, y: 0, width: 120, height: 310 }] });
  ['a', 'b', 'c', 'd'].forEach((id, n) => t.look(id, 60, 40 + 62 * n));
  t.cursors.userTookOver();
  t.cursors.resume();
  const before = fixed(t);
  assert.equal(t.shown().length, 4);
  t.look('e', 200, 285); // Only the place above it is in the window, and the tag of d is there.
  assert.deepEqual(showing(t), ['a', 'b', 'c', 'd']);
  t.set('e', 'acting');
  t.settle();
  assert.deepEqual(showing(t), ['a', 'b', 'c', 'e']);
  assert.deepEqual(fixed(t).slice(0, 4), before);
  checkFixed(t, 'input', ['e']);
  t.set('e', 'finished');
  t.pass(2000);
  t.settle();
  assert.deepEqual(showing(t), ['a', 'b', 'c', 'd']);
  assert.deepEqual(fixed(t).slice(0, 4), before);
});

test('after resume a new tag goes around a fixed one, also if its task is older', () => {
  const t = setup();
  t.look('a', 300, 300);
  t.look('b', 700, 300);
  t.cursors.userTookOver();
  t.cursors.resume();
  const b = fixed(t)[1];
  t.look('a', 700, 330); // The usual place of its tag is on the tag of b.
  t.settle();
  assert.deepEqual(showing(t), ['a', 'b']);
  assert.deepEqual(fixed(t)[1], b);
  check(t);
});

test('a cursor that passes over a resting tag hides neither of the two', () => {
  const t = setup();
  t.look('a', 300, 300);
  t.look('b', 900, 310);
  t.look('b', 60, 310);
  let passed = 0;
  while (t.frames.size) {
    assert.equal(t.shown().length, 2);
    passed += near(tagOf(t.get('a')), tagOf(t.get('b')));
    t.frame(8);
  }
  assert.ok(passed > 0);
});

test('old input does not count after resume', () => {
  const t = setup();
  t.look('a', 900, 310);
  t.look('b', 300, 300);
  t.set('b', 'acting');
  t.look('a', 60, 310);
  while (t.get('a').x > 340) t.frame(1);
  t.areas = null;
  t.cursors.userTookOver();
  t.cursors.resume();
  t.areas = [];
  t.cursors.refresh();
  assert.deepEqual(showing(t), ['a']);
});

test('an unknown result stays: no other state changes it before, during or after user control and a stop', () => {
  const others = ['looking', 'waitingApproval', 'acting', 'finished', 'failed'];
  const phases = {
    usual: () => {},
    user: t => t.cursors.userTookOver(),
    resumed: t => { t.cursors.userTookOver(); t.cursors.resume(); },
    stopped: t => t.cursors.stopRequested(),
    both: t => { t.cursors.userTookOver(); t.cursors.stopRequested(); },
  };
  for (const [phase, go] of Object.entries(phases)) {
    for (const state of others) {
      for (const target of [undefined, at(300, 300), at(700, 500)]) {
        for (const late of [false, true]) { // The unknown result came before or after the call.
          const t = setup();
          t.look('a', 300, 300);
          t.look('b', 700, 200);
          if (!late) t.set('a', 'unknown');
          go(t);
          if (late) t.set('a', 'unknown');
          const before = t.get('a');
          assert.ok(before.state === 'unknown' || before.unknown);
          t.set('a', state, target);
          t.frame(3000);
          t.settle();
          t.cursors.refresh();
          assert.deepEqual(t.get('a'), before, `${phase} ${state} ${late}`);
          assert.deepEqual([t.timers.size, t.frames.size], [0, 0]);
          t.cursors.stopRequested();
          assert.deepEqual([t.get('a').state, t.get('a').unknown, t.get('a').shown], ['stopRequested', true, true]);
        }
      }
    }
  }
  const t = setup();
  t.look('a', 300, 300);
  t.look('b', 700, 200);
  t.set('a', 'unknown');
  t.set('a', 'acting');
  t.set('b', 'acting'); // The ignored one does not take the turn of another task.
  assert.deepEqual(t.items().map(item => item.state), ['unknown', 'acting']);
});

test('a cursor that ended during user control fades away, and the one below it is seen at its own place', () => {
  const t = overlapping('userTookOver');
  const b = fixed(t)[1];
  t.set('a', 'finished');
  assert.deepEqual(showing(t), ['a']);
  t.settle();
  t.pass(60000);
  t.settle();
  assert.equal(t.get('a').present, false);
  assert.deepEqual(showing(t), ['b']);
  assert.deepEqual(fixed(t)[1], b);
  assert.equal(t.get('b').hidden, false);
});

test('with reduced motion, and when drawing breaks inside the call, the places are final too', () => {
  for (const call of CALLS) {
    for (const reduced of [false, true]) {
      for (let ms = 20; ms < 300; ms += 20) {
        let broken = false;
        let scene;
        let areas = [];
        const t = crossing(ms, {
          reduced,
          view: { bounds: () => ({ width: 1280, height: 820 }), avoid: () => areas, draw(next) { scene = next; if (broken) throw new Error('draw'); } },
        });
        const places = () => scene.items.map(({ id, x, y, tag }) => ({ id, x, y, tag }));
        broken = true;
        t.cursors[call]();
        broken = false;
        const before = places();
        areas = before.map(({ tag }) => ({ ...tag, ...TAG }));
        t.cursors.refresh();
        assert.deepEqual(places(), before, `${call} ${reduced} ${ms}`);
        assert.ok(scene.items.every(item => !item.shown && item.hidden));
        areas = [];
        t.cursors.refresh();
        assert.deepEqual(places(), before, `${call} ${reduced} ${ms}`);
      }
    }
  }
});

test('cursors at the same target still lie on each other after the call, each with its own tag', () => {
  for (const call of CALLS) {
    const t = setup();
    for (let n = 0; n < 6; n++) t.look(`job-${n}`, 640, 400);
    t.cursors[call]();
    t.cursors.refresh();
    assert.equal(t.shown().length, 6);
    checkFixed(t, call);
  }
});

test('after a stop, an unknown result is told in words also for a task that is not in the list', () => {
  const texts = {
    ko: ['커서 없는 작업 1개 · 결과 모름 1 · 정지 요청됨 1', '커서 없는 작업 2개 · 결과 모름 2 · 정지 요청됨 2', '커서 없는 작업 3개 · 결과 모름 3 · 정지 요청됨 3'],
    en: ['1 task without a cursor · 1 result unknown · 1 stop requested', '2 tasks without a cursor · 2 result unknown · 2 stop requested', '3 tasks without a cursor · 3 result unknown · 3 stop requested'],
  };
  for (const lang of ['ko', 'en']) for (const calls of [['stopRequested'], ['userTookOver', 'stopRequested']]) for (const reduced of [false, true]) {
    const p = page();
    p.lang = lang;
    const t = setup({ view: p.view, reduced });
    for (let n = 0; n < 6; n++) t.look(`job-${n}`, 100 + 180 * n, 300);
    t.set('job-2', 'finished');
    t.pass(2000);
    t.settle();
    assert.equal(t.get('job-2').present, false);
    t.look('new', 600, 600); // It takes the alias, and the old line goes.
    assert.deepEqual([t.get('job-2'), t.get('new').pair], [undefined, 2]);
    t.look('job-0', 300, 700);
    t.frame(60); // The stop comes in the middle of a move.
    for (const call of calls) t.cursors[call]();
    const items = t.items();
    const lines = p.lines();
    const layer = () => JSON.stringify(p.all().map(n => [n.name, n.className, n.hidden, n.text, n.attributes, n.style, n.dataset]));
    const picture = layer();
    const told = (rest, line) => {
      assert.deepEqual(t.items(), [...items, ...rest.map(WORDS_ONLY)]);
      assert.deepEqual(p.lines(), [...lines, line]);
      assert.equal(layer(), picture);
      assert.equal(t.frames.size + t.timers.size, 0);
    };
    t.set('job-2', 'unknown', at(640, 80)); // A target that comes with it is not used.
    told(['job-2'], texts[lang][0]);
    const writes = p.writes();
    t.set('job-2', 'unknown', at(640, 80));
    told(['job-2'], texts[lang][0]);
    assert.equal(p.writes(), writes, 'the same result again is not read out again');
    t.set('never seen', 'unknown');
    told(['job-2', 'never seen'], texts[lang][1]);
    t.set(7, 'unknown');
    t.set('7', 'unknown'); // The same task.
    told(['job-2', 'never seen', '7'], texts[lang][2]);

    const scenes = t.scenes.length;
    for (const id of ['', null, undefined, NaN, 1.5, {}, [], true]) t.set(id, 'unknown', at(640, 80));
    for (const id of ['job-2', 'other']) for (const state of ['looking', 'waitingApproval', 'acting', 'finished', 'failed', 'userTookOver', 'stopRequested', 'no such state', undefined]) t.set(id, state, at(640, 80));
    t.cursors.userTookOver();
    t.cursors.resume();
    t.cursors.stopRequested();
    t.frame(600_000);
    assert.equal(t.scenes.length, scenes);
    t.cursors.refresh();
    told(['job-2', 'never seen', '7'], texts[lang][2]);
  }
});

test('during user control, an unknown result of a task that is not in the list is told in words only', () => {
  const texts = {
    ko: ['커서 없는 작업 1개 · 결과 모름 1', '커서 없는 작업 2개 · 결과 모름 2'],
    en: ['1 task without a cursor · 1 result unknown', '2 tasks without a cursor · 2 result unknown'],
  };
  // With fewer than six cursors there are free aliases, and the new task still gets none.
  for (const lang of ['ko', 'en']) for (const count of [0, 1, 3, 6]) for (const reduced of [false, true]) {
    const p = page();
    p.lang = lang;
    const t = setup({ view: p.view, reduced });
    for (let n = 0; n < count; n++) t.look(`job-${n}`, 100 + 180 * n, 300);
    if (count) t.look('job-0', 300, 700);
    if (count) t.frame(60); // The user comes in the middle of a move.
    t.cursors.userTookOver();
    const items = t.items();
    const lines = p.lines();
    const cursors = p.tags();
    assert.deepEqual([items.length, lines.length, cursors.length], [count, count, count]);
    const told = (rest, line) => {
      assert.deepEqual(t.items(), [...items, ...rest.map(id => ({ ...WORDS_ONLY(id), state: 'unknown', unknown: false }))]);
      assert.deepEqual(p.lines(), [...lines, line]);
      assert.deepEqual(p.tags(), cursors);
      assert.equal(t.frames.size + t.timers.size, 0);
    };
    t.set('never seen', 'unknown');
    told(['never seen'], texts[lang][0]);
    t.set('never seen', 'unknown', at(640, 80)); // The same task, and its target is not used.
    told(['never seen'], texts[lang][0]);
    t.set('with a target', 'unknown', at(640, 80));
    told(['never seen', 'with a target'], texts[lang][1]);
    t.cursors.resume();
    t.cursors.refresh();
    told(['never seen', 'with a target'], texts[lang][1]);
    t.look('other', 900, 600); // Aliases are given again, and the old target is still not used.
    t.settle();
    for (const id of ['never seen', 'with a target']) assert.deepEqual(t.get(id), { ...WORDS_ONLY(id), state: 'unknown', unknown: false });
  }
});

test('after a stop, an unknown result of a new task leaves the lines of tasks that already ended', () => {
  const texts = {
    ko: '커서 없는 작업 1개 · 결과 모름 1 · 정지 요청됨 1',
    en: '1 task without a cursor · 1 result unknown · 1 stop requested',
  };
  for (const lang of ['ko', 'en']) for (const calls of [['stopRequested'], ['userTookOver', 'stopRequested']]) for (const reduced of [false, true]) {
    const p = page();
    p.lang = lang;
    const t = setup({ view: p.view, reduced });
    for (let n = 0; n < 4; n++) t.look(`job-${n}`, 100 + 180 * n, 300);
    t.set('job-1', 'finished');
    t.set('job-2', 'failed');
    t.pass(2000);
    t.settle();
    const ended = () => ['job-1', 'job-2'].map(id => t.get(id)).map(({ state, pair, present }) => [state, pair, present]);
    assert.deepEqual(ended(), [['finished', 1, false], ['failed', 2, false]]);
    const endedLines = p.lines().slice(1, 3);
    for (const call of calls) t.cursors[call]();
    assert.deepEqual(ended(), [['finished', 1, false], ['failed', 2, false]]);
    assert.deepEqual(p.lines().slice(1, 3), endedLines); // They ended before the stop, and still say so.
    const items = t.items();
    const lines = p.lines();
    const cursors = p.tags();
    assert.deepEqual([items.length, lines.length, cursors.length], [4, 4, 2]);
    for (const target of [undefined, at(640, 80)]) { // The second time is the same report with a target.
      t.set('never seen', 'unknown', target);
      assert.deepEqual(t.items(), [...items, WORDS_ONLY('never seen')]);
      assert.deepEqual(p.lines(), [...lines, texts[lang]]);
      assert.deepEqual(p.tags(), cursors);
      assert.equal(t.frames.size + t.timers.size, 0);
    }
  }
});

test('a result that is told only after a stop leaves every cursor at its size and place, in any window', () => {
  let seed = 31;
  const random = n => { seed = (seed * 48271) % 2147483647; return seed % n; };
  for (let round = 0; round < 300; round++) {
    const t = setup({ text: [16, 20, 32, 48][random(4)] });
    const count = 1 + random(7);
    for (let n = 0; n < 2 * count; n++) t.look(`job-${n % count}`, random(1281), random(821));
    t.frame(random(500));
    t.cursors.stopRequested();
    t.areas = random(5) ? [{ x: random(1280), y: random(820), width: random(400), height: random(200) }] : null;
    t.bounds = { width: 300 + random(1200), height: 250 + random(700) };
    t.text = [16, 20, 32, 48][random(4)];
    t.cursors.refresh();
    const before = t.items();
    for (let n = 1; n <= 3; n++) {
      t.set(`late-${n}`, 'unknown', at(random(300), random(250)));
      assert.deepEqual(t.items(), [...before, ...['late-1', 'late-2', 'late-3'].slice(0, n).map(WORDS_ONLY)], `round ${round}`);
      assert.equal(t.frames.size + t.timers.size, 0);
    }
  }
});

test('random areas, windows, results and calls never move what is fixed', () => {
  let seed = 23;
  const random = n => { seed = (seed * 48271) % 2147483647; return seed % n; };
  const area = () => ({ x: random(1280), y: random(820), width: random(400), height: random(200) });
  const world = t => {
    t.areas = random(5) ? Array.from({ length: random(4) }, area) : null;
    t.bounds = random(4) ? { width: 1280, height: 820 } : { width: 300 + random(1200), height: 250 + random(700) };
    t.text = [16, 20, 32, 48][random(4)];
  };
  for (let round = 0; round < 1500; round++) {
    const t = setup();
    const count = 1 + random(7);
    for (let n = 0; n < 2 * count; n++) t.look(`job-${n % count}`, random(1281), random(821));
    if (random(2)) t.set(`job-${random(count)}`, 'unknown');
    t.frame(random(500));
    for (const call of random(3) ? [CALLS[random(2)]] : ['userTookOver', 'stopRequested']) {
      world(t);
      const bodies = places(t);
      t.cursors[call]();
      const still = fixed(t);
      assert.deepEqual(places(t), bodies);
      for (let n = 0; n < 6; n++) {
        world(t);
        if (random(3)) t.cursors.refresh(); else t.set(`job-${random(count)}`, 'unknown', at(random(300), random(250)));
        t.frame(random(400));
        assert.deepEqual(fixed(t), still, `round ${round} ${call}`);
      }
      t.cursors.refresh();
      checkFixed(t, `round ${round} ${call}`);
    }
    const still = fixed(t);
    const free = new Set();
    t.cursors.resume(); // Does nothing after a stop.
    const resumed = t.items().every(item => item.state !== 'stopRequested');
    for (let n = 0; n < 6; n++) {
      world(t);
      const id = `job-${random(count)}`;
      if (random(3)) t.cursors.refresh();
      else {
        t.look(id, random(300), random(250));
        if (resumed && t.bounds.height >= 250) free.add(id);
      }
      t.frame(random(400));
      const now = fixed(t);
      still.forEach((item, m) => { if (!free.has(item.id)) assert.deepEqual(now[m], item, `round ${round} resumed`); });
    }
  }
});

// ---- Larger text

const WINDOWS = { wide: [1280, 820], edge: [1024, 768], middle: [800, 600], low: [640, 410], phone: [390, 844] };

test('the tag has one of four sizes, and only the text size and the window decide which', () => {
  const size = (text, width, height, areas) => {
    const t = setup({ width, height, text, areas });
    t.look('a', 100, 100);
    return t.get('a').size;
  };
  for (const [text, width, height, expected] of [
    [13, 1280, 820, 'small'], [16, 1280, 820, 'small'], [16, 390, 844, 'small'],
    [16.01, 1280, 820, 'medium'], [31.99, 1280, 820, 'medium'], [32, 1280, 820, 'large'], [48, 1280, 820, 'large'], [96, 1280, 820, 'large'],
    [32, 1024, 768, 'large'], [32, 1023, 768, 'medium'], [32, 1024, 767, 'medium'], [48, 1023, 900, 'medium'],
    [16.01, 480, 844, 'medium'], [16.01, 479, 844, 'narrow'], [48, 480, 844, 'medium'], [48, 479, 844, 'narrow'],
    ...[NaN, undefined, null, '32px', 0, -32].map(wrong => [wrong, 1280, 820, 'small']),
  ]) assert.equal(size(text, width, height), expected, `${text} ${width}x${height}`);
  for (const height of [0, 160, 292, 600]) assert.equal(size(32, 1280, 820, [{ x: 0, y: 820 - height, width: 400, height }]), 'large');
  const t = setup({ text: 32 });
  t.view.textSize = () => { throw new Error('broken'); };
  t.look('a', 100, 100);
  assert.deepEqual([t.get('a').size, t.get('a').shown], ['small', true]);
});

test('larger tags stay on screen, apart and beside their cursor: 1, 3 and 6 cursors in every window', () => {
  for (const [name, [width, height]] of Object.entries(WINDOWS)) {
    for (const text of [16, 20, 32, 48]) {
      for (const count of [1, 3, 6]) {
        for (const [x, y] of [[width / 2, height / 3], [20, 20], [width - 20, 20], [width / 2, height - 20], [0, 0], [width, height]]) {
          const t = setup({ width, height, text, areas: [{ x: width - 200, y: height - 120, width: 200, height: 120 }] });
          for (let n = 0; n < count; n++) t.look(`job-${n}`, x, y);
          check(t, `${name} ${text} ${count}`);
          for (const item of t.items()) if (!item.shown) assert.ok(item.hidden, `${name} ${text}: hidden without a word`);
        }
        if (count === 1) {
          const t = setup({ width, height, text });
          t.look('a', width / 4, height / 2);
          const { tag, shown, line, size, side } = t.get('a');
          assert.ok(shown);
          if (side === 0) assert.deepEqual([tag, line], [at(width / 4 + 18, height / 2 - TAGS[size].height / 2), null]); // Beside it: no line.
        }
      }
    }
  }
  const t = setup({ text: 48 });
  for (let n = 0; n < 6; n++) t.look(`job-${n}`, 640, 400);
  assert.equal(t.shown().length, 6); // One target, large window, largest text: all of them.
});

test('new text or window sizes change the tags at once and never cover anything on the way', () => {
  const areas = [{ x: 900, y: 640, width: 380, height: 180 }];
  const t = setup({ areas });
  const points = [at(300, 300), at(300, 300), at(1200, 200), at(700, 600), at(60, 780), at(880, 500)];
  points.forEach((p, n) => t.look(`job-${n}`, p.x, p.y));
  for (const [text, width, height] of [[20, 1280, 820], [32, 1280, 820], [32, 1000, 820], [16, 1000, 820], [48, 1280, 820], [16, 1280, 820]]) {
    Object.assign(t, { text, bounds: { width, height } });
    const before = places(t);
    t.cursors.refresh();
    assert.equal(t.frames.size, 0, `${text}: a tag at rest slides`);
    assert.deepEqual(places(t), before);
    assert.equal(new Set(t.items().map(item => item.size)).size, 1);
    check(t, `${text} ${width}`);
  }
  const one = setup();
  one.look('a', 300, 300);
  for (const [text, size] of [[20, 'medium'], [32, 'large'], [16, 'small']]) {
    one.text = text;
    one.cursors.refresh();
    const { tag, line } = one.get('a');
    assert.deepEqual([tag, line], [at(318, 300 - TAGS[size].height / 2), null]); // Beside its cursor again.
  }
  for (const [x, to] of [[100, 1000], [1000, 100]]) {
    const u = setup();
    u.look('a', x, 300);
    u.look('a', to, 320);
    u.frame(200);
    const before = u.get('a');
    u.text = 32;
    u.cursors.refresh();
    const after = u.get('a');
    assert.deepEqual([after.x, after.y, after.moving, after.size], [before.x, before.y, true, 'large']);
    const end = item => (item.side === 0 ? tagOf(item).x : tagOf(item).x + tagOf(item).width);
    if (before.side === 0 || before.side === 1) assert.ok(Math.abs(end(after) - end(before)) < 1e-6, 'the end next to the cursor jumps');
    assert.ok(Math.abs(tagOf(after).y + 40 - tagOf(before).y - 22) < 1e-6);
    const path = u.track('a');
    for (let n = 1; n < path.length; n++) assert.ok(distance(path[n].tag, path[n - 1].tag) < 65);
    assert.deepEqual([path.at(-1).x, path.at(-1).y, path.at(-1).shown], [to, 320, true]);
  }
});

test('after a stop or user control neither the text nor the window changes the size or the place of a tag', () => {
  for (const call of CALLS) {
    for (const [first, later] of [[16, 48], [48, 16], [20, 32]]) {
      const t = crossing(200, { text: first });
      const { size } = t.get('job-0');
      t.text = later; // Not even inside the call: it changes places, not sizes.
      t.cursors[call]();
      const still = fixed(t);
      assert.ok(still.every(item => item.size === size));
      for (const [text, width, height] of [[later, 1280, 820], [48, 900, 600], [20, 420, 820], [first, 1280, 820]]) {
        Object.assign(t, { text, bounds: { width, height } });
        t.cursors.refresh();
        assert.deepEqual(fixed(t), still, `${call} ${text} ${width}`);
        checkFixed(t, `${call} ${text} ${width}`);
      }
    }
  }
  const t = setup();
  t.look('a', 300, 300);
  t.look('b', 700, 500);
  t.cursors.userTookOver();
  t.text = 32;
  t.cursors.resume();
  t.cursors.refresh();
  const still = fixed(t);
  assert.deepEqual(still.map(item => item.size), ['small', 'small']);
  t.look('a', 300, 480); // Only the task with a new target has the new size, and goes around the old tag.
  t.settle();
  assert.deepEqual([t.get('a').size, fixed(t)[1]], ['large', still[1]]);
  check(t);
  t.cursors.stopRequested();
  assert.deepEqual(t.items().map(item => item.size), ['large', 'small']);
  checkFixed(t, 'stop after resume');
});

test('random text sizes, windows and moves: nothing is covered in any frame', () => {
  let seed = 41;
  const random = n => { seed = (seed * 48271) % 2147483647; return seed % n; };
  for (let round = 0; round < 400; round++) {
    const t = setup();
    for (let n = 0; n < 12; n++) {
      if (!random(3)) {
        const [width, height] = Object.values(WINDOWS)[random(5)];
        const tall = random(height / 2);
        Object.assign(t, { text: [16, 20, 32, 48][random(4)], bounds: { width, height }, areas: [{ x: 0, y: height - tall, width, height: tall }] });
        t.cursors.refresh();
      }
      t.look(`job-${random(6)}`, random(t.bounds.width), random(t.bounds.height));
      check(t, `round ${round}`);
      for (let m = random(8); m; m--) { t.frame(random(90)); check(t, `round ${round}`); }
    }
    t.settle();
    check(t, `round ${round} rest`);
    for (const item of t.items()) assert.equal(item.shown, !item.hidden);
    assert.equal(new Set(t.items().map(item => item.size)).size, 1);
  }
});

test('the whole alias and state are always written: in the tag, or in the list if there is no room', () => {
  for (const lang of ['ko', 'en']) {
    const { label, hidden } = VALUES.text[lang];
    for (const [text, width, height, size] of [[16, 1280, 820, 'small'], [20, 1280, 820, 'medium'], [48, 390, 844, 'narrow'], [48, 1280, 820, 'large']]) {
      const p = page();
      const t = setup({ view: p.view });
      Object.assign(p, { lang, fontSize: `${text}px` });
      Object.assign(p.layer, { clientWidth: width, clientHeight: height });
      t.look('a', 40, 100);
      assert.equal(p.all().find(n => n.className === 'agent-cursor-tag').dataset.size, size);
      const [name] = p.all().filter(n => n.className === 'agent-cursor-name');
      const words = () => name.children.map(n => n.textContent);
      const dot = size === 'narrow' ? '' : ' · '; // On its own line it needs no dot.
      assert.deepEqual(words(), ['Koala', `${dot}${label.looking}`, '']);
      p.keep = [{ isConnected: true, getBoundingClientRect: () => ({ left: 0, top: 0, width, height }) }];
      t.cursors.refresh();
      assert.deepEqual([p.tags(), p.lines()], [[], [`Koala · ${label.looking} · ${hidden}`]]);
      p.keep = [];
      t.cursors.refresh();
      t.set('a', 'unknown');
      t.cursors.stopRequested();
      assert.deepEqual(words(), ['Koala', `${dot}${label.stopRequested}`, label.unknown]);
    }
  }
  assert.doesNotMatch(css, /ellipsis|line-clamp|font-stretch|letter-spacing: -|overflow-wrap|word-break/);
  assert.match(css, /\[data-size="narrow"\] \.agent-cursor-state \{ display: block; \}/);
  const FONT = { medium: [19.5, 27], narrow: [19.5, 27], large: [26, 36] };
  for (const [size, { width, height, line, step, column, away }] of Object.entries(VALUES.largerTag)) {
    const [font, row] = FONT[size];
    assert.ok(css.includes(`[data-size="${size}"] { width: ${width}px; height: ${height}px; font-size: ${font}px; line-height: ${row}px; }`), size);
    const rows = size === 'narrow' ? 2 : 1; // One more for an unknown result.
    assert.deepEqual([line, height, step, column, away], [rows * row + 8, (rows + 1) * row + 8, height + 4, width + 4, 18]);
  }
});

// ---- The page part

function page() {
  let writes = 0;
  const node = name => ({
    name, children: [], dataset: {}, attributes: {}, parent: null, text: '', isConnected: true, className: '', hidden: false,
    style: { setProperty(key, value) { this[key] = value; } },
    clientWidth: 1280, clientHeight: 820,
    getBoundingClientRect: () => ({ left: 0, top: 0, width: 1280, height: 820 }),
    get textContent() { return this.text + this.children.map(child => child.textContent).join(''); },
    set textContent(value) { writes++; this.children = []; this.text = String(value); },
    set innerHTML(value) { throw new Error('HTML is not allowed'); },
    addEventListener() { throw new Error('no handlers'); },
    setAttribute(key, value) { this.attributes[key] = String(value); },
    append(...items) { for (const item of items) this.insertBefore(item, null); },
    insertBefore(item, next) {
      assert.equal(typeof item, 'object');
      item.remove();
      item.parent = this;
      this.children.splice(next ? this.children.indexOf(next) : this.children.length, 0, item);
    },
    replaceChildren(...items) { for (const child of [...this.children]) child.remove(); this.append(...items); },
    remove() { if (this.parent) this.parent.children = this.parent.children.filter(child => child !== this); this.parent = null; },
  });
  const document = { createElement: name => Object.assign(node(name), { ownerDocument: document }), createElementNS: (_, name) => document.createElement(name) };
  const p = { layer: document.createElement('div'), list: document.createElement('ul'), lang: 'ko', fontSize: '16px', keep: [], writes: () => writes };
  document.documentElement = document.createElement('html');
  document.defaultView = { getComputedStyle: node => { assert.equal(node, document.documentElement); return { fontSize: p.fontSize }; } };
  p.all = (from = p.layer) => [from, ...from.children.flatMap(child => p.all(child))];
  p.lines = () => p.list.children.map(line => line.textContent);
  p.tags = () => p.all().filter(n => n.className === 'agent-cursor' && !n.hidden).map(n => n.textContent);
  p.view = load().createAgentCursorView({ layer: p.layer, list: p.list, lang: () => p.lang, keepClear: () => p.keep });
  return p;
}

test('alias and state are text in both languages; the layer is hidden from readers, focus and clicks', () => {
  const p = page();
  const t = setup({ view: p.view });
  t.look('<img src=x>', 100, 100);
  t.look('secret-task', 300, 300);
  assert.equal(p.layer.attributes['aria-hidden'], 'true');
  assert.equal(p.list.attributes['aria-live'], 'polite');
  for (const [lang, line, tag] of [['ko', 'Zebra · 화면을 보고 있습니다.', 'Zebra · 보는 중'], ['en', 'Zebra · Looking at the screen.', 'Zebra · Looking'], ['ko', 'Zebra · 화면을 보고 있습니다.', 'Zebra · 보는 중'], ['<b>', 'Zebra · Looking at the screen.', 'Zebra · Looking']]) {
    p.lang = lang;
    t.cursors.refresh();
    assert.equal(p.lines()[1], line);
    assert.equal(p.tags()[1], tag);
  }
  const everything = [...p.all(), ...p.all(p.list)];
  assert.doesNotMatch(JSON.stringify(everything.map(n => [n.textContent, n.dataset, n.attributes])), /img src|secret-task/);
  assert.ok(everything.every(n => !['button', 'a', 'input', 'title'].includes(n.name) && n.attributes.tabindex === undefined && n.attributes.role === undefined));
  assert.ok(p.list.children.every(line => line.attributes['aria-atomic'] === 'true')); // The alias is read with its state.
});

test('the list says which cursors are hidden, why all are, and what tasks without a cursor do', () => {
  const p = page();
  p.lang = 'en';
  const t = setup({ view: p.view });
  for (let n = 1; n <= 8; n++) t.look(`job-${n}`, 100 + n * 100, 400);
  t.set('job-8', 'waitingApproval');
  assert.equal(p.lines().at(-1), '2 tasks without a cursor · 1 looking · 1 needs approval');
  p.lang = 'ko';
  p.keep = [{ isConnected: true, getBoundingClientRect: () => ({ left: 190, top: 390, width: 20, height: 20 }) }];
  t.cursors.refresh();
  assert.equal(p.lines()[0], 'Koala · 보는 중 · 커서 숨김');
  assert.equal(p.tags().length, 5);
  assert.equal(p.lines().at(-1), '커서 없는 작업 2개 · 보는 중 1 · 승인 대기 1');
  p.keep = null;
  t.cursors.refresh();
  assert.equal(p.lines()[0], '정지 버튼, 승인 화면, 경고를 가릴 수 있어 자동 커서를 모두 숨겼습니다.');
  assert.equal(p.lines()[2], 'Zebra · 보는 중 · 커서 숨김');
  assert.equal(p.tags().length, 0);
  p.keep = [];
  t.cursors.refresh();
  assert.equal(p.lines()[0], 'Koala · 화면을 보고 있습니다.');
  t.set('job-8', 'unknown');
  t.cursors.stopRequested();
  assert.equal(p.lines().at(-1), '커서 없는 작업 2개 · 결과 모름 1 · 정지 요청됨 2');
});

test('moves are not read out, and an unknown result stays in words after a stop', () => {
  const p = page();
  p.lang = 'en';
  const t = setup({ view: p.view });
  t.look('a', 100, 100);
  t.look('a', 900, 600);
  const before = p.writes();
  const seen = new Set();
  const [body] = p.all().filter(n => n.name === 'svg');
  while (t.frames.size) { t.frame(); seen.add(body.style.transform); }
  assert.equal(p.writes(), before);
  assert.ok(seen.size > 10);
  assert.equal([...seen].at(-1), 'translate(884px, 584px)');
  t.set('a', 'unknown');
  assert.equal(p.lines()[0], 'Koala · The result could not be confirmed. Check the app you were working in.');
  t.cursors.stopRequested();
  assert.equal(p.lines()[0], 'Koala · Stop was requested. Whether it has stopped is not confirmed yet. The result could not be confirmed. Check the app you were working in.');
  assert.deepEqual(p.tags(), ['Koala · Stop requestedResult unknown']); // Two lines.
});

test('the shapes differ without colour, and input is drawn on top', () => {
  const p = page();
  const t = setup({ view: p.view });
  const drawing = svg => JSON.stringify(p.all(svg).map(n => n.attributes));
  const seen = new Set();
  const states = ['looking', 'waitingApproval', 'acting', 'unknown', 'finished', 'failed']; // One task each.
  states.forEach((state, n) => { t.look(state, 100 + 200 * n, 300); t.set(state, state); });
  for (const svg of p.all().filter(n => n.name === 'svg')) seen.add(drawing(svg));
  assert.equal(seen.size, 6);
  const first = p.all().find(n => n.name === 'svg');
  t.cursors.userTookOver(); seen.add(drawing(first));
  t.cursors.stopRequested(); seen.add(drawing(first));
  assert.equal(seen.size, 8);

  const q = page();
  const u = setup({ view: q.view });
  for (const id of ['a', 'b', 'c']) u.look(id, 300, 300);
  u.set('a', 'acting');
  u.look('b', 600, 600);
  assert.deepEqual(q.all().filter(n => n.className === 'agent-cursor').map(n => n.style.zIndex), [4, 1, 2]);
});

test('of cursors that lie on each other at rest, an unknown result is drawn over the others and under input', () => {
  const p = page();
  const t = setup({ view: p.view });
  const order = () => p.all().filter(n => n.className === 'agent-cursor').map(n => n.style.zIndex);
  for (const id of ['a', 'b', 'c', 'd']) t.look(id, 300, 300);
  t.set('b', 'unknown');
  t.set('a', 'acting');
  t.set('d', 'unknown', at(600, 600)); // On its way it is under all that rest.
  let [input, unknown, resting, moving] = order();
  assert.ok(input > unknown && unknown > resting && resting > moving, `${order()}`);
  t.settle();
  t.cursors.stopRequested(); // 'Stop requested' and 'result unknown' together still count as unknown.
  [input, unknown, resting, moving] = order();
  assert.ok(unknown === moving && unknown > input && input === resting, `${order()}`);
  t.set('c', 'unknown');
  assert.equal(order()[2], unknown);
  assert.equal(t.shown().length, 4);
});

test('an ended cursor leaves nothing in the layer, and its line leaves with its alias', () => {
  const p = page();
  const t = setup({ view: p.view });
  t.look('a', 300, 300);
  t.look('b', 300, 300);
  const each = p.layer.children.length / 2;
  t.set('a', 'finished');
  t.pass(2000); t.settle();
  assert.equal(p.layer.children.length, each);
  assert.equal(p.lines()[0], 'Koala · 작업이 끝났습니다. 결과는 작업 화면에서 확인하세요.');
  for (let n = 0; n < 5; n++) t.look(`next-${n}`, 300, 300);
  assert.equal(p.list.children.length, 6);
  assert.equal(p.lines().filter(line => line.startsWith('Koala')).length, 1);
  assert.ok(!p.lines().some(line => line.includes('끝났')));
});

test('the page part measures the layer and the protected elements, and says when it cannot', () => {
  const p = page();
  const box = (left, top, width, height, isConnected = true) => ({ isConnected, getBoundingClientRect: () => ({ left, top, width, height }) });
  p.layer.getBoundingClientRect = () => ({ left: 5, top: 10 });
  p.keep = [box(600, 20, 300, 200), box(0, 0, 0, 0)];
  assert.deepEqual(plain(p.view.bounds()), { width: 1280, height: 820 });
  assert.equal(p.view.textSize(), 16);
  p.fontSize = '32.5px';
  assert.equal(p.view.textSize(), 32.5);
  assert.deepEqual(plain(p.view.avoid()), [{ x: 595, y: 10, width: 300, height: 200 }]); // One that is not shown covers nothing.
  p.keep = [box(600, 20, 300, 200, false)];
  assert.equal(p.view.avoid(), null);
  p.keep = [null];
  assert.throws(() => p.view.avoid());
});

// ---- Words, colours and limits

test('every state has its own words, and none of them claims a success or leaks an internal word', () => {
  const states = ['looking', 'waitingApproval', 'acting', 'unknown', 'finished', 'failed', 'userTookOver', 'stopRequested'];
  assert.deepEqual(Object.keys(VALUES.shapes).sort(), [...states].sort());
  for (const lang of ['ko', 'en']) {
    const { label, sentence, hidden, allHidden } = VALUES.text[lang];
    for (const words of [label, sentence]) {
      assert.deepEqual(Object.keys(words).sort(), [...states].sort());
      assert.equal(new Set(Object.values(words)).size, states.length);
    }
    const all = [...Object.values(label), ...Object.values(sentence), hidden, allHidden].join('\n');
    assert.doesNotMatch(all, /실패|오류|no_data|멈췄습니다|정지됨|정지 완료|재개|계속하기|성공|완료|error|failed|resume|success|^stopped/im);
  }
  assert.equal(new Set(VALUES.pairs.map(([alias]) => alias)).size, 6);
  assert.equal(new Set(VALUES.pairs.map(([alias]) => alias[0])).size, 6);
});

const luminance = hex => {
  const [r, g, b] = [1, 3, 5].map(n => parseInt(hex.slice(n, n + 2), 16) / 255).map(v => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const contrast = (a, b) => { const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x); return (hi + 0.05) / (lo + 0.05); };
test('tag text has 4.5:1, and every colour 3:1 on its outline and on the page, light and dark', () => {
  const themes = css.split('@media (prefers-color-scheme: dark)').map(part => Object.fromEntries([...part.matchAll(/--([\w-]+):\s*(#[0-9a-f]{6})/g)].map(m => [m[1], m[2]])));
  const pages = [['#ffffff', '#f4f7fc', '#e5eeff'], ['#142743', '#0b182b', '#15294b']];
  assert.equal(themes.length, 2);
  for (const [n, theme] of themes.entries()) {
    const colours = VALUES.pairs.map(([, colour]) => theme[colour]);
    assert.equal(new Set(colours).size, 6);
    for (const colour of colours) {
      assert.ok(contrast(colour, theme.o1) >= 4.5, colour);
      for (const background of pages[n]) assert.ok(contrast(colour, background) >= 3, `${colour} ${background}`);
    }
  }
  for (const [, colour] of VALUES.pairs) assert.ok(css.includes(`[data-color="${colour}"] { --id: var(--${colour}); }`));
  assert.ok(css.includes('forced-colors: active') && css.includes('prefers-contrast: more'));
});

test('the layer lets clicks through, and no style moves anything by itself', () => {
  assert.match(css, /\.agent-cursors, \.agent-cursors \* \{ pointer-events: none; \}/);
  assert.doesNotMatch(css, /transition|animation|@keyframes|scroll-behavior|url\(|@import|pointer-events:(?!\s*none)|cursor:/);
  assert.match(css, /\.agent-cursor-tag \{ width: 176px; height: 44px;/); // The same room as in the script.
  assert.deepEqual([VALUES.tag.width, VALUES.tag.height, VALUES.body], [176, 44, 32]);
});

test('the module has no input, network, storage or page access of its own', () => {
  const uses = /fetch|XMLHttpRequest|WebSocket|EventSource|sendBeacon|Storage|indexedDB|cookie|clipboard|console|location|history|navigator|\bwindow\b|globalThis|innerHTML|outerHTML|insertAdjacent|dispatchEvent|addEventListener|\.on[a-z]+ =|\.click\(|\.focus\(|__TAURI|import\b|eval|Function\(|https?:/;
  assert.doesNotMatch(script.replaceAll('in a low window', '').replace("'http://www.w3.org/2000/svg'", ''), uses);
});
