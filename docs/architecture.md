# Architecture

This page gives an overview of how SvelteRust fits together. The details are in the code and in the crate documentation, which `cargo doc --open` shows.

```
            src/routes, src/**/*.remote.rs, src/hooks.*
                 │                              │
        ┌────────▼────────┐            ┌────────▼─────────┐
        │  Vite plugin    │            │ svelterust-build │   (build.rs)
        │ packages/...    │            │ crates/...-build │
        └───┬────────┬────┘            └────────┬─────────┘
  client    │        │ build/manifest.json      │ OUT_DIR/svelterust_routes.rs
  bundle    │        │ build/server/ssr.js      │ (route modules, Params, bindings())
            │   ┌────▼──────────────────────────▼────┐
            │   │        svelterust runtime          │
            │   │  axum · loads · actions · JS engine│
            │   └────────────────┬───────────────────┘
            │                    │ HTML + hydration payload, __data.json, /_app/remote/*
        ┌───▼────────────────────▼───┐
        │ browser: client router     │
        └────────────────────────────┘
```

## Build

Two tools read `src/routes`. The Vite plugin compiles the Svelte components, once for the browser and once for the server. `svelterust-build` runs from `build.rs` and generates the Rust code that registers the loads, actions, endpoints and remote functions.

`build/manifest.json` connects the two halves. The runtime reads it at startup and matches each page with its Rust handlers.

## Requests

Static files and prerendered pages are served first. Every other request passes through the `handle` hook and is then matched to a route.

For a page, the server loads run in Rust and at the same time, unless one waits for its parent. A JavaScript engine then runs the universal loads and renders the components. The response contains the HTML and the data, so the browser can continue without loading the data again.

When the visitor follows a link, the browser requests only the data. The server runs only the loads with inputs that changed.

## JavaScript engines

Pages render in a pool of embedded JavaScript engines, which are V8 or QuickJS. Rust code never runs inside them. When JavaScript calls `fetch` for a URL of the same site, the request is handled inside the process and does not use the network.

## Types

The Rust types of loads, actions and remote functions are converted to TypeScript declarations. A debug build updates them when it starts, so an editor reports a mismatch between a component and its Rust handler.

## SvelteKit mode

In SvelteKit mode, the adapter bundles SvelteKit's own server, and the binary runs that server in a JavaScript engine. Rust serves the static files and any mounted axum routes, and passes all other requests to SvelteKit. The server code calls registered Rust functions directly, without a network request.
