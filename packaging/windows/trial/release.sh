#!/usr/bin/env bash
# Makes releases that only a trial build accepts, for a server on the same computer.
# The key is made for one trial and never leaves the computer that made it.
#
# release.sh key KEY                      makes a key and prints its public part
# release.sh pack KEY VERSION FILES OUT   packs the folder FILES as that version, signs it and the
#                                         list, and puts both where a server needs them. An
#                                         AppImage for Linux instead of a folder stays as it is
#
# The signatures have the form of minisign, which the runners of GitHub do not include.
set -euo pipefail

# Names the key inside a signature. Any eight bytes will do.
number=NimbTest

line() { openssl base64 -A; echo; }

signature() { openssl pkeyutl -sign -rawin -inkey "$key" -in "$1"; }

# Prints the signature of a file.
sign() {
  local work comment="a trial"
  work=$(mktemp -d)
  openssl dgst -blake2b512 -binary "$1" > "$work/hash"
  signature "$work/hash" > "$work/one"
  { cat "$work/one"; printf '%s' "$comment"; } > "$work/both"
  signature "$work/both" > "$work/two"
  echo "untrusted comment: $comment"
  { printf 'ED%s' "$number"; cat "$work/one"; } | line
  echo "trusted comment: $comment"
  line < "$work/two"
  rm -r "$work"
}

task=$1 key=$2
case $task in
  key)
    openssl genpkey -algorithm ed25519 -out "$key"
    { printf 'Ed%s' "$number"; openssl pkey -in "$key" -pubout -outform DER | tail -c 32; } | line
    ;;
  pack)
    version=$3 files=$4 out=$5
    system=windows-x64 ending=zip oldest=10.0.19045
    [ -d "$files" ] || system=linux-x64 ending=AppImage oldest=2.35
    name="NimbTray-$version-$system"
    place="$out/releases/download/v$version"
    list="$out/releases/latest/download/update.toml"
    mkdir -p "$place" "$(dirname "$list")"
    package="$place/$name.$ending"
    if [ -d "$files" ]; then
      # The same program as in `cargo xtask package`, and one folder with the name of the package.
      work=$(mktemp -d)
      cp -r "$files" "$work/$name"
      tar=/usr/bin/tar
      [ -z "${SYSTEMROOT:-}" ] || tar=$(cygpath "$SYSTEMROOT")/System32/tar.exe
      (cd "$work" && "$tar" -a -c -f package.zip "$name")
      mv "$work/package.zip" "$package"
      rm -r "$work"
    else
      cp "$files" "$package"
    fi
    {
      printf 'format = 1\nversion = "%s"\n\n[packages.%s]\n' "$version" "$system"
      printf 'file = "%s.%s"\nsize = %d\nsystem = "%s"\n' "$name" "$ending" "$(wc -c < "$package")" "$oldest"
      printf 'signature = """\n%s\n"""\n' "$(sign "$package")"
    } > "$list"
    sign "$list" > "$list.minisig"
    ;;
  *)
    echo "release.sh: key or pack" >&2
    exit 2
    ;;
esac
