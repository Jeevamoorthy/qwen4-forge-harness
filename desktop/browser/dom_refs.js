// Generation-aware element reference store for Qwen4 Forge in-app browser.
// Rejects stale @eN refs after navigation, DOM re-snapshot, or element detachment.

export function createRefStore(globalObj = globalThis) {
  if (!globalObj.__forgeBrowser) {
    globalObj.__forgeBrowser = {
      generation: 0,
      refs: new Map(),
      lastSnapshot: null,
    };
  }
  const store = globalObj.__forgeBrowser;

  return {
    get generation() {
      return store.generation;
    },
    beginGeneration() {
      store.generation += 1;
      store.refs.clear();
      return store.generation;
    },
    register(el) {
      const ref = `@e${store.refs.size + 1}`;
      store.refs.set(ref, el);
      return ref;
    },
    resolve(ref, expectedGeneration) {
      if (typeof ref !== 'string' || !/^@e\d+$/.test(ref)) {
        return { ok: false, code: 'INVALID_PARAMS', message: `Invalid ref format: ${ref}` };
      }
      if (expectedGeneration !== undefined && expectedGeneration !== store.generation) {
        return {
          ok: false,
          code: 'STALE_REF',
          message: `Ref ${ref} is from generation ${expectedGeneration}, current is ${store.generation}. Take a new snapshot.`,
        };
      }
      const el = store.refs.get(ref);
      if (!el) {
        return {
          ok: false,
          code: 'STALE_REF',
          message: `Ref ${ref} not found in generation ${store.generation}. Take a new snapshot.`,
        };
      }
      if (el.isConnected === false) {
        return {
          ok: false,
          code: 'STALE_REF',
          message: `Element ${ref} was detached from DOM. Take a new snapshot.`,
        };
      }
      return { ok: true, el, generation: store.generation };
    },
    saveSnapshot(snapshot) {
      store.lastSnapshot = snapshot;
    },
    getLastSnapshot() {
      return store.lastSnapshot;
    },
  };
}
