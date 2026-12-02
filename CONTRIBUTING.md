# Contribute to Kathamo

Help make native applications easier to build.

- For a feature request, describe the application you are building and the interaction or workflow you need.
- For a bug, include the platform, GPU/driver when relevant, framework revision, a minimal reproduction and expected behavior.
- For a change, keep the public API compatible where practical, add focused tests, and update runnable examples or documentation when behavior changes.

From the repository root:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --locked
cargo test --workspace --locked
python tools/check_docs_links.py
```

Use [the example gallery](examples/README.md) and [developer reference](AGENT_GUIDE.md) for context. Keep generated builds, private media, credentials and unrelated experiments out of contributions.

Share feedback through [GitHub Issues](https://github.com/jony100200/Kathamo/issues).
