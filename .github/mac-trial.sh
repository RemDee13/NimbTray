#!/bin/bash
# Uses the program on a Mac that nobody works on: the places for a window by keys, by the search
# and by a press in the panel. It presses keys, so it runs only on a machine of GitHub.
set -u
[ "${GITHUB_ACTIONS:-}" = true ] || { echo "only for a machine of GitHub"; exit 2; }
program=$1
folder=$(mktemp -d)
failed=0
number=0
mkdir -p trial
hands="$folder/hands"
swiftc -o "$hands" .github/hands.swift || exit 1

cat > "$folder/settings.toml" <<'END'
version = 1
language = "english"
[layouts.keys]
left-half = "ctrl+alt+Left"
right-half = "ctrl+alt+Right"
top-left = "ctrl+alt+1"
full = "ctrl+alt+Return"
before = "ctrl+alt+Z"
END

begin() {
  [ -z "${running:-}" ] || { kill "$running"; wait "$running"; } 2>/dev/null
  "$program" --allow-multiple --data-dir "$folder" "$@" &
  running=$!
  sleep 9
}

picture() {
  number=$((number + 1))
  screencapture -x "trial/$(printf %02d $number) $1.png"
}

check() {
  if [ "$2" = true ]; then echo "ok     $1"; else echo "FAILED $1"; failed=$((failed + 1)); fi
}

place() { "$hands" windows TextEdit | awk '$1 == 0 { print $2, $3, $4, $5; exit }'; }

# The name of a step, and where the window has to be: x, y, width and height.
stands() {
  sleep 1.5
  picture "$1"
  local is near=true at=0
  is=($(place))
  for wanted in "${@:2}"; do
    local off=$((${is[$at]:-9999} - wanted))
    [ "${off#-}" -le 10 ] || near=false
    at=$((at + 1))
  done
  check "$1: wanted ${*:2}, is ${is[*]:-nothing}" $near
}

echo "A window for the trial" > "$folder/layouts.txt"
open -a TextEdit "$folder/layouts.txt"
sleep 5
before=($(place))
read -r x y wide high < <("$hands" room)
echo "room $x $y $wide $high, the window ${before[*]}"

begin
kill -0 "$running" 2>/dev/null && check "the program runs" true || check "the program runs" false
"$hands" windows nimbtray
open -a TextEdit
sleep 1
"$hands" key 123 ctrl alt; stands "the left half" $x $y $((wide / 2)) $high
"$hands" key 123 ctrl alt; stands "again, two thirds" $x $y $((wide * 2 / 3)) $high
"$hands" key 123 ctrl alt; stands "again, one third" $x $y $((wide / 3)) $high
"$hands" key 124 ctrl alt; stands "the right half" $((x + wide / 2)) $y $((wide / 2)) $high
"$hands" key 18 ctrl alt; stands "the upper left quarter" $x $y $((wide / 2)) $((high / 2))
"$hands" key 36 ctrl alt; stands "the whole screen" $x $y $wide $high
"$hands" key 6 ctrl alt; stands "as before" "${before[@]}"

"$hands" key 49 alt
sleep 2
"$hands" type "right two thirds"
sleep 3
picture "search"
"$hands" key 36; stands "a place from the search" $((x + wide / 3)) $y $((wide * 2 / 3)) $high

# A second start with the page open, while the window of the other program stays in front.
begin --open --page windows
picture "page"
"$hands" windows nimbtray
middle=$(((x + wide) / 2))
# The first picture of the page.
"$hands" press $((middle - 240)) 150; stands "a press on the page" $x $y $((wide / 2)) $high
"$hands" windows nimbtray

kill "$running"
[ "$failed" = 0 ] || { echo "$failed steps failed"; exit 1; }
