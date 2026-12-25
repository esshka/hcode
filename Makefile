# One check command for the agent and CI.
check: lint size test

lint:
	cargo fmt --check
	cargo clippy --all-targets -- -D warnings

# Source files must have fewer than 700 lines.
size:
	@find src tests bench -name '*.rs' -o -name '*.py' | xargs wc -l | awk '$$2 != "total" && $$1 >= 700 { print $$2 ": " $$1 " lines, the limit is 699"; bad = 1 } END { exit bad }'

test:
	cargo test

.PHONY: check lint size test
