# SvelteRust

SvelteRust is a web framework for Svelte 5 pages with a Rust server. Routing, server rendering and
navigation work as in SvelteKit 3, and the application compiles to a single binary.

There are two ways to use it:

- In Rust-native mode, the server code is written in Rust, next to the Svelte pages. TypeScript types
  are generated from the Rust types.
- In SvelteKit mode, an existing SvelteKit 3 application runs inside the Rust binary and can call Rust
  functions.

## Quick start

SvelteRust requires Rust 1.91 or newer and Node.js 20 or newer.

To run the demo application, run these commands from a checkout of this repository:

```sh
npm install
cd examples/demo
npm run dev        # Vite HMR dev server and Rust server on http://127.0.0.1:3000
```

To build a release binary that contains the web output, run these commands from the same directory:

```sh
npm run build      # vite build, prerender, cargo build --release
../../target/release/svelterust-demo
```

To start a new application, see [Create an application](docs/guide.md#create-an-application).

## Rust-native example

A server load returns the data for a page. This load finds a blog post by its slug and returns a 404
error when the post does not exist:

```rust
// src/routes/blog/[slug]/+page.server.rs
use svelterust::prelude::*;
use super::Params;

#[derive(Serialize, TS)]
pub struct PageData {
    title: String,
}

pub async fn load(params: Params, State(db): State<Db>) -> Result<PageData> {
    let post = db.post(&params.slug).ok_or_else(|| error(404, "No such post"))?;
    Ok(PageData { title: post.title })
}
```

The page receives the returned value as its `data` prop, typed from `PageData`:

```svelte
<!-- src/routes/blog/[slug]/+page.svelte -->
<script lang="ts">
	import type { PageProps } from './$types';
	let { data }: PageProps = $props();
</script>

<h1>{data.title}</h1>
```

## Live data from Rust

A live query sends values from a Rust stream to a Svelte component. This one uses the `tokio-stream`
crate to send each new reading from a sensor:

```rust
// src/routes/sensor.remote.rs
use svelterust::prelude::*;
use tokio::sync::watch;
use tokio_stream::wrappers::WatchStream;

pub mod query_live {
    use super::*;

    pub async fn temperature(State(sensor): State<watch::Receiver<f64>>) -> Live<f64> {
        Live::new(WatchStream::new(sensor))
    }
}
```

The component imports the function and shows the latest value:

```svelte
<!-- src/routes/+page.svelte -->
<script lang="ts">
	import { temperature } from './sensor.remote';
	const reading = temperature();
</script>

<p>{await reading} °C</p>
```

The first value is part of the server-rendered page. Later values arrive as Server-Sent Events, and
the browser reconnects when the connection is lost. For messages in both directions, use a
[socket](docs/guide.md#sockets).

## SvelteKit mode example

The Vite configuration selects the SvelteRust adapter:

```js
// vite.config.js
import { sveltekit } from '@sveltejs/kit/vite';
import adapter from 'svelterust/adapter';
import { defineConfig } from 'vite';

export default defineConfig({ plugins: [sveltekit({ adapter: adapter() })] });
```

The Rust program registers the functions that the application can call, and then serves the
application:

```rust
// src/main.rs
#[tokio::main]
async fn main() {
    svelterust::KitApp::new(svelterust::assets!())
        .function("greet", |name: String| async move { Ok(format!("Hello, {name}")) })
        .run()
        .await;
}
```

A server load calls the function through the generated `rust` object:

```ts
// src/routes/+page.server.ts
import { rust } from '#lib/rust.server.ts';

export const load = async () => ({ greeting: await rust.greet('SvelteKit') });
```

## Examples

Run `npm install` at the repository root first, and then run each example from its own directory.

| Example | Mode | Description | Run |
|---|---|---|---|
| [`examples/demo`](examples/demo) | Rust-native | Every feature, each on its own route | `npm run dev` |
| [`examples/console`](examples/console) | Rust-native | Live data with a live query and WebSockets | `npm start` |
| [`examples/kit`](examples/kit) | SvelteKit | A SvelteKit application that calls Rust functions | `npm run build:web && npm start` |

## Documentation

- [Guide](docs/guide.md)
- [SvelteKit compatibility](docs/compatibility.md)
- [Architecture](docs/architecture.md)
- [Benchmarks](bench/README.md)
- Rust API, with `cargo doc --open -p svelterust`

## Testing

```sh
make test          # fmt, clippy, web builds, Rust tests, Vitest, svelte-check, Playwright
make test-quickjs  # demo Rust and Playwright suites on QuickJS, plus crate without V8
make fmt           # cargo fmt and route-file formatting
```

## License

SvelteRust is available under the MIT license in [LICENSE](LICENSE). The `rquickjs-sys` bindings and
the QuickJS sources in `vendor/rquickjs-sys` keep their own MIT licenses, which are in
`vendor/rquickjs-sys/LICENSE` and `vendor/rquickjs-sys/quickjs/LICENSE`. The client runtime includes
code adapted from SvelteKit, which is credited in [NOTICE](NOTICE).
