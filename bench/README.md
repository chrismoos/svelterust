# Benchmarks

The benchmarks serve the same four pages from SvelteKit on Node, from SvelteKit mode in the Rust binary
and from Rust-native mode. The two Rust modes are measured on both V8 and QuickJS.

| Page | Content |
|---|---|
| `/hello` | The page contains one heading and measures the minimum cost of a request and a render. |
| `/render` | The page renders 500 table rows with `bench/shared/RenderPage.svelte`. |
| `/data` | A server load returns 2,000 rows, and the page renders them inline. |
| `/file.txt` | The file is a 4 KB static file. |

`bench/kit` is a SvelteKit 3 application. It is built with `@sveltejs/adapter-node` for Node and with
`svelterust/adapter` for SvelteKit mode. `bench/native` is a Rust-native application that creates the
same `/data` rows in Rust.

## Running

```sh
bench/run.sh                   # all configurations
bench/run.sh node native-v8-6  # selected configurations
```

The script builds each target, runs the server on CPUs 0–5 and runs the `oha` load generator on CPUs
6–11. Each measurement has a 5 s warm-up and then runs for 20 s with 64 connections. The `DURATION`,
`CONCURRENCY`, `SERVER_CPUS` and `LOAD_CPUS` environment variables change these values. The script
writes results and logs to `bench/results`.

These configurations are available:

| Config | Server |
|---|---|
| `node` | `node build-node`, as a single Node process |
| `kit-v8-1`, `kit-v8-6` | SvelteKit mode with 1 or 6 V8 engines |
| `kit-qjs-1`, `kit-qjs-6` | SvelteKit mode with 1 or 6 QuickJS engines, selected with `SVELTERUST_ENGINE=quickjs` |
| `native-v8-1`, `native-v8-6` | Rust-native mode with 1 or 6 V8 engines |
| `native-qjs-1`, `native-qjs-6` | Rust-native mode with 1 or 6 QuickJS engines |

## Results

These results are from a single run of `bench/run.sh` on 12 aarch64 CPUs under Linux with SvelteKit 3.1.0,
Svelte 5.57.2 and Node 22.19.0. The table lists requests per second:

| Page | Node | Kit V8 ×1 | Kit V8 ×6 | Kit QuickJS ×1 | Kit QuickJS ×6 | Native V8 ×1 | Native V8 ×6 | Native QuickJS ×1 | Native QuickJS ×6 |
|---|---|---|---|---|---|---|---|---|---|
| `/hello` | 10,115 | 24,960 | 61,755 | 1,636 | 2,781 | 38,005 | 60,698 | 20,794 | 59,672 |
| `/render` | 947 | 1,418 | 5,689 | 68 | 17 | 1,447 | 7,902 | 112 | 631 |
| `/data` | 215 | 229 | 890 | 10 | 55 | 941 | 1,670 | 38 | 234 |
| `/file.txt` | 4,026 | 333,997 | 246,480 | 35,994 | 175,326 | 163,294 | 212,239 | 272,654 | 304,317 |

The table below lists the peak resident memory of each server under load:

| Server | Peak memory |
|---|---|
| Node | 195–235 MB |
| V8, 1 engine | 130–270 MB |
| V8, 6 engines | 470–880 MB |
| QuickJS, small pages | 30–90 MB |
| QuickJS, `/data` | 270–440 MB |

The results are approximate and vary between runs. The `/file.txt` result is limited mostly by the
load generator and not by the server. Across runs, V8 renders pages with many components 13–25× faster
than QuickJS. A QuickJS binary is roughly 70 MB smaller than a V8 binary and uses less memory.
