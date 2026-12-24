// Windows smoke test of the whole first start: the app sets Hive up, the installed program takes over and connects an agent,
// then the command line installs and uninstalls. In a temp folder, with no real user settings, agents or shortcuts.
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const {execFileSync, spawn} = require('node:child_process');
const root = fs.realpathSync.native(fs.mkdtempSync(path.join(require('node:os').tmpdir(), 'Hive test ')));
const env = {...process.env};
for (const key of Object.keys(env)) if (/^(HIVE_|XDG_)/i.test(key)) delete env[key];
const exe = path.resolve(process.argv[2] || 'target/debug/hive.exe');
const vault = path.join(root, 'My notes');
Object.assign(env, {USERPROFILE:root, HOME:root, APPDATA:root, LOCALAPPDATA:root, HIVE_UPDATE:'off'}); // a release build would go online
const run = (cmd,args) => execFileSync(cmd,args,{env,encoding:'utf8',timeout:60000});

/** Start the app without a window: its address and a way to click in it. */
async function open(link) {
  const [origin, code] = link.split('/#');
  const ask = async (method, url, headers) => {
    const res = await fetch(origin + url, {method, headers});
    const body = await res.json();
    assert.equal(res.status, 200, url + ': ' + body.error);
    return body;
  };
  const {token} = await ask('POST', '/api/session', {'X-Hive-Code':code});
  const auth = {Authorization:'Bearer ' + token};
  return {
    home: () => ask('GET', '/api/home', auth),
    click: (url, data = {}) => ask('POST', url, {...auth, 'X-Hive-Data':encodeURIComponent(JSON.stringify(data))}),
  };
}
const start = () => new Promise((done, fail) => {
  const child = spawn(exe, ['ui','--no-open'], {env, stdio:['ignore','pipe','inherit']});
  let said = '';
  child.stdout.on('data', part => { const link = /http:\/\/127\.0\.0\.1:\S+/.exec(said += part); if (link) done(link[0]); });
  child.on('exit', () => fail(new Error('hive ended: ' + said)));
});

(async () => {
  // a double-click opens no console window beside the app, and the program has its icon and its name
  const about = run('powershell.exe', ['-NoProfile','-Command',`$v = (Get-Item '${exe}').VersionInfo; $v.FileDescription + ' ' + $v.ProductVersion`]);
  assert.equal(about.trim(), 'Hive Mind ' + /^version = "(.+)"$/m.exec(fs.readFileSync('Cargo.toml','utf8'))[1]);
  assert.ok(fs.readFileSync(exe).includes('<consoleAllocationPolicy'), 'hive.manifest is not in the program');

  const first = await open(await start());
  assert.ok((await first.home()).setup.vaults.length > 0);
  const {next} = await first.click('/api/setup', {vault, projects:path.join(root,'Code'), demo:true, shortcut:false});
  await first.click('/api/quit');

  const app = await open(next);
  const home = await app.home();
  const dest = path.join(root, '.local/share/hive/bin/hive.exe');
  assert.equal(home.folders.installed, true);
  assert.equal(home.health.notes, 1);
  fs.mkdirSync(path.join(root,'.cursor'));
  const cursor = (await app.click('/api/connect', {agent:'cursor'})).agents.find(a => a.id === 'cursor');
  assert.equal(cursor.link, 'connected');
  assert.match(fs.readFileSync(path.join(root,'.cursor/mcp.json'),'utf8'), /hive\/bin\/hive\.exe/);
  await app.click('/api/quit');
  await new Promise(done => setTimeout(done, 700));

  assert.match(run(dest,['context','demo']),/SQLite/);
  const note = path.join(vault,'projects/demo/_memory.md');
  fs.writeFileSync(note,'keep me');
  assert.match(run(exe,['install','--demo']),/mcp_servers.hive/);
  assert.equal(fs.readFileSync(note,'utf8'),'keep me');
  assert.match(run(dest,['remove']),/uninstalled/);
  assert.ok(!fs.existsSync(dest));
  const own = path.join(root, 'My Apps/Hive');
  run(exe,['install','--install-dir',own,'--agents','trae,vscode']);
  assert.match(fs.readFileSync(path.join(own,'hive-connections.txt'),'utf8'),/VS Code/);
  assert.match(run(exe,['uninstall']),/uninstalled/);
  assert.ok(!fs.existsSync(path.join(own,'hive.exe')));
  assert.equal(fs.readFileSync(note,'utf8'),'keep me');
  assert.ok(fs.existsSync(path.join(root,'.config/hive/config.toml')));
  console.log('Setup smoke passed');
})().finally(() => fs.rmSync(root,{recursive:true,force:true,maxRetries:20,retryDelay:250}))
  .catch(e => { console.error(e); process.exitCode = 1; });
