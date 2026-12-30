default: check

fmt:
    cargo fmt --all

lint:
    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets --all-features --locked -- -D warnings

test *args:
    cargo nextest run --workspace --all-features --locked {{args}}

doctest:
    cargo test --doc --workspace --all-features --locked

check: lint test doctest
    python3 scripts/file-size.py
    cargo deny check
    cargo shear
    RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
