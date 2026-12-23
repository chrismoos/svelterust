# SvelteRust demo

The demo application shows each SvelteRust feature on its own route. It also contains the integration
tests for Rust-native mode.

Run these commands from `examples/demo`:

```sh
npm run dev      # development server on http://127.0.0.1:3000
npm run build    # release binary at ../../target/release/svelterust-demo
npm run check    # type generation and svelte-check
npm test         # Playwright suite against the release binary, under /app, and behind a proxy
npm run test:dev # development HMR tests via svelterust dev
cargo test       # in-process server tests (run npm run build:web first)
```

The `/features` page lists all routes. The password for the `/login` page is `hunter2`.
