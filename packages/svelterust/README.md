# svelterust

`svelterust` is the JavaScript package for SvelteRust. It contains the Vite plugin, the SvelteKit 3
adapter, the static adapter, the client router, the server renderer and the `$app/*` modules.

Add the plugin to the Vite configuration:

```js
// vite.config.js
import { defineConfig } from 'vite';
import { svelterust } from 'svelterust/vite';

export default defineConfig({ plugins: [svelterust()] });
```

`vite build` then writes `build/client`, `build/server/ssr.js` and `build/manifest.json`.

The package also provides the `svelterust` command:

```sh
npx svelterust dev     # Vite HMR dev server, SSR watch build, and restarting Rust server
npx svelterust build   # vite build, prerender, and cargo build --release
```

An application also requires the `svelterust` crate and, in Rust-native mode, the
`svelterust-build` crate. The [guide](https://github.com/chrismoos/svelterust/blob/master/docs/guide.md) shows how to create one.
