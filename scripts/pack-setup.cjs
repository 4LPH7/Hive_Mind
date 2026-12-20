// Run after cargo build --release --locked on Windows x64.
const fs = require('node:fs');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const { createHash } = require('node:crypto');
const dir = path.resolve(process.argv[2] || 'target/release');
const binary = path.join(dir, 'hive.exe');
const version = fs.readFileSync('Cargo.toml', 'utf8').match(/^version = "([^"]+)"/m)[1];
const id = execFileSync(binary, ['--version'], { encoding: 'utf8' }).trim();
if (id !== 'hive ' + version + '+' + execFileSync('git', ['rev-parse','--short=8','HEAD'], {encoding:'utf8'}).trim()) throw Error(id);
const name = 'hive-' + version + '-x86_64-pc-windows-msvc.exe';
const pkg = fs.mkdtempSync(path.join(dir, 'npm-'));
fs.copyFileSync(binary, path.join(dir, name));
fs.copyFileSync(binary, path.join(pkg, 'hive.exe'));
fs.copyFileSync('LICENSE', path.join(pkg, 'LICENSE'));
fs.copyFileSync('scripts/setup.cjs', path.join(pkg, 'setup.cjs'));
fs.writeFileSync(path.join(pkg, 'package.json'), JSON.stringify({
  name: 'hive-mind-setup', version, private: true, bin: { 'hive-setup': 'setup.cjs' },
  os: ['win32'], cpu: ['x64'], license: 'SEE LICENSE IN LICENSE'
}));
execFileSync('npm.cmd', ['pack', '--ignore-scripts', '--silent'], {cwd:pkg, shell:true});
fs.renameSync(path.join(pkg, 'hive-mind-setup-' + version + '.tgz'), path.join(dir, 'hive-setup.tgz'));
for (const file of [name, 'hive-setup.tgz']) {
  const hash = createHash('sha256').update(fs.readFileSync(path.join(dir,file))).digest('hex');
  fs.writeFileSync(path.join(dir,file + '.sha256'), hash + '  ' + file + '\n');
  console.log(file, hash);
}
