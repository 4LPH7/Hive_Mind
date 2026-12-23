#!/usr/bin/env node
const { spawnSync } = require('node:child_process');
const args = process.argv.slice(2);
async function options() {
  if (!args.length || args[0] === '--gui') return ['setup'];
  if (['remove', 'uninstall', 'install'].includes(args[0])) return args;
  if (args[0] !== '--cli') return ['install', ...args];
  if (!process.stdin.isTTY) throw Error('Use install with explicit flags for unattended setup.');
  const input = require('node:readline/promises').createInterface({ input: process.stdin, output: process.stdout });
  const selected = ['install'];
  try {
    console.log('Hive Mind / Windows setup. Press Enter to keep current or default folders.');
    for (const [flag, label] of [['install-dir','Install folder'],['vault','Markdown vault'],['projects','Parent folder of code projects']]) {
      const value = (await input.question(label + ' (absolute path): ')).trim().replace(/^"(.*)"$/, '$1');
      if (value) selected.push('--' + flag, value);
    }
    const profiles = (await input.question('Export guides for claude, codex, antigravity, cursor, vscode, copilot, devin, zed, opencode, kiro, junie, trae, stdio (comma-separated, Enter skips): ')).toLowerCase().split(',').map(x => x.trim()).filter(Boolean);
    if (profiles.length) selected.push('--agents', profiles.join(','));
    if (/^y(es)?$/i.test(await input.question('Add a demo note? [y/N] '))) selected.push('--demo');
    if (!/^y(es)?$/i.test(await input.question('Install Hive with these choices? [y/N] '))) return;
    return selected;
  } finally {
    input.close();
  }
}

options().then(selected => {
  if (!selected) return;
  const result = spawnSync(require('node:path').join(__dirname, 'hive.exe'), selected, { stdio: 'inherit' });
  if (result.error) throw result.error;
  process.exitCode = result.status ?? 1;
}).catch(error => {
  console.error(error.message);
  process.exitCode = 1;
});
