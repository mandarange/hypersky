'use strict';

// Decides when a written command is handed over, once per explicit request.
// "accepted" means received only: never executed, approved or stopped.
// The page injects everything:
//   field    { value } of the text area, the only owner of the sentence
//   send     ({ id, text }) => promise of { id, accepted: true | false }
//   clock    { now, setTimeout, clearTimeout }, where now() is monotonic ms
//   session  a string that is unique for every page load
//   onChange receives each new snapshot, which never holds the sentence
function createCommandIntake({ field, send, clock, session, onChange }) {
  if (typeof session !== 'string' || !session) throw new TypeError('session must be a unique string');

  const MAX_BYTES = 16 * 1024; // Provisional limit.
  const REPLY_MS = 2000;
  const DOUBLE_PRESS_MS = 500;
  const UNKNOWN_REST_MS = 1000; // Provisional.

  let state = 'draft';
  let reason = null;
  let requestId = null;
  let unresolved = 0; // Requests whose outcome stays unknown, kept across drafts.
  let pending = null;
  let count = 0;
  let sentAt = NaN;
  let known = field.value;
  let edited = false; // Since the last request.
  let composing = false;
  let stopped = false;
  let rest = null; // Set by an unknown outcome, until a press counts again.

  // Why a press would not count now, besides a pending request or composition. The
  // page shows it without a timer of its own. After a stop request it never clears.
  function blocked() {
    if (stopped) return 'stopRequested';
    if (!rest || rest.over) return null;
    return rest.pressed ? 'restingPressed' : 'resting';
  }

  const snapshot = () => Object.freeze({ state, reason, requestId, unresolved, blocked: blocked() });

  function change(nextState, nextReason = null) {
    state = nextState;
    reason = nextReason;
    onChange(snapshot());
  }

  // The receiver may still act on the unknown request, so another one needs a
  // pause without presses. A timer measures it: a wrong clock cannot shorten it.
  function startRest(pressed) {
    clock.clearTimeout(rest?.timer);
    const next = { pressed, over: false };
    next.timer = clock.setTimeout(() => { next.over = true; onChange(snapshot()); }, UNKNOWN_REST_MS);
    rest = next;
  }

  function ignore() {
    if (!rest) return snapshot();
    const before = blocked();
    startRest(true);
    if (blocked() !== before) onChange(snapshot()); // Once, not for every press.
    return snapshot();
  }

  function finish(nextState, nextReason) {
    clock.clearTimeout(pending.timer);
    pending = null;
    if (nextState === 'unknown') {
      unresolved++;
      if (!stopped) startRest(false);
    }
    if (nextState === 'accepted') {
      if (!edited && !composing && field.value === known) field.value = '';
      known = field.value;
    }
    change(nextState, nextReason);
  }

  function decline(why) {
    requestId = null;
    change('rejected', why);
  }

  function receive(request, reply) {
    if (request !== pending || reply?.id !== request.id) return;
    const elapsed = clock.now() - sentAt;
    if (!(elapsed >= 0 && elapsed < REPLY_MS)) finish('unknown', 'timeout');
    else if (reply.accepted === true) finish('accepted');
    else if (reply.accepted === false) finish('rejected', 'refused');
    else finish('unknown', 'badReply');
  }

  // Error details may quote the sentence, so they are dropped here.
  function fail(request) {
    if (request === pending) finish('unknown', 'failed');
  }

  function submit() {
    if (composing || pending || (rest && !rest.over)) return ignore();
    if (stopped) { decline('stopRequested'); return snapshot(); }
    const text = field.value;
    if (text !== known) edited = true;
    const elapsed = clock.now() - sentAt;
    if (!rest && !edited && elapsed >= 0 && elapsed < DOUBLE_PRESS_MS) return snapshot();
    rest = null;
    if (!text.trim()) {
      if (state !== 'accepted') decline('empty');
      return snapshot();
    }
    if (new TextEncoder().encode(text).length > MAX_BYTES) { decline('tooLong'); return snapshot(); }

    const request = { id: `${session}-${++count}` };
    pending = request;
    requestId = request.id;
    known = text;
    edited = false;
    sentAt = clock.now();
    request.timer = clock.setTimeout(() => {
      if (request === pending) finish('unknown', 'timeout');
    }, REPLY_MS);
    change('pending');
    if (request !== pending) return snapshot(); // Stopped by the listener.
    try {
      Promise.resolve(send({ id: request.id, text }))
        .then(reply => receive(request, reply))
        .catch(() => fail(request));
    } catch { fail(request); }
    return snapshot();
  }

  return Object.freeze({
    snapshot,
    submit,
    // Returns whether this was the shortcut. A plain Enter stays a line break.
    key(event) {
      if (event.key !== 'Enter' || !event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return false;
      // WebKit can send the committing key after compositionend, marked only by 229.
      if (event.isComposing || event.keyCode === 229 || event.repeat) ignore();
      else submit();
      return true;
    },
    edited() {
      if (field.value === known) return;
      known = field.value;
      edited = true;
      if (!pending && state !== 'draft') { requestId = null; change('draft'); }
    },
    compositionStart() { composing = true; },
    compositionEnd() { composing = false; },
    disconnected() { if (pending) finish('unknown', 'disconnected'); },
    // Blocks this intake for good. It does not report whether anything stopped.
    stopRequested() {
      if (stopped) return;
      stopped = true;
      clock.clearTimeout(rest?.timer);
      rest = null;
      if (pending) finish('unknown', 'stopRequested');
      else onChange(snapshot());
    },
  });
}
