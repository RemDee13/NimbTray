## What changes and why

<!-- Link the issue for anything larger than a small fix. -->

## How it was checked

<!-- System, version and displays. Name the systems where you did not run it. -->

## Checklist

- [ ] The work is original. No code, text, icons or pictures come from other apps.
- [ ] `cargo fmt`, and `cargo clippy` without warnings.
- [ ] No OS calls in `nimb-core` or `nimb-ui`, a `SAFETY` comment on every `unsafe` block, no `unwrap` or `expect` in library code outside tests.
- [ ] Texts that users see are translated, in all languages of `crates/nimb-ui/lang`.
- [ ] Interface change: updated layout images, without private content.
- [ ] Background work: [budget numbers](https://github.com/RemDee13/NimbTray/blob/main/docs/performance.md) before and after.
- [ ] New dependency: it fits the [rules](https://github.com/RemDee13/NimbTray/blob/main/docs/stack.md#dependency-rules), and `cargo xtask third-party` was run.
