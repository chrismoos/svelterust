#!/usr/bin/env bash
# Runs SvelteKit's own test suites against the svelterust binary.
#
# Usage: tests/sveltekit-suite/run.sh <sveltekit-checkout> [rust|node|adapter-node|both|all]
#
# SUITES=basics,async limits the run to those suites. The script applies harness.patch to the checkout.
set -euo pipefail

kit=$(cd "$1" && pwd)
mode=${2:-rust}
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
apps="$kit/packages/kit/test/apps"
results="$here/results"
mkdir -p "$results"
status=0

if git -C "$kit" apply --reverse --check "$here/harness.patch" 2>/dev/null; then
	echo "harness.patch is already applied"
else
	git -C "$kit" apply "$here/harness.patch"
fi
(cd "$kit" && pnpm install --frozen-lockfile --config.engine-strict=false >/dev/null)
(cd "$repo" && npm install >/dev/null)

target=$(cd "$repo" && cargo metadata --format-version 1 --no-deps | node -e 'process.stdout.write(JSON.parse(require("fs").readFileSync(0)).target_directory)')
case $mode in rust | both | all) (cd "$repo" && cargo build --release --example kit_serve) ;; esac
binary="$target/release/examples/kit_serve"

export KIT_E2E_BUNDLED_CHROMIUM=1
# `vite preview` has no body limit, and one test uploads 10 MB.
export BODY_SIZE_LIMIT=Infinity
export SVELTERUST_ADAPTER="$repo/packages/svelterust/src/kit/adapter.js"

# suite <runtime> <label> <app> <test path> <setup command or :> [VAR=value...]
suite() {
	local runtime=$1 label=$2 app=$3 tests=$4 setup=$5
	shift 5
	if [ -n "${SUITES:-}" ] && [[ ",$SUITES," != *",$label,"* ]]; then return; fi
	local server="" adapter=$SVELTERUST_ADAPTER origin=""
	[ "$runtime" = rust ] && server=$binary
	if [ "$runtime" = adapter-node ]; then
		server=$(command -v node)
		adapter="$kit/packages/adapter-node/index.js"
		origin=1
	fi
	local log="$results/$runtime-$label.txt"
	(cd "$apps/$app" && eval "$setup" && env SVELTERUST="$server" SVELTERUST_ADAPTER="$adapter" SVELTERUST_ORIGIN_FROM_PORT="$origin" "$@" npx playwright test $tests --reporter=line --workers=4 >"$log" 2>&1) || true
	printf '%-12s %-30s %s\n' "$runtime" "$label" "$(grep -E '^\s+[0-9]+ (passed|failed|flaky|skipped)' "$log" | tr -s ' ' | tr '\n' ' ')"
	if [ "$runtime" = rust ]; then
		node "$here/check.mjs" "$label" "$log" || status=1
	fi
}

run_all() {
	local runtime=$1
	suite "$runtime" basics basics test/playwright 'node test/playwright/setup.js' PUBLIC_PRERENDERING=false
	for app in async embed hash-based-routing no-csr no-ssr options-3 prerendered-app-error-pages writes; do
		suite "$runtime" "$app" "$app" "" :
	done
	suite "$runtime" options-relative options "" : PATHS_RELATIVE=true
	suite "$runtime" options-absolute options "" : PATHS_RELATIVE=false
	suite "$runtime" options-assets options "" : PATHS_ASSETS=https://cdn.example.com/stuff
	suite "$runtime" options-2-dynamic-env options-2 "" : NODE_ENV=custom DYNAMIC_PUBLIC_ENV=true
	suite "$runtime" options-2-service-worker options-2 "" : REGISTER_SERVICE_WORKER=true
}

case $mode in
	rust) run_all rust ;;
	node) run_all node ;;
	adapter-node) run_all adapter-node ;;
	both) run_all node && run_all rust ;;
	all) run_all node && run_all adapter-node && run_all rust ;;
	*) echo "unknown mode $mode" >&2 && exit 1 ;;
esac
echo "Full logs are in $results"
exit $status
