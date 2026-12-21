# Library crates

Each directory here is an independent Cargo package with its own `Cargo.toml`, `src/`, tests, and README. Keep reusable domain logic in these crates. Avoid putting GUI toolkit dependencies in core crates; `app-ui` is the UI boundary.
