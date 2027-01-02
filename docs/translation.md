# Translations

What the user sees is described in the [functional specification](functional-spec.md#translation). This page is about what translates, and where the files come from.

## Who translates

| | macOS 26 and newer | macOS 14 and 15 | Windows | Linux |
|---|---|---|---|---|
| The system, between 27 languages | yes | no | no | no |
| Downloaded languages, 57 of them | yes | yes | yes, tried on the servers of GitHub | yes, one of them tried on the servers of GitHub |
| The browser | yes | yes | yes | yes |

Every language is translated to and from English, so Russian to Greek goes through English. Each half is done by the system if it can, and by a downloaded language if not. That way Greek is one download on a new Mac and two on an older one.

## Parts

- `crates/nimb-translate/languages.txt` is the list of the languages with the size and the SHA-256 of every file. It is compiled into the program, so nothing is asked from a server to show it.
- `nimb-translate::Store` keeps them in `languages` in the data folder, one folder for each language. It downloads with the `curl` of the system into a folder beside it, unpacks, compares the sums, and only then moves the folder to its place. What a broken download has left is removed at the next start of NimbTray.
- `nimb-translate::Session` is what the search window talks to. It starts helpers with the first translation and ends them with the window.
- The models run in a second process of NimbTray, `nimbtray --translate-lines`. Their memory goes with it, and a file that breaks the engine does not break the panel.
- The engine is [`fxtranslate`](https://crates.io/crates/fxtranslate), with its `portable` feature. It takes the time that a long text needs squared, so the text is cut into sentences first.
- `nimb-app/src/languages.rs` has the queue: one language after another, one thread while something comes, and what the user was waiting for.

## How well and how fast

The workflow takes 6 short sentences of every language there and back again, and counts how many of 17 words come back the same. On 2026-12-29 all 57 languages gave 13 or more, and most of them 16 or 17. On a virtual processor there a sentence took 36 to 125 ms, and both models of a language were ready after 73 to 203 ms. A Mac of GitHub gave the same words, with 5 to 20 ms and 15 to 60 ms. An Apple M2 takes 24 ms for two sentences. What the words are worth in a longer text, only people who speak the languages can tell.

## Files

The models are those of [Firefox Translations](https://github.com/mozilla/firefox-translations-models), published by Mozilla under the [Mozilla Public License 2.0](https://www.mozilla.org/MPL/2.0/). NimbTray takes the small ones that Firefox itself uses on a computer, without the word lists.

They lie in a release of this repository that is not the latest one and is named after the first line of `languages.txt`. The servers of Mozilla are meant for Firefox.

To take newer ones:

1. Download the list whose address is at the top of `packaging/languages/languages.py`.
2. `python3 -I packaging/languages/languages.py choose <records.json>` writes `languages.txt` and `sources.txt`. Give `RELEASE` the next number before.
3. Run the workflow "Languages" by hand. It packs the files, checks that every language translates, and makes a draft release.
4. Commit the list with the real sizes from the workflow, and publish the draft as a release that is not the latest.

Programs of an older version go on with the release that they know, so it stays.

## Trial without the server

`nimbtray --languages-from file:///some/folder/` takes the files from another place. The sums stay the same, so nothing else can get in that way.
