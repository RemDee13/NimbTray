# mediaremote-adapter

- Source: <https://github.com/ungive/mediaremote-adapter>
- Commit: `9e9dcbe4f05e322a35e818c256b3e960c3a74f28` (2026-11-27)
- Licence: BSD-3-Clause, see [LICENSE](LICENSE)

Only the files needed for the `stream` function are here, byte for byte as upstream. The Perl script, the one-shot commands and the test client are left out: `helper/host.m` and a one-line Perl loader in `src/macos/helper.rs` replace them.

To update, copy the same files from a newer commit and change the hash above. Do not edit them in place.
