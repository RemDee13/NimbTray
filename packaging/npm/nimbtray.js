#!/usr/bin/env node
// Starts NimbTray. The program itself is in a package of its own for each system, and npm installs
// only the one that fits. Nothing is downloaded here.
"use strict";

const { spawn, spawnSync } = require("node:child_process");
const { dirname, join } = require("node:path");

const PROGRAMS = {
  "darwin-arm64": ["nimbtray-darwin-arm64", "NimbTray.app"],
  "darwin-x64": ["nimbtray-darwin-x64", "NimbTray.app"],
  "win32-x64": ["@remdee1396/nimbtray-win32-x64", "NimbTray.exe"],
};

function fail(message) {
  console.error(`nimbtray: ${message}`);
  process.exit(1);
}

const system = `${process.platform}-${process.arch}`;
if (!PROGRAMS[system]) {
  fail(`there is no package for ${system} yet, only for ${Object.keys(PROGRAMS).join(", ")}`);
}

const [name, file] = PROGRAMS[system];
let program;
try {
  program = join(dirname(require.resolve(`${name}/package.json`)), file);
} catch {
  fail(`the package ${name} is missing. Install again without --omit=optional`);
}

const mac = process.platform === "darwin";
const args = process.argv.slice(2);
if (args.length > 0) {
  // Options are for tests, and their answer belongs into this terminal.
  const inside = mac ? join(program, "Contents/MacOS/nimbtray") : program;
  const { status, error } = spawnSync(inside, args, { stdio: "inherit" });
  if (error) fail(error.message);
  process.exit(status ?? 1);
}

if (mac) {
  // Started by the system and not by the terminal, so it stays when the terminal is closed.
  const { status, error } = spawnSync("/usr/bin/open", [program], { stdio: "inherit" });
  if (error) fail(error.message);
  process.exit(status ?? 1);
}
const child = spawn(program, [], { detached: true, stdio: "ignore" });
child.on("error", (error) => fail(error.message));
child.unref();
