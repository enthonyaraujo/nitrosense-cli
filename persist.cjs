'use strict';

const fs = require('node:fs');
const path = require('node:path');
const { spawnSync } = require('node:child_process');
const { setTimeout: delay } = require('node:timers/promises');
const { parse, power, status, change } = require('./control.cjs');
const modes = { quiet: 'silencioso', balanced: 'equilibrado', performance: 'desempenho', eco: 'eco' };
const allowed = { ac: ['quiet', 'balanced', 'performance'], battery: ['eco', 'balanced'] };
const modeName = value => Object.keys(modes).find(key => modes[key] === value) || value;

function login(operation) {
  const script = fs.readFileSync(path.join(__dirname, 'src', 'login.ps1'), 'utf8');
  const result = spawnSync('C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe',
    ['-NoProfile', '-NonInteractive', '-Command', script], {
      windowsHide: true, encoding: 'utf8', timeout: 10000,
      env: { ...process.env, NITROSENSE_LOGIN_ACTION: operation,
        NITROSENSE_LOGIN_EXE: process.execPath, NITROSENSE_LOGIN_JS: path.join(__dirname, 'cli.cjs') }
    });
  if (result.status !== 0) throw Error(result.stderr?.split(/\r?\n/)[0] || 'Cannot verify login shortcut.');
  return JSON.parse(result.stdout);
}

function createStore(root = path.join(process.env.LOCALAPPDATA, 'NitroSense-CLI', 'preferences')) {
  function write(key, value) {
    fs.mkdirSync(root, {recursive:true});
    const file = path.join(root,key);
    const tmp = file + '.' + process.pid + '.tmp';
    try {
      fs.writeFileSync(tmp, value, {encoding:'utf8',flag:'wx'});
      fs.renameSync(tmp,file);
    } finally {
      fs.rmSync(tmp,{force:true});
    }
  }

  function read(key) {
    try { return fs.readFileSync(path.join(root,key),'utf8').trim(); }
    catch (e) { if (e.code === 'ENOENT') return null; throw e; }
  }

  function validate(source, setting, value) {
    const list = setting === 'mode' ? allowed[source] : ['auto','max'];
    if (!['ac','battery'].includes(source) || !['mode','fan'].includes(setting) || !list.includes(value))
      throw Error('Invalid saved setting for ' + source + ' ' + setting + '.');
  }

  function save(source, setting, value) {
    validate(source,setting,value);
    write(source+'-'+setting+'.txt',value);
  }

  function profile(source) {
    const fields = {};
    for (const key of ['mode','fan']) {
      const value = read(source+'-'+key+'.txt');
      if (value !== null) { validate(source,key,value); fields[key] = value; }
    }
    return fields;
  }

  function report(operation) {
    const link = login(operation);
    const data = { ...link, ac:profile('ac'), battery:profile('battery'), last:read('last-restore.txt') };
    const fmt = p => 'mode ' + (p.mode ?? '--') + ' | fan ' + (p.fan ?? '--');
    const lines = ['Login restore: ' + (link.enabled ? 'enabled' : 'disabled'),
      'AC       ' + fmt(data.ac), 'Battery  ' + fmt(data.battery)];
    if (data.last) lines.push('Last restore: ' + data.last);
    if (!Object.keys(data.ac).length && !Object.keys(data.battery).length)
      lines.push('No preferences yet. Run nitrosense persist save or set a mode or fan.');
    return { ...data, message:lines.join('\n') };
  }

  async function sourceOf(sdk) {
    const p = power(await sdk.getUpdatedData('ADAPTOR_STATUS'));
    if (p === 'tomada') return 'ac';
    if (p === 'bateria') return 'battery';
    throw Error('Unknown power source. No preference selected.');
  }

  async function checkPower(sdk, source) {
    if (source !== await sourceOf(sdk))
      throw Error('Power source changed. Check status and retry.');
  }

  async function remember(sdk, request, wait = delay) {
    const source = await sourceOf(sdk);
    const setting = request.cmd === 'modo' ? 'mode' : 'fan';
    const value = modeName(request.name);
    validate(source,setting,value);
    const result = await change(sdk,request,wait);
    await checkPower(sdk,source);
    try { save(source,setting,value); }
    catch (err) { throw Error('Acer confirmed the setting, but saving failed: ' + err.message); }
    return {...result,source};
  }

  async function snapshot(sdk) {
    const s = await status(sdk);
    const source = {tomada:'ac', bateria:'battery'}[s.energia];
    const mode = modeName(s.modo), fan = s.ventoinhas;
    if (!['auto','max'].includes(fan)) throw Error('Custom fan control cannot be saved. Choose auto or max.');
    validate(source,'mode',mode);
    await checkPower(sdk,source);
    save(source,'mode',mode);
    save(source,'fan',fan);
    return {source,mode,fan,message:'Saved ' + source + ': ' + mode + ', fan ' + fan + '.'};
  }

  async function restore(open, wait = delay) {
    // Retry only connection and initial reads. A write is never replayed on failure.
    let sdk, source;
    try {
      if (!['ac','battery'].some(s => ['mode','fan'].some(k=>read(s+'-'+k+'.txt') !== null)))
        return {message:'No preferences saved. Nothing to restore.'};
      for (const ms of [0, 2000, 5000, 10000]) {
        if (ms) await wait(ms);
        try {
          sdk = await open();
          source = await sourceOf(sdk);
          break;
        } catch (err) {
          sdk?.close();
          sdk = undefined;
          if (ms === 10000) throw err;
        }
      }
      const saved = profile(source);
      for (const [key,value] of Object.entries(saved)) {
        await checkPower(sdk,source);
        const args = key === 'mode' ? ['modo',modes[value]] : ['fan',value];
        await change(sdk,parse(args),wait);
      }
      const message = !Object.keys(saved).length ? 'No preferences for ' + source + '. Nothing to restore.'
        : 'Verified ' + source + ': ' + Object.entries(saved).map(([k,v])=>k+' '+v).join(', ') + '.';
      write('last-restore.txt',message);
      return {source,...saved,message};
    } catch (err) {
      try { write('last-restore.txt','Failed: ' + err.message); } catch {}
      throw err;
    } finally {
      sdk?.close();
    }
  }
  return {profile, save, report, remember, snapshot, restore};
}
module.exports = {createStore, modes, modeName};
