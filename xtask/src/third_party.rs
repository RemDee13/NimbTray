//! Writes `THIRD-PARTY.md`: what the published programs contain, and under which licences.

use std::{
    collections::BTreeMap,
    env,
    fmt::Write,
    fs,
    path::{Path, PathBuf},
};

use crate::{Result, output, package::PACKAGES, root};

pub const FILE: &str = "THIRD-PARTY.md";
const SOURCE: &str = "https://github.com/RemDee13/NimbTray";

/// Licences we may use, each with words from its text. All of them are compatible with version 3
/// of the GPL. If a crate offers several, the first one in this order is taken.
const ACCEPTED: &[(&str, &str)] = &[
    ("MIT", "permission is hereby granted, free of charge, to any person obtaining a copy"),
    ("BSD-3-Clause", "redistribution and use in source and binary forms"),
    ("BSD-2-Clause", "redistribution and use in source and binary forms"),
    ("Zlib", "this software is provided 'as-is'"),
    ("BSL-1.0", "boost software license - version 1.0"),
    ("Unicode-3.0", "unicode license v3"),
    ("ISC", "permission to use, copy, modify, and/or distribute this software for any purpose"),
    ("Unlicense", "this is free and unencumbered software released into the public domain"),
    ("Apache-2.0", "terms and conditions for use, reproduction, and distribution"),
    // Unless a file says "Incompatible With Secondary Licenses", which none of ours does.
    ("MPL-2.0", "mozilla public license version 2.0"),
    (GPL, "gnu general public license"),
];
/// Its text is our own `LICENSE`, so it is not repeated.
const GPL: &str = "GPL-3.0-only";

/// What the beginning of an AppImage is made of, see `linux.rs`.
const RUNTIME: [(&str, &str); 7] = [
    ("runtime.txt", "AppImage runtime"),
    ("libfuse.txt", "libfuse"),
    ("squashfuse.txt", "squashfuse"),
    ("zstd.txt", "Zstandard"),
    ("zlib.txt", "zlib"),
    ("mimalloc.txt", "mimalloc"),
    ("musl.txt", "musl"),
];

/// One line of the cargo tree: name, version, licence, repository.
type Crate = [String; 4];

/// Writes the file, or only checks that it is up to date.
pub fn run(check: bool) -> Result<()> {
    let path = root().join(FILE);
    let document = document()?;
    if !check {
        return Ok(fs::write(path, document)?);
    }
    if fs::read_to_string(path)?.replace("\r\n", "\n") != document {
        return Err(format!("{FILE} is out of date, run `cargo xtask third-party`").into());
    }
    Ok(())
}

fn document() -> Result<String> {
    let mut texts = Texts::default();
    let mut rows = String::new();
    let mut sqlite = String::new();
    for ([name, version, licence, repository], systems) in crates()? {
        let folder = crate_folder(&name, &version)?;
        let chosen = choose(&licence).ok_or_else(|| {
            format!("{name}: is `{licence}` compatible with the GPL? See xtask/src/third_party.rs")
        })?;
        for licence in chosen.iter().filter(|licence| **licence != GPL) {
            for text in licence_texts(&folder, &repository, licence)
                .map_err(|error| format!("{name} {version}: {error}"))?
            {
                texts.add(text, &format!("{name} {version}"));
            }
        }
        if name == "libsqlite3-sys" {
            sqlite = sqlite_version(&folder)?;
        }
        writeln!(
            rows,
            "| [{name}](https://crates.io/crates/{name}/{version}) | {version} | {} | {licence} | {} |",
            chosen.join(" and "),
            systems.join(", "),
        )?;
    }
    if sqlite.is_empty() {
        return Err("SQLite is no longer part of the program, update the document".into());
    }
    for text in files(&root().join("xtask/notices/rust"), |_| true)? {
        texts.add(text, "Rust standard library");
    }
    let adapter = root().join("crates/nimb-media/vendor/mediaremote-adapter/LICENSE");
    texts.add(fs::read_to_string(adapter)?, "mediaremote-adapter");
    for (folder, user) in [("phosphor", "Phosphor Icons"), ("unicode", "Emoji and their names")] {
        for text in files(&root().join("xtask/notices").join(folder), |_| true)? {
            texts.add(text, user);
        }
    }
    for (file, user) in RUNTIME {
        let file = root().join("xtask/notices/appimage").join(file);
        texts.add(fs::read_to_string(file)?, &format!("{user}, in the AppImage"));
    }

    Ok(format!(
        "# Third-party software

NimbTray is licensed under [GPL-3.0-or-later](LICENSE). The published programs also contain the software below. `cargo xtask third-party` writes this file from the dependency tree, so do not edit it by hand.

The interface is made with [Slint](https://slint.dev), copyright SixtyFPS GmbH, which we use under its GPL-3.0-only option. This includes the code that Slint's compiler generates. A NimbTray program as a whole is therefore distributed under version 3 of the GPL.

**Source code.** NimbTray is at <{SOURCE}>, in the tag or commit that the program was built from. The crates are on crates.io in the exact versions listed here, which are also fixed in `Cargo.lock`.

## Parts that are not separate crates

| Part | Used under | Systems |
|---|---|---|
| [Rust standard library](https://github.com/rust-lang/rust) | MIT, offered as MIT OR Apache-2.0 | macOS, Windows, Linux |
| [SQLite](https://sqlite.org) {sqlite}, inside `libsqlite3-sys` | [Public domain](https://sqlite.org/copyright.html) | macOS, Windows, Linux |
| Scrolling curve from Android, copyright 2010 The Android Open Source Project, inside `i-slint-core` | Apache-2.0 | macOS, Windows, Linux |
| [mediaremote-adapter](https://github.com/ungive/mediaremote-adapter), the music helper | BSD-3-Clause | macOS |
| [Phosphor Icons](https://phosphoricons.com) 2.1, the icons to choose from | MIT | macOS, Windows, Linux |
| [Emoji 18.0](https://www.unicode.org/reports/tr51/) and their names from [CLDR](https://cldr.unicode.org), copyright Unicode, Inc. | Unicode-3.0 | macOS, Windows, Linux |
| Cities with their positions and time zones from [GeoNames](https://www.geonames.org), shortened, partly with names of our own | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | macOS, Windows, Linux |
| Outlines of the land from [Natural Earth](https://www.naturalearthdata.com), simplified | [Public domain](https://www.naturalearthdata.com/about/terms-of-use/) | macOS, Windows, Linux |
| Microsoft C runtime, linked by the compiler | System library as defined in section 1 of the GPL | Windows |
| [AppImage runtime](https://github.com/AppImage/type2-runtime/tree/20251108) 20251108, the beginning of the AppImage, which mounts the rest | MIT | Linux, AppImage |
| [libfuse](https://github.com/libfuse/libfuse/tree/fuse-3.15.0) 3.15.0, inside that runtime | LGPL-2.1 | Linux, AppImage |
| [squashfuse](https://github.com/vasi/squashfuse/tree/0.5.2) 0.5.2, [Zstandard](https://github.com/facebook/zstd), [zlib](https://zlib.net), [mimalloc](https://github.com/microsoft/mimalloc) and [musl](https://musl.libc.org), inside that runtime | BSD-2-Clause, BSD-3-Clause, Zlib, MIT | Linux, AppImage |
| libXcursor, libXext, libXfixes, libXi, libXrender, libxcb and libxkbcommon from Ubuntu 22.04, used only where the system does not have them | MIT and alike, with their texts in `usr/share/doc` of the AppImage | Linux, AppImage |

The languages that can be downloaded for translations are not in the program. They are models of [Firefox Translations](https://github.com/mozilla/firefox-translations-models) by Mozilla, under the [Mozilla Public License 2.0](https://www.mozilla.org/MPL/2.0/).

The model that finds pictures by a description can be downloaded too. It is [SigLIP 2](https://huggingface.co/google/siglip2-base-patch32-256) by Google, made smaller, under the [Apache License 2.0](https://www.apache.org/licenses/LICENSE-2.0).

## Crates

Crates that only help to build the program, such as build scripts and procedural macros, are not part of it and are not listed.

| Crate | Version | Used under | Offered as | Systems |
|---|---|---|---|---|
{rows}
## Licence texts

The text of GPL-3.0 is in [LICENSE](LICENSE).
{texts}",
        texts = texts.markdown()
    ))
}

/// Crates that are compiled into the program, with the systems that need them. The cargo tree
/// takes names and licences from the same manifests as `cargo metadata`, and it also leaves out
/// what a system or our choice of features does not use.
fn crates() -> Result<BTreeMap<Crate, Vec<&'static str>>> {
    let mut crates = BTreeMap::<Crate, Vec<_>>::new();
    for package in PACKAGES {
        let tree = output(
            "cargo",
            &[
                "tree",
                "--locked",
                "--package=nimb-app",
                "--edges=normal,no-proc-macro",
                "--prefix=none",
                "--no-dedupe",
                "--format={p}|{l}|{r}",
                "--target",
                package.target,
            ],
        )?;
        for line in tree.lines().filter(|line| !line.starts_with("nimb-")) {
            let mut fields = line.split('|');
            let (Some(id), Some(licence), Some(repository), None) =
                (fields.next(), fields.next(), fields.next(), fields.next())
            else {
                return Err(format!("unexpected line in the cargo tree: {line}").into());
            };
            let (name, version) = id.split_once(" v").ok_or("a crate without a version")?;
            if version.contains(' ') {
                return Err(format!("{id} is not from crates.io").into());
            }
            let key = [name, version, licence, repository].map(str::to_owned);
            let systems = crates.entry(key).or_default();
            if !systems.contains(&package.system) {
                systems.push(package.system);
            }
        }
    }
    Ok(crates)
}

/// Picks one licence from every group that is joined by `AND`.
fn choose(expression: &str) -> Option<Vec<&'static str>> {
    let group = |group: &str| {
        let offered: Vec<_> =
            group.trim_matches(['(', ')']).split(" OR ").flat_map(|part| part.split('/')).collect();
        ACCEPTED.iter().map(|(licence, _)| *licence).find(|licence| offered.contains(licence))
    };
    expression.split(" AND ").map(group).collect()
}

fn crate_folder(name: &str, version: &str) -> Result<PathBuf> {
    let home = env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(env::home_dir()?.join(".cargo")))
        .ok_or("no home folder")?;
    let crate_name = format!("{name}-{version}");
    for registry in fs::read_dir(home.join("registry/src"))? {
        let folder = registry?.path().join(&crate_name);
        if folder.is_dir() {
            return Ok(folder);
        }
    }
    Err(format!("the source of {crate_name} was not found").into())
}

/// The licence itself and the notices that belong to it. If the crate has no complete text, our
/// copies for its repository are used.
fn licence_texts(folder: &Path, repository: &str, licence: &str) -> Result<Vec<String>> {
    let words = ACCEPTED
        .iter()
        .find_map(|(name, words)| (*name == licence).then_some(*words))
        .ok_or("unknown licence")?;
    let is_licence = |text: &String| {
        let text = plain(text);
        text.contains(words) && !text.contains("<copyright holders>")
    };
    let mut own = files(folder, |name| {
        ["LICENSE", "LICENCE", "COPYING", "UNLICENSE"].iter().any(|start| name.starts_with(start))
    })?;
    if folder.join("LICENSES").is_dir() {
        own.extend(files(&folder.join("LICENSES"), |_| true)?);
    }
    own.retain(is_licence);
    if !own.is_empty() {
        own.extend(files(folder, |name| {
            ["AUTHORS", "COPYRIGHT", "NOTICE"].iter().any(|start| name.starts_with(start))
        })?);
        return Ok(own);
    }
    let project = repository.trim_end_matches('/').trim_end_matches(".git");
    let project = project.rsplit('/').next().unwrap_or_default();
    let saved = root().join("xtask/notices").join(project);
    let saved = if saved.is_dir() { files(&saved, |_| true)? } else { Vec::new() };
    if !saved.iter().any(is_licence) {
        return Err(format!("no text of {licence}, add it to xtask/notices/{project}").into());
    }
    Ok(saved)
}

/// Contents of the files in a folder whose upper-case name is wanted, in a stable order.
fn files(folder: &Path, wanted: impl Fn(&str) -> bool) -> Result<Vec<String>> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_type()?.is_file()
            && wanted(&entry.file_name().to_string_lossy().to_uppercase())
        {
            paths.push(entry.path());
        }
    }
    paths.sort();
    Ok(paths.iter().map(fs::read_to_string).collect::<std::io::Result<_>>()?)
}

fn sqlite_version(folder: &Path) -> Result<String> {
    let header = fs::read_to_string(folder.join("sqlite3/sqlite3.h"))?;
    let line = header.lines().find(|line| line.starts_with("#define SQLITE_VERSION "));
    let version = line.and_then(|line| line.split('"').nth(1));
    Ok(version.ok_or("sqlite3.h names no version")?.to_owned())
}

/// Equal texts differ in line breaks and in the case of headings.
fn plain(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// Every text once, with everything that it applies to.
#[derive(Default)]
struct Texts(Vec<(String, Vec<String>)>);

impl Texts {
    fn add(&mut self, text: String, user: &str) {
        let found = self.0.iter_mut().find(|(known, _)| plain(known) == plain(&text));
        match found {
            // Some crates ship the same text under two names.
            Some((_, users)) if users.last().is_some_and(|last| last == user) => {}
            Some((_, users)) => users.push(user.to_owned()),
            None => self.0.push((text, vec![user.to_owned()])),
        }
    }

    fn markdown(&self) -> String {
        let mut result = String::new();
        for (text, users) in &self.0 {
            let lines: Vec<_> = text.lines().map(str::trim_end).collect();
            let text = lines.join("\n");
            result += &format!(
                "\n**{}**\n\n````text\n{}\n````\n",
                users.join(", "),
                text.trim_matches('\n')
            );
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn licences_are_chosen_from_every_group() {
        assert_eq!(choose("Apache-2.0 OR MIT"), Some(vec!["MIT"]));
        assert_eq!(choose("MIT/Apache-2.0"), Some(vec!["MIT"]));
        assert_eq!(choose("(MIT OR Apache-2.0) AND Unicode-3.0"), Some(vec!["MIT", "Unicode-3.0"]));
        assert_eq!(choose("GPL-3.0-only OR LicenseRef-Paid"), Some(vec![GPL]));
        assert_eq!(choose("GPL-2.0-only"), None);
        assert_eq!(choose("MIT AND GPL-2.0-only"), None);
        assert_eq!(choose(""), None);
    }
}
