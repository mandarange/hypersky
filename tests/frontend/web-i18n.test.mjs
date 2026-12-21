import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { runInNewContext } from 'node:vm';

const web = new URL('../../apps/web/', import.meta.url);
const html = readFileSync(new URL('index.html', web), 'utf8');
const script = readFileSync(new URL('i18n.js', web), 'utf8');
const keys = [
  'title', 'notice', 'language', 'draft', 'summary', 'blocked', 'access',
  'workspace', 'prompt', 'hint', 'local', 'settings', 'model', 'modelInfo', 'badge',
  'status', 'permissions', 'stop', 'example', 'scope', 'idle', 'start', 'waiting', 'approve',
  'mac', 'recheck', 'stopAll', 'ax', 'screen', 'granted', 'refused', 'revoked', 'unknown',
  'checking', 'unavailable', 'notSent', 'expired', 'stopIdle', 'stopping', 'unconfirmed', 'confirmed', 'renew',
  'approved', 'reject', 'rejected', 'cancel', 'cancelled', 'halt', 'stopped', 'deny', 'denied',
];

for (const lang of ['ko', 'en']) {
  test(`${lang}: separate unobserved status from simulated decisions`, () => {
    const messages = catalog(html, lang);
    const panel = html.split(`<section id="${lang}"`)[1].split('</section>')[0].match(/<aside>(.*?)<\/aside>/s)[1];
    const [status] = panel.split('<div hidden>');
    const ko = lang === 'ko';
    for (const key of ['permissions', 'stop']) {
      assert.ok(status.includes(`<p data-key="${key}">${messages.get(key)}</p>`));
    }
    assert.match(messages.get('permissions'), ko ? /확인하지 않음/ : /not checked/);
    assert.match(messages.get('stop'), ko ? /알 수 없습니다/ : /cannot confirm/);
    assert.match(messages.get('scope'), ko ? /모의 작업/ : /Simulation only/);
    assert.match(html, /<div id="simulation" hidden>/);
    assert.match(html, /id="result" role="status"/);
    assert.doesNotMatch(script, /fetch\(|WebSocket|localStorage|sessionStorage|navigator\.|__TAURI/);
  });

  test(`${lang}: decisions, stop priority, stale events and fresh requests`, () => {
    for (const [path, terminal] of [
      [['reject'], 'rejected'], [['cancel'], 'cancelled'], [['halt'], 'stopped'],
      [['deny'], 'denied'], [['approve', 'halt'], 'stopped'], [['approve', 'deny'], 'denied'],
    ]) {
      const { nodes, document, location, events, draft } = page('#' + lang, Intl, undefined, '?demo');
      draft.value = 'private draft';
      const buttons = () => nodes['#actions'].children;
      const get = key => buttons().find(b => b.textContent === catalog(html, lang).get(key));
      const check = key => {
        for (const next of [lang === 'ko' ? 'en' : 'ko', lang]) {
          location.hash = '#' + next;
          events.hashchange();
          const copy = catalog(html, next);
          assert.equal(nodes['#result'].textContent, copy.get(key));
          assert.equal(nodes['#scope'].textContent, copy.get('scope'));
          if (key === 'waiting') {
            assert.match(nodes['#scope'].textContent, next === 'ko' ? /외부 전송 없음/ : /No external transfer/);
            assert.match(nodes['#example'].textContent, /Hello/);
            const deny = next === 'ko' ? '모의: 권한 거부' : 'Simulation: Deny permission';
            assert.ok(buttons().some(button => button.textContent === deny));
          }
          assert.equal(draft.value, 'private draft');
          assert.ok(buttons().every(b => b.type === 'button'));
        }
      };
      check('idle');
      get('start').onclick();
      assert.equal(document.activeElement, get('halt'));
      check('waiting');
      const late = get('approve').onclick;
      for (const action of path) {
        get(action).onclick();
        if (action === 'approve') {
          late();
          assert.equal(get('approve'), undefined);
          check('approved');
        }
      }
      late();
      assert.equal(buttons().length, 1);
      check(terminal);
      get('start').onclick();
      late();
      check('waiting');
      assert.equal(page('#' + lang, Intl, undefined, '?demo').nodes['#result'].textContent, catalog(html, lang).get('idle'));
    }
  });
}

test('permission guidance is visible and does not imply live input', () => {
  for (const [lang, state, ax, screen, monitoring, warning] of [
    ['ko', '이 텍스트 전용 미리보기', '손쉬운 사용', '화면 기록', '입력 모니터링', '미리 허용하지 마세요.'],
    ['en', 'This text-only preview', 'Accessibility', 'Screen Recording', 'Input Monitoring', 'Do not grant access in advance.'],
  ]) {
    const entries = catalog(html, lang);
    assert.ok(entries.get('blocked').startsWith(state));
    assert.ok(entries.get('access').includes(ax) && entries.get('access').includes(screen));
    assert.ok(entries.get('access').includes(monitoring));
    assert.ok(entries.get('access').endsWith(warning));
    for (const key of ['blocked', 'access']) {
      assert.ok(html.includes(`<p data-key="${key}">${entries.get(key)}</p>`));
    }
  }
  assert.doesNotMatch(script, /invoke\(|__TAURI__|getDisplayMedia/);
});
const staticCopy = {
  en: ['Text only', 'This preview does not read your screen or control your computer.'],
  ko: ['텍스트 전용', '미리보기입니다. 화면을 읽거나 컴퓨터를 조작하지 않습니다.'],
};

// Check both static sections against the same contract, even if both lose a key.
function catalog(source, lang) {
  const section = source.match(new RegExp(`<section id="${lang}" lang="${lang}"[^>]*>(.*?)</section>`, 's'));
  assert.ok(section, lang);
  const entries = new Map();
  for (const [, key, value] of section[1].matchAll(/data-key="([^"]+)">([^<]*)</g)) {
    assert.ok(!entries.has(key), `${lang}.${key}: duplicate`);
    entries.set(key, value);
  }
  for (const key of keys) {
    const text = entries.get(key);
    assert.ok(text?.trim(), `${lang}.${key}: missing`);
    const slots = text.match(/\{\w+\}/g) ?? [];
    assert.deepEqual(slots.sort(), key === 'summary' ? ['{count}', '{date}'] : [], `${lang}.${key}: placeholders`);
    assert.doesNotMatch(text.replace(/\{\w+\}/g, ''), /[{}]/);
  }
  assert.equal(entries.size, keys.length);
  assert.deepEqual([entries.get('title'), entries.get('notice')], staticCopy[lang], `${lang}: static copy`);
  return entries;
}

for (const lang of ['en', 'ko']) {
  test(`${lang}: all keys and placeholders`, () => {
    catalog(html, lang);
    for (const key of keys) {
      const missing = html.replaceAll(`data-key="${key}"`, '');
      assert.throws(() => catalog(missing, lang), { message: `${lang}.${key}: missing` });
    }
    assert.throws(() => catalog(html.replaceAll('{count}', '{date}'), lang), /placeholders/);
  });
}

test('workspace preserves a local draft and never implies a configured model', () => {
  const { nodes, draft, location, events } = page('');
  draft.value = 'local only';
  for (const lang of ['ko', 'en']) {
    location.hash = '#' + lang;
    events.hashchange();
    const copy = catalog(html, lang);
    assert.equal(nodes['#composer'].hidden, false);
    assert.equal(nodes['#model'].textContent, `${copy.get('model')}: ${copy.get('unknown')}`);
    assert.equal(nodes['#permissionInfo'].textContent, copy.get('access'));
    assert.equal(draft.placeholder, copy.get('hint'));
    assert.equal(draft.value, 'local only');
    assert.ok(!nodes['#modelInfo'].textContent.includes(draft.value));
  }
  assert.match(html, /<summary id="settings">/);
  assert.match(html, /aria-describedby="local"/);
  assert.match(html, /href="workspace.css"/);
});

test('stop stays before the draft in reading and tab order, outside collapsed settings', () => {
  const safety = html.match(/<aside id="safety"[^>]*>(.*?)<\/aside>/s);
  assert.ok(safety && safety.index < html.indexOf('id="composer"'));
  const visible = safety[1].split('<details')[0];
  assert.match(visible, /id="stopStatus"[^>]*>[\s\S]*<button [^>]*id="stopAll"/);
  assert.doesNotMatch(visible, /\bhidden\b|tabindex=/);
  assert.doesNotMatch(html, /tabindex="[1-9]/);
});

test('320 CSS px and 200% zoom use one wrapping column, safety before draft', () => {
  const css = readFileSync(new URL('workspace.css', web), 'utf8');
  const narrow = css.match(/@media \(max-width: ([\d.]+)rem\)\s*\{\s*main\s*\{([^}]+)}/);
  assert.ok(narrow);
  // Static contract only. Page zoom halves the CSS viewport at 200%.
  for (const [width, zoom] of [[320, 1], [640, 2], [1280, 2], [1079, 1]]) {
    assert.ok(width / zoom <= Number(narrow[1]) * 16);
  }
  assert.match(narrow[2], /grid-template-columns: minmax\(0, 1fr\);/);
  assert.match(narrow[2], /'language' 'safety' 'draft' 'demo'/);
  assert.match(css, /button\s*\{[^}]*white-space: normal;[^}]*overflow-wrap: anywhere;/);
  assert.doesNotMatch(css, /(?:^|[;{])\s*order\s*:/m);
});

test('1280×720 places safety below the header; 1280×820 keeps the side panel', () => {
  const css = readFileSync(new URL('workspace.css', web), 'utf8');
  const wide = css.match(/main\s*\{[^}]*grid-template-areas: ([^;]+);/);
  const low = css.match(/@media \(height < (\d+)px\)\s*\{\s*main\s*\{[^}]*grid-template-areas: ([^;]+);/);
  assert.ok(wide && low);
  // Compare declared rows, not rendered dimensions. Width stays above the narrow breakpoint.
  const rows = height => height < Number(low[1]) ? low[2] : wide[1];
  for (const height of [720, 779.5]) {
    assert.match(rows(height), /^'brand language' 'safety safety' 'draft draft'/);
  }
  for (const height of [780, 820]) {
    assert.match(rows(height), /^'brand language' 'draft safety'/);
  }
  assert.ok(html.indexOf('id="stopStatus"') < html.indexOf('id="permissionStatus"'));
});

for (const lang of ['en', 'ko']) {
  test(`${lang}: product and demo never share controls or pending decisions`, async () => {
    const { nodes, events, location, window, draft } = page('#' + lang);
    const copy = catalog(html, lang);
    const buttons = () => nodes['#actions'].children;
    const product = () => {
      assert.equal(nodes['#simulation'].hidden, true);
      assert.equal(buttons().length, 0);
      for (const id of ['badge', 'scope', 'example', 'result']) assert.equal(nodes['#' + id].textContent, '');
      assert.doesNotMatch(nodes['#local'].textContent, /모의|데모|simulation|demo/i);
    };
    product();
    draft.value = 'draft';
    location.search = '?demo';
    events.popstate();
    assert.equal(nodes['#badge'].textContent, copy.get('badge'));
    buttons()[0].onclick();
    assert.ok(buttons().every(b => b['aria-label'].startsWith(copy.get('badge') + ':')));
    const approve = buttons().find(b => b.textContent === copy.get('approve')).onclick;
    const halt = buttons()[0].onclick;
    halt();
    assert.equal(nodes['#stopStatus'].textContent, copy.get('stop'));
    buttons()[0].onclick();
    const pending = buttons().find(b => b.textContent === copy.get('approve')).onclick;
    let finish;
    window.hyperSkySafety = { stopAll: () => new Promise(resolve => { finish = resolve; }) };
    events.focus();
    product();
    const stopping = nodes['#stopAll'].onclick();
    assert.equal(nodes['#stopStatus'].textContent, copy.get('stopping'));
    window.hyperSkySafety = undefined;
    events.focus();
    finish({ stopped: true });
    await stopping;
    approve(); pending();
    assert.equal(nodes['#result'].textContent, copy.get('idle'));
    assert.equal(nodes['#stopStatus'].textContent, copy.get('stop'));
    assert.equal(nodes['#stopAll'].disabled, false);
    assert.equal(draft.value, 'draft');
  });
}

test('theme, forced colors and reduced motion are explicit', () => {
  const css = readFileSync(new URL('workspace.css', web), 'utf8');
  assert.match(css, /prefers-color-scheme: dark/);
  assert.match(css, /forced-colors: active[^}]+dashed CanvasText/);
  assert.match(css, /prefers-reduced-motion: reduce[^}]+transition: none; transform: none/);
});

test('static links and one shared editor', () => {
  // Only the brand and language switcher have text outside the two catalogs.
  const body = html.match(/<body[^>]*>(.*?)<\/body>/s)[1];
  const unkeyed = body.replace(/ data-key="[^"]+">[^<]*/g, '>')
    .split(/<[^>]+>/).map(text => text.trim()).filter(Boolean);
  assert.deepEqual(unkeyed, ['HyperSky', 'English', '·', '한국어'], 'unexpected unkeyed text');
  assert.match(html, /<script defer src="i18n\.js"><\/script>/);
  assert.match(html, /script-src 'self'/);
  assert.equal(html.match(/<textarea/g)?.length, 1);
  assert.match(html, /<div id="editor" hidden>\s*<label for="draft"><\/label>\s*<textarea id="draft"/);
  assert.ok(html.lastIndexOf('</section>') < html.indexOf('<textarea'));
  assert.match(html, /<small id="summary">/);
  for (const lang of ['en', 'ko']) assert.ok(html.includes(`href="#${lang}" lang="${lang}"`));
});

function page(hash, intl = Intl, timers = { setTimeout, clearTimeout }, search = '') {
    const draft = { value: '' }, label = {}, summary = {}, editor = { hidden: true };
    const nav = { setAttribute(name, value) { this[name] = value; } };
    const nodes = { '#draft': draft, '#summary': summary, '#editor': editor, 'label[for="draft"]': label, nav };
    for (const lang of ['en', 'ko']) {
      const messages = catalog(html, lang);
      nodes[`nav a[href="#${lang}"]`] = {
        setAttribute: nav.setAttribute, removeAttribute(name) { delete this[name]; },
        focus() { document.activeElement = this; },
      };
      nodes['#' + lang] = { focus() { document.activeElement = this; }, querySelector(selector) {
        if (selector === 'aside') return nodes['#fallback' + lang] ??= {};
        return { textContent: messages.get(selector.match(/^\[data-key="(\w+)"\]$/)[1]) };
      } };
    }
    for (const id of ['composer', 'workspace', 'prompt', 'local', 'settings', 'model', 'modelInfo', 'permissionInfo',
      'simulation', 'badge', 'scope', 'example', 'result', 'actions', 'safety', 'mac',
      'permissionStatus', 'stopStatus', 'recheck', 'stopAll', 'renew']) {
      assert.ok(html.includes(`id="${id}"`));
      nodes['#' + id] = {};
    }
    nodes['#actions'].replaceChildren = function (...children) { this.children = children; };
    const document = {
      documentElement: {}, querySelector: selector => nodes[selector],
      createElement(tag) {
        assert.equal(tag, 'button');
        return { setAttribute: nav.setAttribute, focus() { document.activeElement = this; } };
      },
    };
    const location = { hash, search }, events = {};
    const window = {
      addEventListener(name, fn) { events[name] = fn; },
      scrollY: 900, scrollTo(x, y) { this.scrollY = y; },
      setTimeout(fn, ms) { assert.equal(ms, 0); events.afterNavigation = fn; },
    };
    const Date = { now: () => 1735689600000 };
    document.body = {};
    document.activeElement = document.body;
    runInNewContext(script, { document, location, window, Date, Intl: intl, ...timers });
    return { window, document, location, events, draft, label, summary, editor, nav, nodes };
}

for (const lang of ['en', 'ko']) {
  const copy = catalog(html, lang);
  test(`${lang}: direct entry, language links and history restore the safety viewport`, () => {
    const css = readFileSync(new URL('workspace.css', web), 'utf8');
    assert.match(css, /section\s*\{\s*display: contents;/);
    assert.doesNotMatch(html, /<section [^>]*tabindex/);
    const start = '#' + lang, other = lang === 'ko' ? '#en' : '#ko';
    for (const search of ['', '?demo']) {
      const { window, nodes, draft, location, events } = page(start, Intl, undefined, search);
      draft.value = '초안 A';
      for (const [hash, event] of [[start, 'pageshow'], [other, 'hashchange'],
        [start, 'popstate'], [other, 'popstate'], [start, 'hashchange']]) {
        location.hash = hash;
        events.afterNavigation = undefined;
        events[event]();
        if (event === 'popstate') events.hashchange();
        window.scrollY = 900; // Simulate fragment/history scrolling after the event.
        events.afterNavigation();
        assert.equal(window.scrollY, 0);
        assert.equal(nodes['#safety'].hidden, false);
        assert.equal(nodes['#stopStatus'].textContent, catalog(html, hash.slice(1)).get('stop'));
        assert.equal(draft.value, '초안 A');
      }
    }
  });

  for (const transition of ['restore', 'reconnect', 'demo reconnect']) {
    test(`${lang}: ${transition} retains uncertain stops, expires confirmations and ignores stale replies`, async () => {
      for (const result of ['late', 'timeout', 'reject', 'false', 'confirmed', 'unconfirmed']) {
        const timers = new Set();
        const { window, nodes, events } = page('#' + lang, Intl, {
          setTimeout(fn, ms) { const t = { fn, ms }; timers.add(t); return t; },
          clearTimeout(t) { timers.delete(t); },
        }, transition === 'demo reconnect' ? '?demo' : '');
        let resolve, reject, calls = 0;
        const host = { stopAll() { calls++; return new Promise((ok, no) => { resolve = ok; reject = no; }); } };
        window.hyperSkySafety = host;
        events.focus();
        const pending = nodes['#stopAll'].onclick();
        if (result === 'confirmed' || result === 'unconfirmed') {
          resolve({ stopped: result === 'confirmed' });
          await pending;
          assert.equal(nodes['#stopStatus'].textContent, copy.get(result));
        }
        if (transition === 'restore') { events.pagehide(); events.pageshow(); }
        else {
          window.hyperSkySafety = undefined; events.focus();
          window.hyperSkySafety = host; events.focus();
        }
        const expected = copy.get(result === 'confirmed' ? 'expired' : 'unconfirmed');
        assert.equal(nodes['#stopStatus'].textContent, expected, result);
        assert.match(expected, /Safety → Stop All|안전 → 모두 정지/);
        assert.equal(nodes['#stopAll'].disabled, false);
        if (result === 'timeout') [...timers].find(t => t.ms === 2000).fn();
        if (result === 'reject') reject(new Error());
        if (result === 'late' || result === 'false') resolve({ stopped: result === 'late' });
        await pending;
        assert.equal(nodes['#stopStatus'].textContent, expected);
        assert.equal(timers.size, 0);
        assert.equal(calls, 1);
      }
    });
  }

  test(`${lang}: demo decisions cannot survive a restore or a newly attached app`, () => {
    const { nodes, events, window } = page('#' + lang, Intl, undefined, '?demo');
    const buttons = () => nodes['#actions'].children;
    buttons()[0].onclick();
    const approve = buttons().find(b => b.textContent === copy.get('approve'));
    events.pagehide(); events.pageshow(); approve.onclick();
    assert.equal(nodes['#result'].textContent, copy.get('idle'));
    buttons()[0].onclick();
    window.hyperSkySafety = {};
    buttons().find(b => b.textContent === copy.get('approve')).onclick();
    assert.equal(nodes['#simulation'].hidden, true);
    assert.equal(buttons().length, 0);
  });

  test(`${lang}: offline stop explains non-delivery and native fallback`, async () => {
    const { nodes } = page('#' + lang);
    const before = nodes['#stopStatus'].textContent;
    assert.match(before, lang === 'ko' ? /보낼 수 없/ : /cannot send/);
    await nodes['#stopAll'].onclick();
    assert.notEqual(nodes['#stopStatus'].textContent, before);
    assert.match(nodes['#stopStatus'].textContent, lang === 'ko' ? /보내지 못/ : /not sent/);
    for (const message of [before, nodes['#stopStatus'].textContent]) {
      assert.match(message, lang === 'ko' ? /안전 → 모두 정지/ : /Safety → Stop All/);
    }
  });

  test(`${lang}: snapshots expire without interaction and never return on reconnect`, async () => {
    const timers = new Set();
    const { window, nodes, events } = page('#' + lang, Intl, {
      setTimeout(fn, ms) { const t = { fn, ms }; timers.add(t); return t; },
      clearTimeout(t) { timers.delete(t); },
    });
    const host = { async stopAll() { return { stopped: true }; },
      async permissions() { return { accessibility: 'granted', screenRecording: 'granted' }; } };
    window.hyperSkySafety = host;
    await nodes['#stopAll'].onclick();
    await nodes['#recheck'].onclick();
    assert.equal(nodes['#stopStatus'].textContent, copy.get('confirmed'));
    for (const t of [...timers]) { assert.ok(t.ms <= 5000); t.fn(); }
    assert.notEqual(nodes['#stopStatus'].textContent, copy.get('confirmed'));
    assert.ok(!nodes['#permissionStatus'].textContent.includes(copy.get('granted')));
    await nodes['#stopAll'].onclick();
    window.hyperSkySafety = undefined;
    events.hashchange();
    window.hyperSkySafety = host;
    events.hashchange();
    assert.notEqual(nodes['#stopStatus'].textContent, copy.get('confirmed'));
  });

  test(`${lang}: explicit checks, revocation and stop do not transmit or resume`, async () => {
    const { window, nodes, draft, location, events } = page('#' + lang);
    draft.value = 'local 초안';
    assert.equal(nodes['#fallback' + lang].hidden, true);
    assert.match(nodes['#mac'].textContent, lang === 'ko' ? /실제 앱 연결 필요/ : /requires an app connection/);
    assert.match(nodes['#stopAll'].textContent, lang === 'ko' ? /앱에 전체 정지 요청/ : /app to stop all tasks/);
    assert.match(html, /id="controls" role="group" aria-labelledby="mac"/);
    assert.match(html, /id="actions" role="group" aria-labelledby="scope"/);
    assert.equal(nodes['#stopStatus'].textContent, copy.get('stop'));
    for (const key of ['start', 'halt', 'approve', 'reject', 'cancel', 'deny']) {
      assert.match(copy.get(key), lang === 'ko' ? /^모의: / : /^Simulation: /);
    }
    assert.equal(nodes['#permissionStatus'].textContent, copy.get('permissions'));
    const calls = [];
    let accessibility = 'denied';
    window.hyperSkySafety = {
      async permissions(...args) { calls.push(['check', ...args]); return { accessibility, screenRecording: 'unknown' }; },
      async stopAll(...args) { calls.push(['stop', ...args]); return { stopped: true }; },
    };
    events.hashchange();
    assert.equal(nodes['#simulation'].hidden, true);
    assert.equal(nodes['#actions'].children.length, 0);
    assert.equal(nodes['#stopStatus'].textContent, copy.get('stopIdle'));
    await nodes['#stopAll'].onclick();
    for (const value of ['denied', 'granted', 'revoked']) {
      accessibility = value;
      await nodes['#recheck'].onclick();
      assert.equal(nodes['#permissionStatus'].textContent,
        `${copy.get('ax')}: ${copy.get(value === 'denied' ? 'refused' : value)} · ${copy.get('screen')}: ${copy.get('unknown')}`);
      assert.equal(nodes['#stopStatus'].textContent, copy.get('confirmed'));
    }
    const other = lang === 'en' ? 'ko' : 'en';
    location.hash = '#' + other;
    events.hashchange();
    assert.ok(nodes['#permissionStatus'].textContent.includes(catalog(html, other).get('revoked')));
    assert.equal(nodes['#renew'].textContent, catalog(html, other).get('renew'));
    assert.equal(draft.value, 'local 초안');
    assert.deepEqual(calls, [['stop'], ['check'], ['check'], ['check']]);
  });

  test(`${lang}: disconnected, malformed and rejected responses never confirm`, async () => {
    const { window, nodes } = page('#' + lang);
    for (const fn of [undefined, () => ({ stopped: true }), async () => ({ stopped: false }),
      async () => ({ stopped: true, extra: 1 }), async () => ({ stopped: 1 }),
      async () => ({ accessibility: 'granted', screenRecording: 'invalid' }),
      async () => { throw Error('private detail'); }]) {
      window.hyperSkySafety = fn && { permissions: fn, stopAll: fn };
      await nodes['#recheck'].onclick();
      await nodes['#stopAll'].onclick();
      assert.equal(nodes['#permissionStatus'].textContent, copy.get('unavailable'));
      assert.equal(nodes['#stopStatus'].textContent, copy.get(fn ? 'unconfirmed' : 'notSent'));
    }
  });

  test(`${lang}: stop stays available during check; duplicate and late replies ignored`, async () => {
    const timers = [], replies = [];
    const { window, nodes } = page('#' + lang, Intl, {
      setTimeout(fn, ms) { timers.push({ fn, ms }); }, clearTimeout() {},
    });
    const pending = () => new Promise(resolve => replies.push(resolve));
    window.hyperSkySafety = { permissions: pending, stopAll: pending };
    const check = nodes['#recheck'].onclick();
    const stop = nodes['#stopAll'].onclick();
    await nodes['#stopAll'].onclick();
    await nodes['#recheck'].onclick();
    assert.equal(nodes['#stopStatus'].textContent, copy.get('stopping'));
    assert.deepEqual(timers.map(t => t.ms), [2000, 2000]);
    timers.forEach(t => t.fn());
    await Promise.all([check, stop]);
    replies[0]({ accessibility: 'granted', screenRecording: 'granted' });
    replies[1]({ stopped: true });
    await new Promise(resolve => setImmediate(resolve));
    assert.equal(nodes['#permissionStatus'].textContent, copy.get('unavailable'));
    assert.equal(nodes['#stopStatus'].textContent, copy.get('unconfirmed'));
    assert.equal(nodes['#stopAll'].disabled, false);
  });
}

for (const hash of ['', '#ko']) {
  test(`initial ${hash || 'default'}, hash navigation and input`, () => {
    const { document, location, events, draft, label, summary, editor, nav } = page(hash);
    assert.equal(editor.hidden, false);
    assert.equal(document.documentElement.lang, hash ? 'ko' : 'en');
    assert.match(summary.textContent, /: 0$/);
    const original = '  계획 A\n' + '😀'.repeat(1234) + '  ';
    draft.value = original;
    draft.oninput();
    for (const next of ['#ko', '#en', '#ko', '']) {
      location.hash = next;
      events.hashchange();
      const ko = next === '#ko';
      assert.equal(document.documentElement.lang, ko ? 'ko' : 'en');
      assert.equal(nav['aria-label'], ko ? '언어' : 'Language');
      assert.equal(label.textContent, ko ? '초안' : 'Draft');
      assert.equal(draft.value, original);
      assert.equal(summary.textContent, ko ? '2025년 1월 1일 · 글자 수: 1,243' : 'January 1, 2025 · Characters: 1,243');
    }
  });

  test(`${hash || 'default'}: current link and history focus`, () => {
    const { document, nodes, events, location, draft } = page(hash);
    const link = lang => nodes[`nav a[href="#${lang}"]`];
    assert.equal(document.activeElement, document.body);
    assert.equal(link(hash ? 'ko' : 'en')['aria-current'], 'page');
    assert.equal(link(hash ? 'en' : 'ko')['aria-current'], undefined);
    for (const next of ['#ko', '#en', '#ko', '']) {
      location.hash = next;
      const lang = next === '#ko' ? 'ko' : 'en';
      const other = lang === 'ko' ? 'en' : 'ko';
      for (const active of [document.body, nodes['#' + other], draft, link(other)]) {
        document.activeElement = active;
        draft.value = '  계획 A\n👨‍👩‍👧';
        draft.selectionStart = 2;
        draft.selectionEnd = 6;
        events.hashchange();
        assert.equal(link(lang)['aria-current'], 'page');
        assert.equal(link(other)['aria-current'], undefined);
        assert.equal(document.activeElement, active === draft || active === link(other) ? active : link(lang));
        assert.deepEqual([draft.selectionStart, draft.selectionEnd, draft.value], [2, 6, '  계획 A\n👨‍👩‍👧']);
      }
    }
  });

  test(`${hash || 'default'}: graphemes and whitespace`, () => {
    const { draft, summary } = page(hash);
    for (const [text, n] of [['👨‍👩‍👧', 1], ['e\u0301', 1], ['\u1112\u1161\u11ab', 1], [' \n\t', 3], [' 👨‍👩‍👧e\u0301한\n', 5]]) {
      draft.value = text;
      draft.oninput();
      assert.ok(summary.textContent.endsWith(': ' + n), summary.textContent);
      assert.equal(draft.value, text);
    }
  });
}

test('no Segmenter: localized date only, editing and navigation still work', () => {
  const { draft, summary, location, events } = page('', { DateTimeFormat: Intl.DateTimeFormat, NumberFormat: Intl.NumberFormat });
  draft.value = '👨‍👩‍👧';
  draft.oninput();
  assert.equal(summary.textContent, 'January 1, 2025');
  location.hash = '#ko';
  events.hashchange();
  assert.equal(summary.textContent, '2025년 1월 1일');
  assert.equal(draft.value, '👨‍👩‍👧');
});

test('non-color current link styles including forced colors', () => {
  const css = readFileSync(new URL('preview.css', web), 'utf8');
  assert.match(css, /nav a\[aria-current="page"\] \{[^}]*underline double/);
  assert.match(css, /@media \(forced-colors: active\) \{\s*nav a\[aria-current="page"\] \{[^}]*double LinkText/);
});

test('UTC midnight stays January 1 across different local dates', () => {
  const previous = process.env.TZ;
  try {
    for (const [zone, localDay] of [['America/Los_Angeles', 31], ['Asia/Seoul', 1]]) {
      process.env.TZ = zone;
      assert.equal(new Date(1735689600000).getDate(), localDay);
      const { location, events, summary } = page('');
      assert.equal(summary.textContent, 'January 1, 2025 · Characters: 0');
      location.hash = '#ko';
      events.hashchange();
      assert.equal(summary.textContent, '2025년 1월 1일 · 글자 수: 0');
    }
  } finally {
    if (previous === undefined) delete process.env.TZ;
    else process.env.TZ = previous;
  }
});
