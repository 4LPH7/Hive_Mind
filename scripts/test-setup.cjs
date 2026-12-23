// Windows smoke test, with no real user settings or shortcuts.
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const {execFileSync} = require('node:child_process');
const root = fs.mkdtempSync(path.join(require('node:os').tmpdir(), 'Hive test '));
const env = {...process.env};
for (const key of Object.keys(env)) if (/^HIVE_/i.test(key)) delete env[key];
const exe = path.resolve(process.argv[2] || 'target/debug/hive.exe');
const vault = path.join(root, 'My notes');
const dest = path.join(root, 'My Apps/Hive/hive.exe');
Object.assign(env, {USERPROFILE:root, HOME:root, APPDATA:root, XDG_CONFIG_HOME:root,
  HIVE_SETUP_EXE:exe, HIVE_SETUP_DEST:dest, HIVE_SETUP_VAULT:vault,
  HIVE_SETUP_PROJECTS:path.join(root,'Code'), HIVE_SETUP_CLIENTS:'Codex\nexample\n\nClaude\njson',
  HIVE_SETUP_IDS:'codex,cursor'});
const run = (cmd,args) => execFileSync(cmd,args,{env,encoding:'utf8',timeout:60000});
try {
  const script = fs.readFileSync('src/setup.ps1','utf8').replace('$null = $window.ShowDialog()', `
    $shortcut.IsChecked = $false
    $demo.IsChecked = $true
    $agents.SelectedIndex = 1
    $install.RaiseEvent([Windows.RoutedEventArgs]::new([Windows.Controls.Button]::ClickEvent))
    if (!$state.Text.StartsWith('Installed')) { throw $log.Text }
    $client.SelectedIndex = 1
    if ($settings.Text -ne 'json') { throw 'client switch failed' }
  `);
  run('powershell.exe',['-NoProfile','-STA','-Command',script]);
  assert.match(fs.readFileSync(path.join(root,'My Apps/Hive/hive-connections.txt'),'utf8'),/Cursor/);
  assert.match(run(dest,['context','demo']),/SQLite/);
  const note = path.join(vault,'projects/demo/_memory.md');
  fs.writeFileSync(note,'keep me');
  assert.match(run(exe,['install','--demo']),/mcp_servers.hive/);
  assert.equal(fs.readFileSync(note,'utf8'),'keep me');
  assert.match(run(dest,['remove']),/uninstalled/);
  assert.ok(!fs.existsSync(dest));
  run(exe,['install','--install-dir',path.dirname(dest),'--agents','trae,vscode']);
  assert.match(run(exe,['uninstall']),/uninstalled/);
  assert.ok(!fs.existsSync(dest));
  assert.equal(fs.readFileSync(note,'utf8'),'keep me');
  assert.ok(fs.existsSync(path.join(root,'.config/hive/config.toml')));
  console.log('Setup smoke passed');
} finally {
  fs.rmSync(root,{recursive:true,force:true});
}
