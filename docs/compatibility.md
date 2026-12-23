# SvelteKit compatibility

In SvelteKit mode, an application runs SvelteKit's own server, so its features come from the installed SvelteKit version. See [SvelteKit mode](#sveltekit-mode) for the results of the SvelteKit test suites.

The rest of this page describes Rust-native mode. Pages and client code behave as in SvelteKit 3. Server code is written in Rust with a matching API.

## Same as SvelteKit

- Routing, including parameters, matchers, groups and layout resets
- Universal loads and `invalidate`
- Client navigation, preloading, shallow routing and snapshots
- `use:enhance`, and forms that work without JavaScript
- Prerendering, page options and service workers
- `$app/state`, `$app/navigation`, `$app/forms`, `$app/paths`, `$app/env`, `$app/env/public`, `$app/manifest` and `$app/types`
- Universal and client hooks
- Cookie defaults, CSRF checks and Content Security Policy
- The deployment variables of `adapter-node`, and `adapter-static`

## Written in Rust

| SvelteKit | SvelteRust |
|---|---|
| `load` in `+page.server.ts` | `load` in `+page.server.rs` |
| `actions` | `pub mod actions` |
| `+server.ts` | `+server.rs`, with axum handlers |
| `event.params`, `event.url`, `event.cookies` | The `Params`, `Url` and `Cookies` extractors |
| `event.locals` | `Locals<T>` |
| `event.platform` | Any axum extractor |
| `getRequestEvent()` | `request_event()` |
| `error()`, `redirect()`, `fail()`, `invalid()` | Functions with the same names |
| Promises in load data | `Streamed<T>` |
| `transport` | `Encoded<T>`, with `decode` in `src/hooks.ts` |
| `hooks.server.ts` | `src/hooks.server.rs` |
| `sequence()` | `Sequence` |
| `$app/env/private` | `svelterust::env::private` and `routes::env::static_private` |
| `query`, `command`, `form`, `prerender` | Modules with the same names in `*.remote.rs` |
| `query.batch`, `query.live` | `query_batch` and `query_live` |

SvelteRust also has typed WebSockets, which SvelteKit does not have.

## Differences

- `+page.server.ts`, `+layout.server.ts` and `+server.ts` are build errors, and so is importing `$app/env/private`.
- Rust forms use flat field names. Nested and typed fields work in `*.remote.ts` forms.
- `query.live` is available in `*.remote.rs` but not in `*.remote.ts`.
- In a `*.remote.ts` function, `getRequestEvent()` has empty `params`, `route` and `locals`, because routing and hooks run in Rust.

## SvelteKit mode

These are the numbers of passing tests from the SvelteKit 3.1.0 test suites. V8 and QuickJS give the same results.

| Suite | Node | SvelteRust |
|---|---|---|
| `basics` | 704 | 698 |
| `async` | 215 | 215 |
| `options` | 82 | 62 |
| `options-2` | 45 | 44 |
| Other suites | 35 | 35 |
| Total | 1081 | 1054 |

The 27 failing tests also fail on SvelteKit's own `adapter-node`. They check behavior of `vite preview` or of a test adapter, not of a deployed application. `tests/sveltekit-suite/known-failures.json` gives the reason for each one.

To run the suites, use `tests/sveltekit-suite/run.sh <sveltekit-checkout> both`.

### Runtime

The binary provides the standard Web APIs and most `node:*` modules. Node streams, `node:http` servers, worker threads and native addons are not supported. Environment variables come only from the process, and `.env` files are not read at runtime.
