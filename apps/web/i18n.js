'use strict';

// The hash also selects the matching static section without JavaScript.
const draft = document.querySelector('#draft');
const summary = document.querySelector('#summary');

function switchLanguage(navigating = false) {
  const lang = location.hash === '#ko' ? 'ko' : 'en';
  const section = document.querySelector('#' + lang);
  const message = key => section.querySelector(`[data-key="${key}"]`).textContent;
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
    section.focus();
  }
}

window.addEventListener('hashchange', () => switchLanguage(true));
switchLanguage();
