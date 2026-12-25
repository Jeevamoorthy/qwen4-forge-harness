import assert from 'node:assert/strict';
import { createRefStore } from '../dom_refs.js';
import { performFill, performFillForm, performCheck, performSelect, performWait, getPageState, extractCards } from '../dom_actions.js';

const store = createRefStore({});
store.beginGeneration();

const events = [];
const input = {
  tagName: 'INPUT',
  isConnected: true,
  value: '',
  getAttribute: (k) => (k === 'type' ? 'text' : null),
  focus: () => {},
  dispatchEvent: (e) => events.push(e.type),
};
const editable = {
  tagName: 'DIV',
  isConnected: true,
  textContent: '',
  getAttribute: (k) => (k === 'contenteditable' ? 'true' : null),
  focus: () => {},
  dispatchEvent: (e) => events.push(`ce:${e.type}`),
};
const checkbox = {
  tagName: 'INPUT',
  isConnected: true,
  checked: false,
  getAttribute: (k) => (k === 'type' ? 'checkbox' : null),
  dispatchEvent: (e) => events.push(`cb:${e.type}`),
};
const select = {
  tagName: 'SELECT',
  isConnected: true,
  value: 'a',
  options: [
    { value: 'a', text: 'Alpha', selected: true },
    { value: 'b', text: 'Beta', selected: false },
  ],
  getAttribute: () => null,
  dispatchEvent: (e) => events.push(`sel:${e.type}`),
};

const rInput = store.register(input);
const rEdit = store.register(editable);
const rCb = store.register(checkbox);
const rSel = store.register(select);

const f1 = performFill(store, rInput, 'hello@example.com', { generation: 1 });
assert.equal(f1.ok, true);
assert.equal(f1.verified, true);
assert.equal(input.value, 'hello@example.com');
assert.equal(f1.trusted, false);

const f2 = performFill(store, rEdit, 'Cover letter', { generation: 1 });
assert.equal(f2.ok, true);
assert.equal(editable.textContent, 'Cover letter');

const c1 = performCheck(store, rCb, true, { generation: 1 });
assert.equal(c1.ok, true);
assert.equal(checkbox.checked, true);

const s1 = performSelect(store, rSel, ['Beta'], 'label', { generation: 1 });
assert.equal(s1.ok, true);
assert.equal(select.value, 'b');

const batch = performFillForm(store, [{ ref: rInput, value: 'a@b.com' }, { ref: rEdit, value: 'Updated' }], { generation: 1 });
assert.equal(batch.ok, true);
assert.equal(batch.filled, 2);

// Stale ref rejected in fill
const stale = performFill(store, rInput, 'nope', { generation: 99 });
assert.equal(stale.ok, false);
assert.equal(stale.code, 'STALE_REF');

// Bounded wait resolves
let ticks = 0;
const fakeDoc = {
  readyState: 'loading',
  body: {
    get innerText() {
      ticks += 1;
      return ticks >= 2 ? 'Application submitted' : 'Submitting...';
    },
  },
};
const wOk = await performWait({ doc: fakeDoc, condition: 'text', text: 'Application submitted', timeoutMs: 1000, pollMs: 20 });
assert.equal(wOk.ok, true);

// Bounded wait times out
const wFail = await performWait({ doc: { readyState: 'loading', body: { innerText: 'still loading' } }, condition: 'text', text: 'Done', timeoutMs: 120, pollMs: 25 });
assert.equal(wFail.ok, false);
assert.equal(wFail.code, 'TIMEOUT');

// getPageState detects ready vs blocked
assert.equal(
  getPageState({ doc: { readyState: 'complete', title: 'Jobs', body: { innerText: 'AI Engineer jobs' }, querySelector: () => null }, win: { location: { href: 'https://in.indeed.com/jobs' } } }).status,
  'ready'
);
assert.equal(
  getPageState({ doc: { readyState: 'complete', title: 'Blocked', body: { innerText: 'Request Blocked Cloudflare' }, querySelector: () => null }, win: { location: { href: 'https://in.indeed.com/' } } }).status,
  'blocked'
);

// extractCards extracts jk, title, company, location, salary, easily_apply
const fakeCard = {
  innerText: 'Machine Learning Engineer\nAidaptive\nRemote\nEasily apply\n₹8,00,000 a year',
  getAttribute: (k) => (k === 'data-jk' ? 'abc123def456' : null),
  querySelector: (sel) => {
    if (sel.includes('company-name')) return { innerText: 'Aidaptive' };
    if (sel.includes('text-location')) return { innerText: 'Remote' };
    if (sel.includes('salary-snippet')) return { innerText: '₹8,00,000 a year' };
    if (sel.includes('h2 a span')) return { innerText: 'Machine Learning Engineer' };
    if (sel.includes('h2 a')) return { innerText: 'Machine Learning Engineer', href: 'https://in.indeed.com/viewjob?jk=abc123def456', getAttribute: () => null };
    return null;
  },
};
const extracted = extractCards({ doc: { querySelectorAll: () => [fakeCard] } });
assert.equal(extracted.count, 1);
assert.equal(extracted.cards[0].jk, 'abc123def456');
assert.equal(extracted.cards[0].title, 'Machine Learning Engineer');
assert.equal(extracted.cards[0].company, 'Aidaptive');
assert.equal(extracted.cards[0].location, 'Remote');
assert.equal(extracted.cards[0].salary, '₹8,00,000 a year');
assert.equal(extracted.cards[0].easily_apply, true);

console.log('actions.test.mjs passed');
