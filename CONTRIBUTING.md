# Contributing

NimbTray is in early development. Ideas, bug reports and platform knowledge are welcome in issues.

## Before you start

Open an issue for anything larger than a small fix. Read the [architecture](docs/architecture.md) and the [performance budgets](docs/performance.md).

## Original work only

- Write code from platform documentation and your own experiments.
- Do not copy or translate code from other apps, whatever their licence or language.
- Do not reuse other products' names, icons, artwork or text.
- New dependencies must fit the [licence rules](docs/stack.md#dependency-rules). Run `cargo xtask third-party` after adding one.

## Code

- `cargo fmt`, and `cargo clippy` without warnings.
- No OS calls in `nimb-core` or `nimb-ui`.
- Every `unsafe` block has a `SAFETY` comment.
- No `unwrap` or `expect` in library code outside tests.
- Comments explain why, not what.
- User-visible text goes through localization, in all languages of `crates/nimb-ui/lang`. If you do not speak one, say so in the pull request.
- UI changes include updated layout images. Background work includes before and after budget numbers.

Commit messages are short, in English and in the imperative: `Add battery module`.

## Security

Report vulnerabilities through GitHub's private vulnerability reporting, not a public issue.
