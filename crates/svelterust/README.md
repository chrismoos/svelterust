# svelterust

`svelterust` is the Rust runtime for SvelteRust. It provides routing, server loads, form actions,
endpoints, remote functions, hooks, cookies and streaming. It renders pages on the server in an
embedded V8 or QuickJS engine, and it generates TypeScript declarations from Rust types.

This program serves an application:

```rust
mod routes {
    svelterust::routes!();
}

#[tokio::main]
async fn main() {
    svelterust::App::new(routes::bindings(), svelterust::assets!()).run().await;
}
```

An application also requires the `svelterust-build` crate in its `build.rs` and the `svelterust` npm
package. The [guide](https://github.com/chrismoos/svelterust/blob/master/docs/guide.md) shows how to create one.
