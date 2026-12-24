'use strict';

const { profiles, parse, status, rpm, hardware } = require('./control.cjs');
const { createStore, modes: modeAliases, modeName } = require('./persist.cjs');
const device = require('./device.cjs');
const json = process.argv.slice(2).includes('--json');
const args = process.argv.slice(2).filter(arg => arg !== '--json').map(s => s.toLowerCase());
const help = require('node:fs').readFileSync(require('node:path').join(__dirname, 'src', 'help.txt'), 'utf8')
  .trimEnd();

function print(data, message) {
  console.log(json ? JSON.stringify(data) : message);
}

async function main() {
  if (!args.length && json) args.push('status');
  if (!args.length || args[0] === 'tui') {
    if (args.length > 1 || json) throw Error('Usage: nitrosense tui (interactive terminal only).');
    clearTimeout(limit);
    return require('./tui.cjs').run();
  }
  if (args.length === 1 && ['help', 'ajuda', '--help', '-h'].includes(args[0]))
    return print({ help }, help);
  if (args.length === 1 && ['--version', '-v'].includes(args[0]))
    return print({ version: '0.1.0-node' }, 'nitrosense 0.1.0-node');
  if (args[0] === 'settings' || device.options.includes(args[0])) {
    const {data,message,failed} = await device.run(args);
    print(data,message);
    if (failed) process.exitCode = 1;
    return;
  }
  if (args[0] === 'persist') {
    const op = args[1] ?? 'status';
    if (args.length > 2 || !['status','enable','disable','apply','save'].includes(op))
      throw Error('Usage: nitrosense persist [status|enable|disable|save|apply]');
    const store = createStore();
    let result;
    if (op === 'apply') result = await store.restore(require('./acer.cjs').open);
    else if (op === 'save') {
      const sdk = await require('./acer.cjs').open();
      try { result = await store.snapshot(sdk); } finally { sdk.close(); }
    } else result = store.report(op);
    return print(result,result.message);
  }
  if (args[0] === 'startup') {
    const operation = args[1] ?? 'status';
    if (args.length > 2 || !['status', 'disable', 'restore'].includes(operation))
      throw Error('Usage: nitrosense startup [status|disable|restore]');
    const script = require('node:fs').readFileSync(require('node:path').join(__dirname, 'src', 'startup.ps1'), 'utf8');
    const result = require('node:child_process').spawnSync(
      'C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe',
      ['-NoProfile', '-NonInteractive', '-Command', script],
      { windowsHide: true, encoding: 'utf8', env: { ...process.env, NITROSENSE_STARTUP_ACTION: operation } }
    );
    if (result.status !== 0) throw Error('Startup check failed. Run nitrosense startup status to verify.');
    const report = JSON.parse(result.stdout);
    if (report.status === 'unverified') throw Error(report.message);
    return print(report, report.message);
  }
  if (args[0] === 'profiles') args[0] = 'perfis';
  if (args[0] === 'mode' && Object.hasOwn(modeAliases, args[1])) {
    args[0] = 'modo';
    args[1] = modeAliases[args[1]];
  }
  let request;
  try { request = parse(args); }
  catch { throw Error('Invalid command. Run nitrosense --help for usage.'); }
  if (request.cmd === 'hardware') {
    const reading = hardware();
    const mode = modeName(reading.modo);
    return print({ mode, code: reading.codigo }, 'Firmware    ' + mode + ' (' + reading.codigo + ')');
  }
  if (request.cmd === 'perfis') {
    const items = profiles().map(p => ({ name: p.nome, active: p.ativoNoArquivo, ac: modeName(p.tomada),
      battery: modeName(p.bateria), fan: p.ventoinhas === 'personalizado' ? 'custom' : p.ventoinhas }));
    return print(items, 'Saved scenarios (* active on disk)\n' +
      items.map(p => (p.active ? '* ' : '  ') + p.name + ' | AC ' + p.ac +
        ' | battery ' + p.battery + ' | fans ' + p.fan).join('\n'));
  }

  const sdk = await require('./acer.cjs').open();
  try {
    if (request.cmd === 'status') {
      const s = await status(sdk);
      const power = { tomada: 'ac', bateria: 'battery' }[s.energia] || 'unknown';
      const mode = modeName(s.modo);
      const fan = s.ventoinhas === 'personalizado' ? 'custom' : s.ventoinhas;
      print({ service: s.servico, power, mode, fan }, 'AcerAgentService ' + s.servico + ' | ' +
        power.toUpperCase() + '\nMode    ' + mode + '\nFans    ' + fan);
    } else if (request.cmd === 'rpm') {
      const speeds = await rpm(sdk);
      const format = speed => speed == null ? 'unavailable' : speed + ' RPM';
      print(speeds, 'CPU ' + format(speeds.cpu) + ' | GPU ' + format(speeds.gpu));
    } else {
      const result = await createStore().remember(sdk, request);
      const setting = request.cmd === 'modo' ? 'mode' : 'fan';
      const current = modeName(result.atual), previous = modeName(result.anterior);
      print({ changed: result.alterado, setting, current, previous, savedFor:result.source }, (result.alterado
        ? setting + ': ' + previous + ' -> ' + current + ' | Confirmed by Acer after 3 s.'
        : setting + ' is already ' + current + '.') + ' Saved for ' + result.source + '.');
    }
  } finally {
    sdk.close();
  }
}

function fail(e) {
  const message = e.code === 'ENOENT' ? 'NitroSense 5.2.84.0 was not found.' : e.message;
  console.error(json ? JSON.stringify({ error: message }) : 'Error: ' + message);
  process.exitCode = 1;
}

const limit = setTimeout(() => {
  fail(Error('Timed out. Run nitrosense status before retrying.'));
  process.exit(1);
}, args[0] === 'persist' && args[1] === 'apply' ? 65000 : args[0] === 'settings' ? 42000 : 18000);
main().catch(fail).finally(() => clearTimeout(limit));
