#!/bin/bash
# Moves windows of programs of the system to every place, on a Mac that nobody works on. It changes
# settings of the system, so it runs only on a machine of GitHub.
set -u
[ "${GITHUB_ACTIONS:-}" = true ] || { echo "only for a machine of GitHub"; exit 2; }
trial=target/debug/examples/places
folder=$(mktemp -d)
mkdir -p trial
failed=0

move() {
  echo "== $1"
  "$trial" "$2" || failed=$((failed + 1))
  screencapture -x "trial/$1.png"
}

notes="$folder/trial notes.txt"
echo "A note for the trial" > "$notes"
open -a TextEdit "$notes"
sleep 6
screencapture -x trial/begin.png
move "text" "trial notes"

osascript -e 'tell application "System Events" to keystroke "f" using {command down, control down}'
sleep 4
screencapture -x trial/full-screen.png
move "text from full screen" "trial notes"

open -a Calculator
sleep 4
move "calculator" "Calculator"

printf '#!/bin/bash\nprintf "\\033]0;trial terminal\\007"\nsleep 600\n' > "$folder/trial terminal.command"
chmod +x "$folder/trial terminal.command"
open "$folder/trial terminal.command"
sleep 5
move "terminal" "trial terminal"

echo "== Stage Manager"
defaults write com.apple.WindowManager GloballyEnabled -bool true
sleep 5
open -a TextEdit "$notes"
sleep 4
screencapture -x trial/stage-manager.png
move "text with Stage Manager" "trial notes"

defaults write com.apple.dock orientation left
killall Dock
sleep 5
open -a TextEdit "$notes"
sleep 4
move "text with the Dock at the left" "trial notes"

[ "$failed" = 0 ] || { echo "$failed windows did not go where they should"; exit 1; }
