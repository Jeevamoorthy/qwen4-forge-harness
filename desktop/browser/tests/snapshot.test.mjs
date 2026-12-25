import assert from 'node:assert/strict';
import { createRefStore } from '../dom_refs.js';
import { takeSnapshot, findInSnapshot } from '../dom_snapshot.js';

const makeEl = (tag, attrs = {}, extra = {}) => ({
  tagName: tag.toUpperCase(),
  isConnected: true,
  disabled: false,
  getAttribute: (k) => attrs[k] ?? null,
  getBoundingClientRect: () => ({ left: 10, top: 10, width: 100, height: 30 }),
  contains: () => false,
  ...extra,
});

const email = makeEl('input', { type: 'email', 'aria-label': 'Email address' }, { value: '' });
const pass = makeEl('input', { type: 'password', 'aria-label': 'Password' }, { value: 'super-secret' });
const btn = makeEl('button', {}, { innerText: 'Submit Application' });

const fakeDoc = {
  title: 'Indeed Apply',
  readyState: 'complete',
  body: { innerText: 'Email address\nPassword\nSubmit Application' },
  querySelectorAll: (sel) => {
    if (sel.includes('role="dialog"')) return [];
    if (sel === '*') return [];
    return [email, pass, btn];
  },
  elementFromPoint: () => null,
};
const fakeWin = {
  location: { href: 'https://in.indeed.com/apply' },
  getComputedStyle: () => ({ visibility: 'visible', display: 'block', opacity: '1' }),
};

const store = createRefStore({});
const snap = takeSnapshot(store, { doc: fakeDoc, win: fakeWin, tab_id: 'tab_test1' });

assert.equal(snap.tab_id, 'tab_test1');
assert.equal(snap.generation, 1);
assert.equal(snap.elements.length, 3);
// Password value MUST NEVER leak
const passEntry = snap.elements.find((e) => e.name === 'Password');
assert.equal(passEntry.value, '***');

const found = findInSnapshot(store, 'email');
assert.equal(found.found, true);
assert.equal(found.ref, '@e1');
assert.equal(found.generation, 1);

console.log('snapshot.test.mjs passed');
