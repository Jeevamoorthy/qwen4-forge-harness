import assert from 'node:assert/strict';
import { createRefStore } from '../dom_refs.js';

const fakeWin = {};
const store = createRefStore(fakeWin);

const g1 = store.beginGeneration();
assert.equal(g1, 1);

const el1 = { tagName: 'INPUT', isConnected: true };
const r1 = store.register(el1);
assert.equal(r1, '@e1');

const ok = store.resolve('@e1', 1);
assert.equal(ok.ok, true);
assert.equal(ok.el, el1);

// Stale generation must fail
const staleGen = store.resolve('@e1', 0);
assert.equal(staleGen.ok, false);
assert.equal(staleGen.code, 'STALE_REF');

// Invalid ref format must fail
const badRef = store.resolve('forge-123', 1);
assert.equal(badRef.ok, false);
assert.equal(badRef.code, 'INVALID_PARAMS');

// Detached element must fail
el1.isConnected = false;
const detached = store.resolve('@e1', 1);
assert.equal(detached.ok, false);
assert.equal(detached.code, 'STALE_REF');

// New generation invalidates old refs
const g2 = store.beginGeneration();
assert.equal(g2, 2);
assert.equal(store.resolve('@e1', 1).code, 'STALE_REF');
assert.equal(store.resolve('@e1', 2).code, 'STALE_REF');

console.log('refs.test.mjs passed');
