# svelterust-build

`svelterust-build` is the build-script crate for SvelteRust. It scans `src/routes` and
`src/**/*.remote.rs`, finds the loads, actions, endpoints, page options and remote functions in the
Rust files, and writes the bindings that `svelterust::routes!()` includes.

Call it from the build script of the application:

```rust
// build.rs
fn main() {
    svelterust_build::generate();
}
```

A release build embeds the output of `vite build`, so it fails when `build/manifest.json` is missing.
The `SVELTERUST_WEB_BUILD` environment variable changes this behavior. When it is set to `run`, the
build script runs `vite build` first. When it is set to `skip`, the crate compiles without web assets.
