#!/usr/bin/env bash
# Usage: bench/run.sh [config...]
# Servers run on CPUs 0-5 and oha on CPUs 6-11 by default.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/.." && pwd)
out=${BENCH_OUT:-$here/results}
duration=${DURATION:-20s}
concurrency=${CONCURRENCY:-64}
server_cpus=${SERVER_CPUS:-0-5}
load_cpus=${LOAD_CPUS:-6-11}
pages=(hello render data file.txt)
configs=("$@")
[ ${#configs[@]} -eq 0 ] && configs=(node kit-v8-1 kit-v8-6 kit-qjs-1 kit-qjs-6 native-v8-1 native-v8-6 native-qjs-1 native-qjs-6)
mkdir -p "$out"

target=$(cd "$here" && cargo metadata --format-version 1 --no-deps | node -e 'process.stdout.write(JSON.parse(require("fs").readFileSync(0)).target_directory)')
bin=$out/bin
mkdir -p "$bin"

(cd "$repo" && npm install >/dev/null)
(cd "$here/kit" && npx vite build -l warn >/dev/null && BENCH_ADAPTER=node npx vite build -l warn >/dev/null)
(cd "$here/native" && npx vite build -l warn >/dev/null)
(cd "$here" && cargo build -q --release -p svelterust-bench-kit -p svelterust-bench-native)
cp "$target/release/svelterust-bench-kit" "$bin/kit"
cp "$target/release/svelterust-bench-native" "$bin/native"

# bench <config> <port> <dir> <command...>
bench() {
	local name=$1 port=$2 dir=$3
	shift 3
	(cd "$dir" && exec env PORT="$port" HOST=127.0.0.1 ORIGIN="http://127.0.0.1:$port" RUST_LOG=warn taskset -c "$server_cpus" "$@") >"$out/$name.server.log" 2>&1 &
	local pid=$!
	for _ in $(seq 100); do curl -sf -o /dev/null "http://127.0.0.1:$port/hello" && break; sleep 0.1; done
	for page in "${pages[@]}"; do
		local url="http://127.0.0.1:$port/$page"
		taskset -c "$load_cpus" oha -z 5s -c "$concurrency" --no-tui "$url" >/dev/null
		(while kill -0 "$pid" 2>/dev/null; do ps -o rss= -p "$pid"; sleep 0.25; done) >"$out/$name.$page.rss" &
		local sampler=$!
		taskset -c "$load_cpus" oha -z "$duration" -c "$concurrency" --no-tui --output-format json "$url" >"$out/$name.$page.json"
		kill "$sampler" 2>/dev/null || true
		node "$here/summarize.mjs" "$name" "$page" "$out/$name.$page.json" "$out/$name.$page.rss"
	done
	kill "$pid"
	wait "$pid" 2>/dev/null || true
}

port=4200
for config in "${configs[@]}"; do
	port=$((port + 1))
	case $config in
		node) bench node $port "$here/kit" node build-node ;;
		kit-v8-1) SVELTERUST_JS_WORKERS=1 bench kit-v8-1 $port "$here/kit" "$bin/kit" ;;
		kit-v8-6) SVELTERUST_JS_WORKERS=6 bench kit-v8-6 $port "$here/kit" "$bin/kit" ;;
		kit-qjs-1) SVELTERUST_ENGINE=quickjs SVELTERUST_JS_WORKERS=1 bench kit-qjs-1 $port "$here/kit" "$bin/kit" ;;
		kit-qjs-6) SVELTERUST_ENGINE=quickjs SVELTERUST_JS_WORKERS=6 bench kit-qjs-6 $port "$here/kit" "$bin/kit" ;;
		native-v8-1) SVELTERUST_JS_WORKERS=1 bench native-v8-1 $port "$here/native" "$bin/native" ;;
		native-v8-6) SVELTERUST_JS_WORKERS=6 bench native-v8-6 $port "$here/native" "$bin/native" ;;
		native-qjs-1) SVELTERUST_ENGINE=quickjs SVELTERUST_JS_WORKERS=1 bench native-qjs-1 $port "$here/native" "$bin/native" ;;
		native-qjs-6) SVELTERUST_ENGINE=quickjs SVELTERUST_JS_WORKERS=6 bench native-qjs-6 $port "$here/native" "$bin/native" ;;
		*) echo "unknown config $config" >&2 && exit 1 ;;
	esac
done
