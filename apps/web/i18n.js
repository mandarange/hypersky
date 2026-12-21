'use strict';

// The hash also selects the matching static section without JavaScript.
const draft = document.querySelector('#draft');
const summary = document.querySelector('#summary');

// A page-local example only. Each new request owns fresh event handlers.
const actions = document.querySelector('#actions');
const transitions = {
  waiting: { halt: 'stopped', approve: 'approved', reject: 'rejected', cancel: 'cancelled', deny: 'denied' },
  approved: { halt: 'stopped', deny: 'denied' },
};
let state = 'idle';
let request = {};
let translate;
let demo = false;
let generation = 0;

// A separate local entry point, never a control in the product workspace.
function wantsDemo() {
  try { return location.search === '?demo' && window.hyperSkySafety == null; }
  catch { return false; }
}

function syncMode() {
  const next = wantsDemo();
  if (next !== demo) {
    invalidateSession();
    demo = next;
  }
  document.querySelector('#composer').hidden = demo;
  document.querySelector('#simulation').hidden = !demo;
  for (const key of ['badge', 'scope', 'example']) {
    document.querySelector('#' + key).textContent = demo ? translate(key) : '';
  }
  if (demo) showExample();
  else {
    actions.replaceChildren();
    document.querySelector('#result').textContent = '';
  }
}

function showExample(moveFocus = false) {
  const current = request;
  const choices = transitions[state] ?? { start: 'waiting' };
  const buttons = Object.keys(choices).map(action => {
    const button = document.createElement('button');
    button.type = 'button';
    button.textContent = translate(action);
    button.setAttribute('aria-label', `${translate('badge')}: ${button.textContent}`);
    button.onclick = () => {
      if (current !== request || !demo) return;
      if (!wantsDemo()) { renderSafety(); return; }
      if (action === 'start') request = {};
      else if (!transitions[state]?.[action]) return;
      state = choices[action];
      showExample(true);
    };
    return button;
  });
  document.querySelector('#result').textContent = translate(state);
  actions.replaceChildren(...buttons);
  if (moveFocus) buttons[0].focus(); // Stop or start, never approval.
}

// Only explicit user requests cross the bridge. Neither result enables work.
const recheck = document.querySelector('#recheck');
const stop = document.querySelector('#stopAll');
const allowed = ['granted', 'denied', 'revoked', 'unknown'];
let permissions = 'permissions';
let stopStatus = 'stopIdle';

let stopTimer, permissionTimer;
let stopHost, permissionHost;

function invalidateSession() {
  generation++;
  request = {};
  state = 'idle';
  clearTimeout(stopTimer);
  clearTimeout(permissionTimer);
  permissions = 'permissions';
  // Losing a reply does not undo the request. Never reuse a prior acknowledgement.
  if (stopStatus === 'stopping') stopStatus = 'unconfirmed';
  else if (stopStatus === 'confirmed') stopStatus = 'expired';
  else if (stopStatus === 'notSent') stopStatus = 'stopIdle';
}

function bridge(method) {
  try {
    const host = window.hyperSkySafety;
    if (typeof host?.[method] === 'function') return host;
  } catch { /* Treat inaccessible methods as disconnected. */ }
  return null;
}

function renderSafety() {
  if (demo !== wantsDemo()) syncMode();
  const host = bridge('stopAll');
  if (stopStatus === 'stopping' && !host) invalidateSession();
  if (host && stopStatus === 'notSent') stopStatus = 'stopIdle';
  if (stopStatus === 'confirmed' && host !== stopHost) {
    clearTimeout(stopTimer);
    stopStatus = 'expired';
  }
  if (typeof permissions === 'object' && bridge('permissions') !== permissionHost) permissions = 'unavailable';
  const label = value => translate(value === 'denied' ? 'refused' : value);
  document.querySelector('#permissionStatus').textContent = typeof permissions === 'string'
    ? translate(permissions)
    : `${translate('ax')}: ${label(permissions.accessibility)} · ${translate('screen')}: ${label(permissions.screenRecording)}`;
  const offline = stopStatus === 'notSent' ? 'notSent' : 'stop';
  const alert = document.querySelector('#stopStatus');
  const text = translate(host ? stopStatus : offline);
  if (alert.textContent !== text) alert.textContent = text;
  stop.className = host ? 'connected' : '';
  recheck.disabled = permissions === 'checking';
  stop.disabled = stopStatus === 'stopping';
}

async function bounded(reply) {
  if (!reply || typeof reply.then !== 'function') return null;
  let timer;
  try {
    const deadline = new Promise(resolve => { timer = setTimeout(() => resolve(null), 2000); });
    return await Promise.race([reply, deadline]);
  } finally {
    clearTimeout(timer);
  }
}

function exact(reply, fields) {
  return reply !== null && typeof reply === 'object' && !Array.isArray(reply)
    && Reflect.ownKeys(reply).length === fields.length
    && fields.every(key => Object.getOwnPropertyDescriptor(reply, key)?.enumerable
      && 'value' in Object.getOwnPropertyDescriptor(reply, key));
}

recheck.onclick = async () => {
  renderSafety();
  if (recheck.disabled) return;
  const started = generation;
  clearTimeout(permissionTimer);
  permissionHost = bridge('permissions');
  permissions = 'checking';
  renderSafety();
  let next = 'unavailable';
  try {
    const reply = await bounded(permissionHost?.permissions());
    if (exact(reply, ['accessibility', 'screenRecording'])) {
      const { accessibility, screenRecording } = reply;
      if (allowed.includes(accessibility) && allowed.includes(screenRecording)) {
        next = { accessibility, screenRecording };
      }
    }
  } catch { /* No host details in the UI. */ }
  if (started !== generation) return;
  permissions = next;
  if (typeof next === 'object') {
    permissionTimer = setTimeout(() => {
      permissions = 'permissions';
      renderSafety();
    }, 5000);
  }
  renderSafety();
};

stop.onclick = async () => {
  renderSafety();
  if (stop.disabled) return;
  const started = generation;
  clearTimeout(stopTimer);
  stopHost = bridge('stopAll');
  if (!stopHost) {
    stopStatus = 'notSent';
    renderSafety();
    return;
  }
  stopStatus = 'stopping';
  renderSafety();
  let next = 'unconfirmed';
  try {
    const reply = await bounded(stopHost.stopAll());
    if (exact(reply, ['stopped']) && reply.stopped === true) next = 'confirmed';
  } catch { /* A missing bridge is not a stop acknowledgement. */ }
  if (started !== generation) return;
  stopStatus = next;
  if (next === 'confirmed') {
    stopTimer = setTimeout(() => {
      stopStatus = 'expired';
      renderSafety();
    }, 5000);
  }
  renderSafety();
};

function switchLanguage(navigating = false) {
  const lang = location.hash === '#ko' ? 'ko' : 'en';
  const section = document.querySelector('#' + lang);
  const message = key => section.querySelector(`[data-key="${key}"]`).textContent;
  translate = message;
  for (const key of ['workspace', 'prompt', 'local', 'settings', 'modelInfo']) {
    document.querySelector('#' + key).textContent = message(key);
  }
  draft.placeholder = message('hint');
  document.querySelector('#model').textContent = `${message('model')}: ${message('unknown')}`;
  document.querySelector('#permissionInfo').textContent = message('access');
  syncMode();
  section.querySelector('aside').hidden = true; // Static fallback only.
  for (const key of ['mac', 'stopAll', 'recheck', 'renew']) {
    document.querySelector('#' + key).textContent = message(key);
  }
  renderSafety();
  document.querySelector('#safety').hidden = false;

  const locale = lang === 'ko' ? 'ko-KR' : 'en-US';
  const date = new Intl.DateTimeFormat(locale, { dateStyle: 'long', timeZone: 'UTC' });
  const number = new Intl.NumberFormat(locale);
  const template = message('summary');
  const segmenter = typeof Intl.Segmenter === 'function'
    ? new Intl.Segmenter(locale, { granularity: 'grapheme' }) : null;
  const other = lang === 'ko' ? 'en' : 'ko';
  document.querySelector(`nav a[href="#${other}"]`).removeAttribute('aria-current');
  document.querySelector(`nav a[href="#${lang}"]`).setAttribute('aria-current', 'page');

  document.documentElement.lang = lang;
  document.querySelector('nav').setAttribute('aria-label', message('language'));
  document.querySelector('label[for="draft"]').textContent = message('draft');
  draft.oninput = () => {
    const today = date.format(Date.now());
    if (!segmenter) {
      summary.textContent = today;
      return;
    }
    let count = 0;
    for (const _ of segmenter.segment(draft.value)) count++;
    summary.textContent = template.replace('{date}', today).replace('{count}', number.format(count));
  };
  draft.oninput();
  document.querySelector('#editor').hidden = false;
  // History traversal may leave focus on the body or the now-hidden section.
  const active = document.activeElement;
  if (navigating && (active === document.body || active === document.querySelector('#' + other))) {
    document.querySelector(`nav a[href="#${lang}"]`).focus({ preventScroll: true });
  }
  restoreViewport();
}

// History restoration can scroll after popstate. Reposition after that step.
function restoreViewport() {
  window.setTimeout?.(() => window.scrollTo(0, 0), 0);
}

function restorePage() {
  renderSafety();
  restoreViewport();
}

window.addEventListener('hashchange', () => switchLanguage(true));
window.addEventListener('popstate', restorePage);
window.addEventListener('focus', renderSafety);
window.addEventListener('pagehide', () => {
  invalidateSession();
  syncMode();
  renderSafety();
});
window.addEventListener('pageshow', restorePage);
switchLanguage();
