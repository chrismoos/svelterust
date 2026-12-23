# Everything builds in release mode, except the `svelterust dev` tests, which need a debug build.

DEMO := examples/demo
KIT := examples/kit
CONSOLE := examples/console
FMT_ROUTES := node packages/svelterust/bin/svelterust.js fmt

.PHONY: test test-quickjs unit check e2e lint fmt web

test: lint unit check e2e

# `cargo fmt` cannot reach the route files.
fmt:
	cargo fmt --all
	$(FMT_ROUTES) $(DEMO)/src $(KIT)/src $(CONSOLE)/src

web:
	cd $(DEMO) && npm run build:web
	cd $(KIT) && npm run build:web
	cd $(CONSOLE) && npm run build:web

unit: web
	cargo test --workspace --release
	npm test -w svelterust
	node --test tests/sveltekit-suite/check.test.mjs

check: web
	cd $(DEMO) && npm run check
	cd $(KIT) && npm run check
	cd $(CONSOLE) && npm run check

e2e:
	cd $(DEMO) && npm test
	cd $(DEMO) && npm run test:dev
	cd $(DEMO) && npm run test:preview
	cd $(KIT) && npx playwright test
	cd $(CONSOLE) && npx playwright test

lint:
	cargo fmt --all --check
	$(FMT_ROUTES) --check $(DEMO)/src $(KIT)/src $(CONSOLE)/src
	SVELTERUST_WEB_BUILD=skip cargo clippy --release --workspace --all-targets -- -D warnings

test-quickjs: web
	SVELTERUST_ENGINE=quickjs cargo test --release -p svelterust-demo
	cd $(DEMO) && SVELTERUST_ENGINE=quickjs npx playwright test
	cargo test --release -p svelterust --no-default-features --features external-fetch,quickjs --lib
	cargo clippy --release -p svelterust --no-default-features --features external-fetch,quickjs -- -D warnings
