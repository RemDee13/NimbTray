#!/bin/bash
# Measures the strip of Stage Manager. It changes settings of the system, so it runs only on a
# machine of GitHub.
set -u
[ "${GITHUB_ACTIONS:-}" = true ] || { echo "only for a machine of GitHub"; exit 2; }
folder=$(mktemp -d)
mkdir -p trial
swiftc -o "$folder/strip" .github/strip.swift || exit 1

measure() {
  echo "== $1"
  open -a TextEdit "$folder/trial notes.txt"
  sleep 4
  "$folder/strip" "${@:2}"
  screencapture -x "trial/$1.png"
}

echo "A note for the trial" > "$folder/trial notes.txt"
# A window that is high, and two that are wide.
open -a Calculator
open -a Terminal
open -a "System Settings"
open -a TextEdit "$folder/trial notes.txt"
sleep 6
osascript -e 'tell application "System Events" to tell process "TextEdit" to get name of every menu item of menu "Window" of menu bar 1'
measure "without Stage Manager"
defaults write com.apple.WindowManager GloballyEnabled -bool true
sleep 4
measure "strip" 1280 1600 1920
defaults write com.apple.dock orientation left
killall Dock
sleep 5
measure "strip, Dock at the left" 1280 1920
defaults write com.apple.WindowManager AutoHide -bool true
sleep 4
measure "hidden strip"
