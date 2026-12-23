# Local changes to rquickjs-sys 0.11.0

`quickjs/quickjs.c` and `quickjs/quickjs.h` contain one addition, which is an async context slot on
`JSContext`. Every promise reaction captures the slot when the reaction is registered and restores it
while its job runs. This applies to both reaction jobs and thenable jobs. `JS_GetAsyncContext` reads
the slot, and `JS_SetAsyncContext` replaces it.

The slot is necessary because QuickJS-ng fires the before and after events of its promise hook only for
thenable jobs, so a promise hook cannot follow `await` continuations. With the slot, `AsyncLocalStorage`
in `packages/svelterust/src/kit/async-hooks.js` keeps its store across `await`, as V8's continuation
data does for Node.

The slot holds `undefined` until something sets it. It is marked for garbage collection and freed with
the context and with each reaction.
