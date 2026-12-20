#!/usr/bin/env node
const { spawnSync } = require('node:child_process');
const args = process.argv.slice(2);
const result = spawnSync(require('node:path').join(__dirname, 'hive.exe'),
  args[0] === '--gui' ? ['setup'] :
    ['remove', 'uninstall'].includes(args[0]) ? args : ['install', ...args], { stdio: 'inherit' });
if (result.error) console.error(result.error.message);
process.exitCode = result.status ?? 1;
