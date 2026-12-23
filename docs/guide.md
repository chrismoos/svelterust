# SvelteRust guide

This guide shows how to build and deploy an application in Rust-native mode. It assumes some experience with SvelteKit, because routing, pages and navigation work the same way. For applications that keep SvelteKit's own server, see [SvelteKit mode](#sveltekit-mode).

The Rust API is documented in the crate. Run `cargo doc --open -p svelterust` to read it.

## Create an application

Create a Cargo package and add the dependencies:

```sh
cargo new my-app
cd my-app
cargo add svelterust ts-rs
cargo add serde --features derive
cargo add tokio --features macros,rt-multi-thread
cargo add --build svelterust-build
npm init -y
npm pkg set type=module
npm install -D svelterust svelte vite
```

`build.rs` generates code for the routes:

```rust
fn main() {
    svelterust_build::generate();
}
```

`src/main.rs` starts the application:

```rust
mod routes {
    svelterust::routes!();
}

#[tokio::main]
async fn main() {
    svelterust::App::new(routes::bindings(), svelterust::assets!())
        .run()
        .await;
}
```

`vite.config.js` adds the plugin:

```js
import { defineConfig } from 'vite';
import { svelterust } from 'svelterust/vite';

export default defineConfig({
	plugins: [svelterust()]
});
```

`tsconfig.json` uses the generated settings:

```json
{ "extends": "./.svelterust/tsconfig.json" }
```

`src/app.html` is the page template:

```html
<!doctype html>
<html lang="en">
	<head>
		<meta charset="utf-8" />
		%sveltekit.head%
	</head>
	<body>
		<div>%sveltekit.body%</div>
	</body>
</html>
```

`src/routes/+page.server.rs` loads the data for the first page:

```rust
use svelterust::prelude::*;

#[derive(Serialize, TS)]
pub struct PageData {
    message: String,
}

pub async fn load() -> Result<PageData> {
    Ok(PageData {
        message: "Hello from Rust".into(),
    })
}
```

`src/routes/+page.svelte` shows it:

```svelte
<script lang="ts">
	let { data } = $props();
</script>

<h1>{data.message}</h1>
```

Start the development server, which listens on `http://127.0.0.1:3000`:

```sh
npx svelterust dev
```

The `node_modules/`, `.svelterust/` and `build/` directories are generated and must not be committed.

## Project layout

An application is a Cargo package and an npm package in the same directory. Files that are not in the previous section are optional:

```
my-app/
├── Cargo.toml
├── build.rs              svelterust_build::generate()
├── package.json          "imports": { "#lib": "./src/lib", "#lib/*": "./src/lib/*" }
├── vite.config.js        svelterust()
├── tsconfig.json         { "extends": "./.svelterust/tsconfig.json" }
├── static/               copied into the build
└── src/
    ├── main.rs           starts App
    ├── app.html          page template
    ├── error.html        fallback error template
    ├── env.ts            public environment declarations (defineEnvVars)
    ├── hooks.server.rs   server hooks in Rust
    ├── hooks.ts          universal hooks (reroute, transport)
    ├── hooks.client.ts   client hooks (handleError, init)
    ├── service-worker.ts
    ├── params/           parameter matchers in TypeScript
    ├── lib/              #lib modules and shared Rust files
    └── routes/
```

`examples/demo` and `examples/console` are complete applications.

## Routing

Routes are directories under `src/routes`, as in SvelteKit. Pages and layouts are Svelte components. The server files are written in Rust:

| File | Purpose |
|---|---|
| `+page.server.rs`, `+layout.server.rs` | Server loads, form actions and page options |
| `+server.rs` | HTTP endpoints |
| `*.remote.rs` | Remote functions |

`+page.ts` and `+layout.ts` also work. Parameter matchers stay in TypeScript, in `src/params`.

## Loading data

A server load is a function called `load` that returns the data for a page:

```rust
use svelterust::prelude::*;
use super::Params;

#[derive(Serialize, TS)]
pub struct PageData {
    post: Post,
    related: Vec<Post>,
}

pub async fn load(params: Params, State(db): State<Db>, depends: Depends) -> Result<PageData> {
    depends.on("app:posts");
    let post = db.post(&params.slug).await?.ok_or_else(|| error(404, "Not found"))?;
    Ok(PageData { related: db.related(&post).await?, post })
}
```

The arguments are extractors, as in axum. `Params` contains the route parameters, and `State` contains a value that was registered with `App::state`. Other extractors provide the query string, cookies, the parent data and more. Any axum extractor that reads the request head also works.

The page receives the result as its `data` prop. The TypeScript type is generated from the Rust type.

Loads in `+page.ts` run on the server for the first page view and in the browser after that.

## Form actions

Actions are functions in a module called `actions`:

```rust
pub mod actions {
    use super::*;

    #[derive(Deserialize)]
    pub struct NewTodo {
        text: String,
    }

    #[derive(Serialize, TS)]
    pub struct Invalid {
        text: String,
        missing: bool,
    }

    pub async fn create(State(db): State<Db>, Form(input): Form<NewTodo>) -> ActionResult<Todo, Invalid> {
        if input.text.trim().is_empty() {
            return Err(fail(400, Invalid { text: input.text, missing: true }));
        }
        Ok(db.add(&input.text).await?)
    }
}
```

`<form method="POST" action="?/create">` calls this action. An action called `default` handles forms without an action name. The page receives the success or failure value as its `form` prop, and `use:enhance` works as in SvelteKit.

Form posts from other sites are rejected. `App::check_origin(false)` turns this check off.

## Endpoints

`+server.rs` contains one function for each HTTP method:

```rust
use svelterust::prelude::*;

#[allow(non_snake_case)]
pub async fn GET(State(db): State<Db>, Query(q): Query<Search>) -> Json<Vec<Todo>> {
    Json(db.search(&q.text).await)
}
```

For Server-Sent Events, return a stream with `svelterust::sse`:

```rust
use svelterust::axum::response::Response;
use svelterust::futures::{StreamExt, stream};
use svelterust::sse::{Event, sse};

#[allow(non_snake_case)]
pub async fn GET() -> Response {
    let events = stream::iter(0..3).map(|i| Event::default().event("tick").data(i.to_string()));
    sse(events)
}
```

## Remote functions

A component can import a Rust function and call it directly. The functions are in a `*.remote.rs` file, grouped by kind:

```rust
// src/routes/guestbook/data.remote.rs
use svelterust::prelude::*;

pub mod query {
    use super::*;

    pub async fn entries(State(db): State<Db>) -> Result<Vec<Entry>> {
        Ok(db.entries().await)
    }

    pub async fn likes(Arg(id): Arg<u32>, State(db): State<Db>) -> Result<u32> {
        Ok(db.likes(id).await)
    }
}

pub mod command {
    use super::*;

    pub async fn like(Arg(id): Arg<u32>, State(db): State<Db>) -> Result<u32> {
        Ok(db.like(id).await)
    }
}

pub mod form {
    use super::*;

    pub async fn sign(State(db): State<Db>, Form(input): Form<Signature>) -> ActionResult<Signed, String> {
        if input.name.trim().is_empty() {
            return Err(invalid([issue("name", "Enter a name.")]));
        }
        Ok(db.sign(input).await?)
    }
}
```

The component imports the file without `.rs`, for example `import { entries, like } from './data.remote'`.

| Kind | Use |
|---|---|
| `query` | Reads data. |
| `query_batch` | Reads data for many arguments with one request. |
| `query_live` | Keeps sending a value as it changes. |
| `command` | Changes data. |
| `form` | Handles a form, with or without JavaScript. |
| `prerender` | Reads data that is computed once and cached. |
| `socket` | Opens a WebSocket. |

To validate arguments, add a `*.remote.schema.ts` file that exports a schema with the name of each function. Valibot, Zod and ArkType schemas work.

### Live queries

A live query returns a stream, and the component always shows the latest value:

```rust
pub mod query_live {
    use super::*;

    pub async fn stats(State(fleet): State<Fleet>) -> Live<FleetStats> {
        let updates = BroadcastStream::new(fleet.subscribe()).filter_map(|r| async { r.ok() });
        Live::new(updates)
    }
}
```

### Sockets

A socket function runs for as long as the connection is open. The message types are typed in the browser too:

```rust
pub mod socket {
    use super::*;

    pub async fn session(
        socket: Socket<Command, Update>,
        Arg(operator): Arg<String>,
        State(fleet): State<Fleet>,
    ) -> Result<()> {
        let (sender, mut commands) = socket.split();
        let mut feed = fleet.subscribe();
        loop {
            tokio::select! {
                command = commands.recv() => match command {
                    Some(Ok(cmd)) => fleet.apply(&operator, cmd)?,
                    Some(Err(_)) => sender.send(Update::Rejected).await?,
                    None => return Ok(()),
                },
                Ok(update) = feed.recv() => sender.send(update).await?,
            }
        }
    }
}
```

The browser opens the socket with `session.connect(operator)`.

### Remote functions in TypeScript

Remote functions can also be written in TypeScript, in `*.remote.ts` files. They call Rust functions that are registered with `App::function` through the generated `#lib/rust.server` module.

## Streaming

A field with the type `Streamed<T>` is sent after the page. The browser shows the page immediately and receives the value as a promise:

```rust
#[derive(Serialize, TS)]
pub struct PageData {
    title: String,
    comments: Streamed<Vec<Comment>>,
}
```

## Custom types

To send a Rust type to the browser as a class instance, implement `Transport` for it and wrap the field in `Encoded<T>`:

```rust
impl Transport for Vector {
    const NAME: &'static str = "Vector";
    const TS: &'static str = "import('#lib/vector').Vector";
}
```

`src/hooks.ts` creates the instance:

```ts
// src/hooks.ts
export const transport = {
	Vector: { decode: ({ x, y }) => new Vector(x, y) }
};
```

## Errors and redirects

```rust
return Err(error(404, "Not found"));                    // expected App.Error { message }
return Err(error_with(403, MyError { message, code })); // expected custom error body
return Err(redirect(303, "/login"));                    // redirect
let file = std::fs::read_to_string(path)?;              // unexpected 500
```

An expected error shows the nearest `+error.svelte` with its message. An unexpected error is logged, and the visitor sees a page with status 500 and no details.

## Hooks

Server hooks are functions in `src/hooks.server.rs`. `handle` wraps every dynamic request, which makes it the place for authentication and logging. `handle_error`, `handle_fetch` and `init` are also supported.

A value that `handle` adds to the request extensions can be read in any load or action with `Locals<T>`. Universal and client hooks stay in `src/hooks.ts` and `src/hooks.client.ts`.

## Page options

Page options are constants in Rust, or exports in `+page.ts`:

| Rust | TypeScript | Effect |
|---|---|---|
| `SSR` | `ssr` | `false` renders the page only in the browser. |
| `CSR` | `csr` | `false` sends the page without JavaScript. |
| `PRERENDER` | `prerender` | `true` renders the page during the build. |
| `TRAILING_SLASH` | `trailingSlash` | `never`, `always` or `ignore`. The default is `never`. |

The build follows links to find the pages to prerender. For a route with parameters, an `entries` function can list its pages, as in SvelteKit.

## Environment variables

Variables that the browser can read are declared in `src/env.ts` and imported from `$app/env/public`:

```ts
// src/env.ts
import { defineEnvVars } from '@sveltejs/kit/env';

export const variables = defineEnvVars({
	PUBLIC_SITE_NAME: { public: true, schema: (v) => v ?? '(unset)' },
	PUBLIC_BUILD_FLAVOR: { public: true, static: true }
});
```

A variable with `static: true` is fixed at build time. Other variables are read when the server runs. A variable without a `schema` must be set.

All other variables are private and are available only in Rust. `svelterust::env::private("NAME")` reads a variable when the server runs, and `routes::env::static_private::NAME` is fixed at build time.

Release binaries do not read `.env` files at runtime.

## Development

```sh
npx svelterust dev
```

This command serves the application and reloads it when Svelte, TypeScript or Rust files change.

| Command | Effect |
|---|---|
| `npx svelterust sync` | Generates the TypeScript types. |
| `npx svelterust preview` | Runs the release binary. |
| `npx svelterust fmt` | Formats the Rust files in `src/routes`, which `cargo fmt` does not find. |

## Deployment

### Single binary

```sh
npx svelterust build
./target/release/<app>
```

The binary contains the whole application. These environment variables configure it:

| Variable | Default | Effect |
|---|---|---|
| `HOST`, `PORT` | `127.0.0.1`, `3000` | Address of the server |
| `SOCKET_PATH` | | Unix socket to use instead of a port |
| `ORIGIN` | from the `Host` header | Public URL of the site, such as `https://example.com` |
| `PROTOCOL_HEADER`, `HOST_HEADER` | | Proxy headers to use when `ORIGIN` is not set |
| `ADDRESS_HEADER`, `XFF_DEPTH` | | Proxy header with the client address, and the number of trusted proxies |
| `BODY_SIZE_LIMIT` | `2M` | Largest request body |
| `SVELTERUST_JS_WORKERS` | number of CPUs, at most 8 | Number of JavaScript engines |
| `RUST_LOG` | `info` | Log filter |

Behind an HTTPS proxy, set `ORIGIN` or `PROTOCOL_HEADER`. Otherwise the server assumes `http` and rejects form posts. Use the header variables only behind a trusted proxy, because a client can send the same headers.

### Static site

An application without server code at runtime can be exported as files:

```js
import adapter from 'svelterust/adapter-static';

svelterust({ adapter: adapter({ pages: 'build-static', fallback: '200.html' }) });
```

`npx svelterust build` writes the site. `fallback` is the page for routes that cannot be prerendered. Without it, such a route is a build error.

### Inside another Rust program

`App::into_router` returns an axum router. `App::start` returns a server that the program can stop.

## JavaScript engines

Pages render on the server in V8. To build offline, set `RUSTY_V8_ARCHIVE` to the path of a V8 library.

QuickJS makes the binary roughly 70 MB smaller and uses less memory, but it renders components 13–25× slower. It requires a patched crate from this repository:

```toml
[dependencies]
svelterust = { version = "0.1", default-features = false, features = ["quickjs", "external-fetch"] }

[patch.crates-io]
rquickjs-sys = { git = "https://github.com/chrismoos/svelterust" }
```

A binary with both engines uses V8 unless `SVELTERUST_ENGINE=quickjs` is set.

An application with `ssr = false` on every page does not need an engine:

```toml
[dependencies]
svelterust = { version = "0.1", default-features = false }
```

Such an application cannot use prerendering, parameter matchers, a `reroute` hook, `*.remote.ts` files or schemas.

## Plugin options

`svelterust()` in `vite.config.js` accepts these options:

| Option | Default |
|---|---|
| `routes`, `params`, `lib`, `static`, `out` | `src/routes`, `src/params`, `src/lib`, `static`, `build` |
| `appTemplate`, `errorTemplate` | `src/app.html`, `src/error.html` |
| `hooks.client`, `hooks.universal` | `src/hooks.client`, `src/hooks` |
| `serviceWorker`, `registerServiceWorker` | `src/service-worker`, `true` |
| `paths.base`, `paths.assets`, `paths.relative` | `''`, `''`, `true` |
| `version.name`, `version.pollInterval` | build timestamp, `0` |
| `publicPrefix` | `PUBLIC_` |
| `svelte` | options for the Svelte Vite plugin |
| `adapter` | single binary |

## SvelteKit mode

In SvelteKit mode, a normal SvelteKit 3 application runs inside the Rust binary with SvelteKit's own server. Server code stays in TypeScript and can call Rust functions. `examples/kit` is a complete application.

Set the adapter in `vite.config.js`:

```js
// vite.config.js
import { sveltekit } from '@sveltejs/kit/vite';
import adapter from 'svelterust/adapter';
import { defineConfig } from 'vite';

export default defineConfig({ plugins: [sveltekit({ adapter: adapter() })] });
```

Register the Rust functions in `src/main.rs`:

```rust
// src/main.rs
use serde::Serialize;
use svelterust::{KitApp, assets, error};
use ts_rs::TS;

#[derive(Serialize, TS)]
struct User {
    id: u32,
    name: String,
}

#[tokio::main]
async fn main() {
    KitApp::new(assets!())
        .function("user", |id: u32| async move {
            match id {
                1 => Ok(User { id, name: "Ada".into() }),
                _ => Err(error(404, "No such user")),
            }
        })
        .run()
        .await;
}
```

Then call them from server code. `cargo run -- codegen` generates the typed `rust` object, and debug builds also generate it when they start:

```ts
// src/routes/users/[id]/+page.server.ts
import { error } from '@sveltejs/kit';
import { rust } from '#lib/rust.server.ts';
import type { PageServerLoad } from './$types';

export const load: PageServerLoad = async ({ params }) => {
	try {
		return { user: await rust.user(Number(params.id)) };
	} catch {
		error(404, 'Not found');
	}
};
```

For the `#lib` import, add `"imports": { "#lib": "./src/lib", "#lib/*": "./src/lib/*" }` to `package.json`.

`KitApp::routes` adds axum routes in front of the application, for example for WebSockets.

### Development

During `vite dev`, the Rust functions run in a second process:

```sh
PORT=5174 cargo run -- functions
SVELTERUST_FUNCTIONS=http://127.0.0.1:5174 vite dev
```

### Release

```sh
vite build && cargo build --release
./target/release/<app>
```

The binary reads the same `HOST`, `PORT`, `ORIGIN`, proxy and `BODY_SIZE_LIMIT` variables as in Rust-native mode. By default it runs one JavaScript engine, so requests share module state as they do in Node.

### Differences from Node

Most `node:*` modules work. Node streams, `node:http` servers, worker threads and native addons do not. An unsupported function throws an error when it is called. Work that needs these features can be done in a Rust function.
