# Contributing

Thanks for your interest in Denia Launcher.

## Getting started

1. Install the requirements listed in the [README](README.md#requirements).
2. Fork and clone the repository.
3. Create a branch for your change.

## Build and test

Run the tests:

```
cargo test --workspace
```

Build the launcher and Setup:

```
cargo build --release
```

Run the launcher while you work:

```
cargo run --bin DeniaLauncher
```

## Issues

- Search existing issues before opening a new one.
- Describe what you did, what you expected, and what happened, with the launcher version and Windows version.
- Report security problems privately, as described in [SECURITY.md](SECURITY.md).

## Pull requests

- Keep each pull request focused on one change.
- Keep the existing look and behavior unless the change is meant to alter it.
- Make sure `cargo test --workspace` and `cargo build --release` pass.
- Describe what changed and how you tested it.

## License

By contributing, you agree that your contribution is provided under the [LICENSE](LICENSE) of this repository: Copyright (c) 2026 DragoonT, free for personal, non-commercial use and learning only, with no selling or commercial use.
