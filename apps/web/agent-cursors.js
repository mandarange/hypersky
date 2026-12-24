'use strict';

// Shows where each task is on the screen. It is a picture only: it sends no input, approves nothing,
// returns nothing, and does not know whether a stop worked. Colours are at the top of agent-cursors.css.
const AGENT_CURSORS = Object.freeze({
  // One alias for one colour. Their number is also the most cursors shown at once.
  pairs: [['Koala', 'blue'], ['Zebra', 'teal'], ['Moose', 'violet'], ['Heron', 'olive'], ['Bison', 'magenta'], ['Camel', 'slate']],
  moveMs: distance => Math.min(600, Math.max(180, 120 + 14 * Math.sqrt(distance))),
  blinkMs: 80, // Reduced motion: out at the old place, then in at the new one.
  lingerMs: 2000,
  leaveMs: 160,
  minHeight: 300, // At this height or less there is no room for name tags.
  body: 32,
  // The tag keeps room for the longest text on two lines, so new words never move it.
  tag: { width: 176, height: 44, away: 18, step: 48, column: 180, line: 26 },
  // The same room when the app has larger text. With little width the state goes below the alias.
  largerTag: {
    medium: { width: 244, height: 62, away: 18, step: 66, column: 248, line: 35 },
    narrow: { width: 172, height: 89, away: 18, step: 93, column: 176, line: 62 },
    large: { width: 312, height: 80, away: 18, step: 84, column: 316, line: 44 },
  },
  gap: { edge: 8, area: 8, tag: 4, body: 2, outline: 2, line: 2 },
  ring: {
    closed: 'M0 -11.5L11.5 0L0 11.5L-11.5 0Z',
    open: 'M3.1 -8.4L8.4 -3.1M8.4 3.1L3.1 8.4M-3.1 8.4L-8.4 3.1M-8.4 -3.1L-3.1 -8.4',
  },
  shapes: {
    looking: { ring: 'closed', dot: [0, 0, 3] },
    waitingApproval: { ring: 'open', dot: [0, 0, 3] },
    acting: { ring: 'closed', full: true, dot: [0, 0, 3] },
    unknown: { ring: 'open', mark: 'M-2.6 -2.6C-2.6 -6.2 2.8 -6.2 2.8 -2.8C2.8 -.8 0 -.8 0 1.6', dot: [0, 5, 1.4] },
    finished: { ring: 'closed' },
    failed: { ring: 'closed', mark: 'M-3.2 0H3.2' },
    userTookOver: { ring: 'closed', mark: 'M-2.3 -3V3M2.3 -3V3' },
    stopRequested: { ring: 'open', mark: 'M-3.2 -2.2H3.2M-3.2 2.2H3.2' },
  },
  text: {
    ko: {
      label: {
        looking: '보는 중', waitingApproval: '승인 대기', acting: '입력 중', unknown: '결과 모름',
        finished: '끝남', failed: '끝내지 못함', userTookOver: '직접 조작해 멈춤', stopRequested: '정지 요청됨',
      },
      sentence: {
        looking: '화면을 보고 있습니다.',
        waitingApproval: '승인을 기다립니다.',
        acting: '입력을 보내고 있습니다.',
        unknown: '결과를 확인할 수 없습니다. 작업하던 앱을 직접 확인하세요.',
        finished: '작업이 끝났습니다. 결과는 작업 화면에서 확인하세요.',
        failed: '작업을 끝내지 못했습니다.',
        userTookOver: '마우스나 키보드 사용이 감지되어 작업이 이어지지 않습니다.',
        stopRequested: '정지를 요청했습니다. 멈췄는지는 아직 확인되지 않았습니다.',
      },
      hidden: '커서 숨김',
      allHidden: '정지 버튼, 승인 화면, 경고를 가릴 수 있어 자동 커서를 모두 숨겼습니다.',
      without: count => `커서 없는 작업 ${count}개`,
      count: (label, count) => `${label} ${count}`,
    },
    en: {
      label: {
        looking: 'Looking', waitingApproval: 'Needs approval', acting: 'Sending input', unknown: 'Result unknown',
        finished: 'Ended', failed: 'Not finished', userTookOver: 'You took over', stopRequested: 'Stop requested',
      },
      sentence: {
        looking: 'Looking at the screen.',
        waitingApproval: 'Waiting for your approval.',
        acting: 'Sending input.',
        unknown: 'The result could not be confirmed. Check the app you were working in.',
        finished: 'The task ended. See the task screen for the result.',
        failed: 'The task was not finished.',
        userTookOver: 'The task will not continue because mouse or keyboard use was detected.',
        stopRequested: 'Stop was requested. Whether it has stopped is not confirmed yet.',
      },
      hidden: 'Cursor hidden',
      allHidden: 'All automatic cursors are hidden because they might cover the stop button, an approval, or a warning.',
      without: count => `${count} ${count === 1 ? 'task' : 'tasks'} without a cursor`,
      count: (label, count) => `${count} ${label[0].toLowerCase()}${label.slice(1)}`,
    },
  },
});

// `view` is { bounds(), avoid(), textSize(), draw(scene) }. Call refresh() after a new size, text size,
// language or protected area.
function createAgentCursors({ view, clock, requestFrame, cancelFrame, reducedMotion }) {
  const { gap: GAP, body: BODY, pairs } = AGENT_CURSORS;
  const TAGS = { small: AGENT_CURSORS.tag, ...AGENT_CURSORS.largerTag };
  const REPORTED = ['looking', 'waitingApproval', 'acting', 'unknown', 'finished', 'failed'];
  const jobs = new Map(); // In the order in which the tasks started.
  let stopped = false;
  let takenOver = false;
  let pending = null;
  let reading;
  let size = 'small'; // The last one that could be measured.
  let time = 0;

  const attempt = (run, otherwise) => { try { return run(); } catch { return otherwise; } };
  const ended = state => state === 'finished' || state === 'failed';
  const same = (a, b) => a.x === b.x && a.y === b.y;
  const distance = (a, b) => Math.hypot(a.x - b.x, a.y - b.y);
  const clamp = (value, low, high) => Math.max(low, Math.min(high, value));
  const near = (a, b, gap) => a.x < b.x + b.width + gap && b.x < a.x + a.width + gap && a.y < b.y + b.height + gap && b.y < a.y + a.height + gap;
  const bodyAt = p => ({ x: p.x - BODY / 2, y: p.y - BODY / 2, width: BODY, height: BODY });
  const tagAt = (p, { size }) => ({ x: p.x, y: p.y, width: TAGS[size].width, height: TAGS[size].height });
  const within = (rect, bounds, gap) => rect.x >= gap && rect.y >= gap && rect.x + rect.width <= bounds.width - gap && rect.y + rect.height <= bounds.height - gap;
  const inside = (p, bounds) => p.x >= 0 && p.y >= 0 && p.x <= bounds.width && p.y <= bounds.height;

  // Only time that went forward counts: a clock that goes back, or is broken, moves nothing.
  function tick() {
    const next = attempt(() => clock.now());
    if (!Number.isFinite(next)) return;
    if (next > reading) time += next - reading;
    reading = next;
  }

  // Only the text size and the whole size decide. A protected area that grows does not change the tags.
  function sizeFor({ width, height }) {
    const text = attempt(() => view.textSize());
    if (!(text > 16)) return 'small';
    if (text >= 32 && width >= 1024 && height >= 768) return 'large';
    return width < 480 ? 'narrow' : 'medium';
  }

  // What must stay uncovered. A missing or wrong part is null, and then every cursor is hidden.
  function look() {
    const bounds = attempt(() => {
      const { width, height } = view.bounds();
      return Number.isFinite(width) && Number.isFinite(height) && width > 0 && height > 0 ? { width, height } : null;
    }, null);
    const areas = attempt(() => {
      const list = view.avoid();
      if (!Array.isArray(list)) return null;
      const copy = Array.from(list, ({ x, y, width, height }) => ({ x, y, width, height }));
      return copy.every(r => Object.values(r).every(Number.isFinite) && r.width >= 0 && r.height >= 0) ? copy : null;
    }, null);
    if (bounds) size = sizeFor(bounds);
    return { bounds, areas, clear: Boolean(bounds && areas && bounds.height > AGENT_CURSORS.minHeight) };
  }

  // ---- Movement

  function go(job, to, tagTo) {
    const body = distance(job.at, to);
    const length = body || distance(job.tag, tagTo);
    if (!length && opacity(job) === 1) { job.move = null; return; } // Back to the place it never left.
    const move = { from: job.at, to, tagFrom: job.tag, tagTo, length, body: body > 0, start: time, carry: 0 };
    if (attempt(() => reducedMotion(), true)) {
      move.blink = true;
      move.ms = 2 * AGENT_CURSORS.blinkMs;
      move.start -= (1 - opacity(job)) * AGENT_CURSORS.blinkMs; // A new target during a blink goes on from there.
    } else {
      move.ms = AGENT_CURSORS.moveMs(length);
      // Keep the speed towards the new target. Up to 2.5 lengths, the curve neither turns back nor passes it.
      const speed = body ? (job.speed.x * (to.x - job.at.x) + job.speed.y * (to.y - job.at.y)) / body : 0;
      move.carry = clamp(speed * move.ms, 0, 2.5 * length);
    }
    job.move = move;
  }

  function advance(job) {
    const { move } = job;
    if (!move) return;
    const t = (time - move.start) / move.ms;
    if (t >= 1) {
      Object.assign(job, { at: move.to, tag: move.tagTo, move: null, speed: { x: 0, y: 0 } });
    } else if (move.blink) {
      Object.assign(job, t < 0.5 ? { at: move.from, tag: move.tagFrom } : { at: move.to, tag: move.tagTo });
    } else {
      const { from, to, tagFrom, tagTo, length, carry, ms } = move;
      const way = clamp((length * t ** 3 * (10 - 15 * t + 6 * t * t) + carry * (t - 6 * t ** 3 + 8 * t ** 4 - 3 * t ** 5)) / length, 0, 1);
      const speed = (length * 30 * t * t * (1 - t) ** 2 + carry * (1 - 18 * t * t + 32 * t ** 3 - 15 * t ** 4)) / ms;
      const between = (a, b) => ({ x: a.x + (b.x - a.x) * way, y: a.y + (b.y - a.y) * way });
      job.at = between(from, to);
      job.tag = between(tagFrom, tagTo);
      job.speed = { x: (to.x - from.x) / length * speed, y: (to.y - from.y) / length * speed };
    }
  }

  function opacity({ move, leaving }) {
    if (leaving !== null) return clamp(1 - (time - leaving) / AGENT_CURSORS.leaveMs, 0, 1);
    return move?.blink ? clamp(Math.abs(1 - 2 * (time - move.start) / move.ms), 0, 1) : 1;
  }

  // The visible place becomes the last place. Nothing of the old move is kept.
  function freeze(job) {
    // Its tag may be placed once more, inside this call. A task that was sending input stays the most important one.
    Object.assign(job, { move: null, speed: { x: 0, y: 0 }, fixed: false, input: job.input || job.state === 'acting' });
    if (job.at) Object.assign(job, { goal: job.at, slot: job.tag });
  }

  // ---- Name tags

  const rank = job => (job.state === 'acting' || job.input ? 0 : job.state === 'unknown' || job.unknown ? 1 : 2);

  function* spots({ goal: p, size }, bounds) {
    const { away, width, height, step, column } = TAGS[size];
    for (let n = 0; n < 3; n++) {
      const sides = [p.x + away + n * column, p.x - away - width - n * column];
      for (const x of sides) yield { x, y: p.y - height / 2 };
      for (let dy = step; dy < bounds.height + step; dy += step) {
        for (const y of [p.y - height / 2 + dy, p.y - height / 2 - dy]) for (const x of sides) yield { x, y };
      }
    }
    yield { x: p.x - width / 2, y: p.y + away };
    yield { x: p.x - width / 2, y: p.y - away - height };
  }

  // Where the tag travels to if the last place has no room. The cursor is hidden when it gets there.
  function fallback({ goal: p, size }, bounds) {
    const { away, width, height } = TAGS[size];
    if (!bounds) return { x: p.x + away, y: p.y - height / 2 };
    const x = p.x + away + width + GAP.edge <= bounds.width ? p.x + away : p.x - away - width;
    return {
      x: clamp(x, GAP.edge, Math.max(GAP.edge, bounds.width - width - GAP.edge)),
      y: clamp(p.y - height / 2, GAP.edge, Math.max(GAP.edge, bounds.height - height - GAP.edge)),
    };
  }

  // The end of the tag that is next to the cursor stays where it is.
  function resize(job) {
    const [old, now] = [TAGS[job.size], TAGS[size]];
    if (job.at) {
      const side = clamp((job.at.x - job.tag.x) / old.width, 0, 1);
      job.tag = { x: job.tag.x + side * (old.width - now.width), y: job.tag.y + (old.height - now.height) / 2 };
    }
    Object.assign(job, { size, slot: null });
  }

  function arrange({ bounds, areas, clear }) {
    const cursors = [...jobs.values()].filter(job => job.pair !== null && job.goal);
    // A stop or user control keeps the size too. After resume a fixed tag waits for its new target.
    const resized = stopped || takenOver ? [] : cursors.filter(job => !job.fixed && job.size !== size);
    resized.forEach(resize);
    if (clear) {
      const open = cursors.filter(({ goal }) => inside(goal, bounds) && !areas.some(area => near(bodyAt(goal), area, 0)))
        .sort((a, b) => rank(a) - rank(b));
      const place = keep => {
        const placed = new Map();
        const fits = (spot, job) => {
          const rect = tagAt(spot, job);
          return within(rect, bounds, GAP.edge) && !areas.some(area => near(rect, area, GAP.area))
            && !open.some(({ goal }) => near(rect, bodyAt(goal), GAP.body))
            && ![...placed].some(([other, slot]) => near(rect, tagAt(slot, other), GAP.tag));
        };
        if (keep) for (const job of open) if (job.fixed) placed.set(job, job.slot);
        if (keep) for (const job of open) if (!job.fixed && job.slot && fits(job.slot, job)) placed.set(job, job.slot);
        for (const job of open) {
          if (placed.has(job)) continue;
          if (job.fixed) { placed.set(job, job.slot); continue; }
          for (const spot of spots(job, bounds)) if (fits(spot, job)) { placed.set(job, spot); break; }
        }
        return placed;
      };
      // A tag stays where it is while it fits, unless that would hide input or an unknown result.
      let placed = place(true);
      if (open.some(job => rank(job) < 2 && !placed.has(job))) placed = place(false);
      for (const job of cursors) if (!job.fixed) job.slot = placed.get(job) ?? null;
    }
    for (const job of cursors) {
      const tag = job.slot ?? fallback(job, bounds);
      const end = job.move ? { at: job.move.to, tag: job.move.tagTo } : job;
      if (!job.at) Object.assign(job, { at: job.goal, tag }); // The first place appears without a move.
      else if (same(end.at, job.goal) && same(end.tag, tag) && !resized.includes(job)) continue;
      else if (same(job.at, job.goal) && (stopped || takenOver || !job.shown || resized.includes(job))) Object.assign(job, { tag, move: null });
      else go(job, job.goal, tag);
    }
    // The one choice inside a stop or user control call is made, with or without room. Only a new target ends it.
    if (stopped || takenOver) for (const job of cursors) Object.assign(job, { fixed: true, slot: job.tag });
  }

  // Does the line from the cursor to its tag touch an area? Half of its drawn thickness counts.
  function crosses(p, q, { x, y, width, height }) {
    let from = 0;
    let to = 1;
    for (const [start, way, low, high] of [[p.x, q.x - p.x, x - GAP.line, x + width + GAP.line], [p.y, q.y - p.y, y - GAP.line, y + height + GAP.line]]) {
      if (!way) { if (start < low || start > high) return false; continue; }
      const ends = [(low - start) / way, (high - start) / way];
      from = Math.max(from, Math.min(...ends));
      to = Math.min(to, Math.max(...ends));
    }
    return from <= to;
  }

  // 0: the tag is right of the cursor, 1: left. The line ends at the tag's near edge.
  function link({ at, tag, size }, areas) {
    const { width, height, away, line } = TAGS[size];
    const side = clamp((at.x - tag.x) / width, 0, 1);
    const middle = tag.y + height / 2;
    const beside = Math.abs(middle - at.y) < 0.5 && Math.abs(Math.max(tag.x - at.x, at.x - tag.x - width) - away) < 0.5;
    const end = side === 0 || side === 1 ? { x: tag.x + side * width, y: middle }
      : { x: at.x, y: clamp(at.y, middle - line / 2, middle + line / 2) };
    return { side, line: beside || areas.some(area => crosses(at, end, area)) ? null : end };
  }

  // ---- Drawing

  // Which cursors cover nothing now. Fixed tags can lie on something: then the more important cursor is seen.
  function visible({ bounds, areas, clear }) {
    const seen = new Set();
    if (!clear) return seen;
    const covers = (a, b) => near(tagAt(a.tag, a), tagAt(b.tag, b), GAP.tag) || near(tagAt(a.tag, a), bodyAt(b.at), GAP.body) || near(bodyAt(a.at), tagAt(b.tag, b), GAP.body);
    for (const job of [...jobs.values()].filter(({ at }) => at).sort((a, b) => rank(a) - rank(b))) {
      if (!job.move?.body && !job.slot) continue;
      if (!job.move && [...seen].some(other => !other.move && covers(job, other))) continue;
      if (inside(job.at, bounds) && within(tagAt(job.tag, job), bounds, 0)
        && !areas.some(area => near(tagAt(job.tag, job), area, GAP.outline) || near(bodyAt(job.at), area, 0))) seen.add(job);
    }
    return seen;
  }

  function paint() {
    const scene = look();
    const { areas, clear } = scene;
    arrange(scene);
    const seen = visible(scene);
    const items = [];
    for (const job of jobs.values()) {
      const moving = Boolean(job.move?.body);
      job.shown = seen.has(job);
      // Passing behind something is not news. Resting out of sight is.
      if (!clear || !moving) job.hidden = job.pair !== null && !job.shown && !ended(job.state);
      const item = { id: job.id, pair: job.pair, state: job.state, unknown: job.unknown, hidden: job.hidden, shown: job.shown, present: Boolean(job.at), moving };
      if (job.at) Object.assign(item, { x: job.at.x, y: job.at.y, tag: { ...job.tag }, size: job.size, opacity: opacity(job) }, link(job, areas ?? []));
      items.push(item);
    }
    attempt(() => view.draw({ allHidden: !areas && items.some(item => item.present), items }));
    schedule();
  }

  function schedule() {
    if (stopped || pending || ![...jobs.values()].some(job => job.move || job.leaving !== null)) return;
    const mine = pending = {};
    attempt(() => {
      mine.id = requestFrame(() => {
        if (pending !== mine) return; // It was cancelled, even if the frame still came.
        pending = null;
        attempt(step);
      });
      mine.asked = true;
    });
    if (!mine.asked && pending === mine) pending = null;
  }

  function unschedule() {
    const mine = pending;
    pending = null;
    if (mine) attempt(() => cancelFrame(mine.id));
  }

  function step() {
    tick();
    for (const job of jobs.values()) {
      advance(job);
      if (job.leaving !== null && time - job.leaving >= AGENT_CURSORS.leaveMs) {
        Object.assign(job, { at: null, tag: null, goal: null, slot: null, move: null, leaving: null });
      }
    }
    assign();
    paint();
  }

  // ---- Tasks

  // The first free pair, in the order of the tasks. An ended task keeps its line in the list, and its
  // pair for a retry, until another task needs the pair.
  function assign() {
    if (stopped || takenOver) return;
    for (const job of [...jobs.values()]) {
      if (job.pair !== null || !job.goal || ended(job.state)) continue;
      const owners = pairs.map((_, pair) => [...jobs.values()].find(other => other.pair === pair));
      let pair = owners.findIndex(owner => !owner);
      if (pair < 0) pair = owners.findIndex(owner => ended(owner.state) && !owner.at);
      if (pair < 0) return;
      if (owners[pair]) jobs.delete(owners[pair].id);
      job.pair = pair;
    }
  }

  function linger(job) {
    const mine = job.timer = {};
    attempt(() => {
      mine.id = clock.setTimeout(() => attempt(() => {
        if (stopped || job.timer !== mine) return;
        job.timer = null;
        tick();
        if (job.at) job.leaving = time;
        else if (job.pair === null) jobs.delete(job.id);
        paint();
      }), AGENT_CURSORS.lingerMs);
    });
  }

  function stay(job) {
    const { timer } = job;
    Object.assign(job, { timer: null, leaving: null });
    if (timer) attempt(() => clock.clearTimeout(timer.id));
  }

  function add(id) {
    const job = { id, state: null, unknown: false, pair: null, at: null, tag: null, size, goal: null, slot: null, move: null, speed: { x: 0, y: 0 }, leaving: null, timer: null, fixed: false, input: false, shown: false, hidden: false };
    jobs.set(id, job);
    return job;
  }

  function update({ id: name, state, target }) {
    if (!(typeof name === 'string' && name) && !Number.isSafeInteger(name)) return;
    if (!REPORTED.includes(state)) return;
    const id = String(name);
    let job = jobs.get(id);
    if (stopped) {
      if (state !== 'unknown') return;
      // An unknown result is still told, in words only, also for a task that is not in the list.
      Object.assign(job ?? add(id), { state: 'stopRequested', unknown: true });
      paint();
      return;
    }
    if (job?.state === 'unknown' && state !== 'unknown') return; // It stays. New work has a new id.
    if (takenOver && state !== 'unknown' && !ended(state)) return;
    if (!job && ended(state)) return;
    tick();

    const { bounds } = look();
    const usable = Boolean(target && bounds && Number.isFinite(target.x) && Number.isFinite(target.y) && inside(target, bounds));
    let goal = usable && !takenOver ? { x: target.x, y: target.y } : null;
    if (state === 'acting') {
      // One at a time, and only where the cursor already is.
      if ([...jobs.values()].some(other => other !== job && other.state === 'acting')) return;
      if (job?.move?.body) return;
      if (target != null && !(goal && (!job?.goal || same(goal, job.goal)))) return;
    }
    job ??= add(id);
    if (ended(state)) {
      if (!job.at) goal = null; // A cursor does not appear only to say that it ended.
      if (!ended(job.state)) linger(job);
    } else stay(job);
    // An unknown result during user control does not take the first rank from the cursor that was sending input.
    Object.assign(job, { state, input: takenOver && state === 'unknown' && job.input });
    if (goal) job.fixed = false;
    if (goal && !(job.goal && same(goal, job.goal))) Object.assign(job, { goal, slot: null });
    assign();
    paint();
  }

  function userTookOver() {
    if (stopped || takenOver) return;
    takenOver = true;
    unschedule();
    for (const job of jobs.values()) {
      freeze(job);
      if (job.pair === null) job.goal = null; // Old targets are not used later.
      if (job.state !== 'unknown' && !ended(job.state)) job.state = 'userTookOver';
    }
    paint();
  }

  function stopRequested() {
    if (stopped) return;
    stopped = true;
    unschedule();
    for (const job of jobs.values()) {
      stay(job);
      freeze(job);
      if (ended(job.state) && !job.at) continue; // Its cursor was already gone.
      Object.assign(job, { unknown: job.state === 'unknown', state: 'stopRequested' });
    }
    paint();
  }

  function resume() {
    if (stopped) return;
    takenOver = false;
    for (const job of jobs.values()) job.input = false;
  }

  return Object.freeze({
    update(job) { attempt(() => update(job)); },
    refresh() { attempt(paint); },
    userTookOver() { attempt(userTookOver); },
    // Only lets cursors move again, each to its own new target. It starts no task and brings back no approval.
    resume() { attempt(resume); },
    stopRequested() { attempt(stopRequested); },
  });
}

// Draws into one layer and one text list. keepClear() returns the elements that must stay uncovered,
// or null if one of them cannot be found. They must be above the layer.
function createAgentCursorView({ layer, list, lang, keepClear }) {
  const { pairs, shapes, ring, text } = AGENT_CURSORS;
  const page = layer.ownerDocument;
  const drawn = new Map();
  const rows = new Map();
  layer.setAttribute('aria-hidden', 'true');
  list.setAttribute('aria-live', 'polite');

  const add = (parent, name, className) => {
    const node = page.createElement(name);
    node.className = className;
    parent.append(node);
    return node;
  };
  const shape = (parent, name, className, attributes) => {
    const node = page.createElementNS('http://www.w3.org/2000/svg', name);
    for (const [key, value] of Object.entries({ class: className, ...attributes })) node.setAttribute(key, value);
    parent.append(node);
    return node;
  };
  const words = () => text[lang() === 'ko' ? 'ko' : 'en'];

  function create(item) {
    const line = add(layer, 'div', 'agent-cursor-line');
    const cursor = add(layer, 'div', 'agent-cursor');
    line.dataset.color = cursor.dataset.color = pairs[item.pair][1];
    const body = shape(cursor, 'svg', 'agent-cursor-body', { viewBox: '-16 -16 32 32', width: 32, height: 32 });
    const tag = add(cursor, 'div', 'agent-cursor-tag');
    const name = add(tag, 'div', 'agent-cursor-name');
    const alias = add(name, 'span', 'agent-cursor-alias');
    alias.setAttribute('lang', 'en');
    alias.textContent = pairs[item.pair][0];
    return { line, cursor, body, tag, state: add(name, 'span', 'agent-cursor-state'), more: add(name, 'span', 'agent-cursor-more') };
  }

  function drawBody(node, state) {
    const { ring: kind, full, mark, dot } = shapes[state];
    node.body.replaceChildren();
    shape(node.body, 'path', 'outer', { d: ring.closed });
    shape(node.body, 'path', 'inner', { d: ring.closed });
    shape(node.body, 'path', full ? 'ring full' : 'ring', { d: ring[kind] });
    if (mark) shape(node.body, 'path', 'mark', { d: mark });
    if (dot) shape(node.body, 'circle', full ? 'dot full' : 'dot', { cx: dot[0], cy: dot[1], r: dot[2] });
  }

  function drawCursor(item, node, { label }) {
    const { line, cursor, body, tag } = node;
    cursor.hidden = !item.shown;
    line.hidden = !item.shown || !item.line;
    if (!item.shown) return;
    const state = item.unknown ? 'unknown' : item.state;
    if (node.drawn !== state) { drawBody(node, state); node.drawn = state; }
    const first = item.size === 'narrow' ? label[item.state] : ` · ${label[item.state]}`; // Narrow: on its own line.
    const more = item.unknown ? label.unknown : '';
    if (node.state.textContent !== first) node.state.textContent = first;
    if (node.more.textContent !== more) node.more.textContent = more;
    tag.dataset.size = item.size;
    cursor.dataset.tail = item.side === 0 ? 'left' : item.side === 1 ? 'right' : 'none';
    cursor.style.zIndex = item.state === 'acting' ? 4 : item.moving ? 1 : state === 'unknown' ? 3 : 2;
    cursor.style.opacity = line.style.opacity = item.opacity;
    body.style.transform = `translate(${item.x - 16}px, ${item.y - 16}px)`;
    tag.style.transform = `translate(${item.tag.x}px, ${item.tag.y}px)`;
    tag.style.setProperty('--side', item.side);
    if (item.line) {
      const [dx, dy] = [item.line.x - item.x, item.line.y - item.y];
      line.style.width = `${Math.hypot(dx, dy)}px`;
      line.style.transform = `translate(${item.x}px, ${item.y}px) rotate(${Math.atan2(dy, dx)}rad)`;
    }
  }

  // Only a changed line is written, so that a screen reader does not read moves.
  function drawList({ allHidden, items }, { label, sentence, hidden, allHidden: why, without, count }) {
    const lines = new Map();
    if (allHidden) lines.set('hidden', ['', why]);
    for (const item of items) {
      if (item.pair === null) continue;
      const states = item.unknown ? [item.state, 'unknown'] : [item.state];
      const parts = item.hidden ? [...states.map(state => label[state]), hidden].join(' · ') : states.map(state => sentence[state]).join(' ');
      lines.set(`task ${item.id}`, [pairs[item.pair][0], ` · ${parts}`]);
    }
    const rest = items.filter(item => item.pair === null);
    if (rest.length) {
      const counts = Object.keys(label).map(state => [label[state], rest.filter(item => item.state === state || (state === 'unknown' && item.unknown)).length]);
      lines.set('rest', ['', [without(rest.length), ...counts.filter(([, n]) => n).map(([name, n]) => count(name, n))].join(' · ')]);
    }
    for (const [key, row] of rows) if (!lines.has(key)) { row.node.remove(); rows.delete(key); }
    let place = 0;
    for (const [key, [alias, words]] of lines) {
      let row = rows.get(key);
      if (!row) {
        const node = page.createElement('li');
        node.setAttribute('aria-atomic', 'true');
        row = { node, alias: add(node, 'span', 'agent-cursor-alias'), words: add(node, 'span', 'agent-cursor-words') };
        row.alias.setAttribute('lang', 'en');
        rows.set(key, row);
      }
      if (row.alias.textContent !== alias) row.alias.textContent = alias;
      if (row.words.textContent !== words) row.words.textContent = words;
      if (list.children[place] !== row.node) list.insertBefore(row.node, list.children[place] ?? null);
      place++;
    }
  }

  return {
    bounds: () => ({ width: layer.clientWidth, height: layer.clientHeight }),
    avoid() {
      const from = layer.getBoundingClientRect();
      const areas = [];
      for (const element of keepClear()) {
        if (!element.isConnected) return null;
        const { left, top, width, height } = element.getBoundingClientRect();
        if (width || height) areas.push({ x: left - from.left, y: top - from.top, width, height }); // Not shown: nothing to cover.
      }
      return areas;
    },
    // The text size of the app, in px.
    textSize: () => parseFloat(page.defaultView.getComputedStyle(page.documentElement).fontSize),
    draw(scene) {
      const say = words();
      const present = new Set(scene.items.filter(item => item.present).map(item => item.id));
      for (const [id, node] of drawn) if (!present.has(id)) { node.line.remove(); node.cursor.remove(); drawn.delete(id); }
      for (const item of scene.items) {
        if (!item.present) continue;
        if (!drawn.has(item.id)) drawn.set(item.id, create(item));
        drawCursor(item, drawn.get(item.id), say);
      }
      drawList(scene, say);
    },
  };
}
