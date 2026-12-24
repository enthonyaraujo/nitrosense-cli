'use strict';

const {readFileSync} = require('node:fs');
const {join} = require('node:path');
const {spawnSync} = require('node:child_process');
const {setTimeout: delay} = require('node:timers/promises');

const options = ['battery-limit', 'backlight-timeout', 'usb-charging'];
const actions = ['on','off','status'];

function parseDevice(args) {
  if (args[0] === 'settings' && args.length === 1) return {key:'settings', action:'status'};
  const [key,action='status'] = args;
  if (!options.includes(key) || args.length > 2 || !actions.includes(action))
    throw Error('Use nitrosense <battery-limit|backlight-timeout|usb-charging> [on|off|status].');
  return {key,action};
}

function wmi(key,action) {
  const proc = spawnSync('C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe',
    ['-NoProfile','-NonInteractive','-Command',readFileSync(join(__dirname,'src','device.ps1'),'utf8')],
    {windowsHide:true,encoding:'utf8',timeout:12000,
      env:{...process.env,NITROSENSE_DEVICE_OPTION:key,NITROSENSE_DEVICE_ACTION:action}});
  if (proc.status !== 0) throw Error('WMI query failed or timed out. Check nitrosense ' + key + '.');
  const result = JSON.parse(proc.stdout);
  if (result.error) throw Error(result.error);
  if (result.setting !== key || typeof result.enabled !== 'boolean') throw Error('Invalid firmware response.');
  return result;
}

async function backlight(sdk, action, wait = delay) {
  if (!actions.includes(action)) throw Error('Invalid backlight action.');
  async function read() {
    const v = await sdk.getUpdatedData('BACKLIGHT_30S');
    if (![0,1,'0','1',true,false].includes(v)) throw Error('Unknown keyboard timeout state.');
    return Number(v) === 1;
  }
  let enabled = await read();
  const wanted = action === 'on';
  const changed = action !== 'status' && wanted !== enabled;
  if (changed) {
    await sdk.setDeviceData('BACKLIGHT_30S', Number(wanted));
    for (const ms of [500,2500]) {
      await wait(ms);
      enabled = await read();
      if (enabled !== wanted) throw Error('Keyboard timeout change not confirmed by Acer.');
    }
  }
  return {setting:'backlight-timeout',enabled,changed,timeoutSeconds:enabled ? 30 : null};
}

async function execute(key,action) {
  if (key !== 'backlight-timeout') return wmi(key,action);
  const sdk = await require('./acer.cjs').open().catch(e=>{
    if (e.message.includes('AcerAgentService')) {
      const code = e.message.match(/\(([A-Z_]+)\)/)?.[1] ?? 'connection failed';
      throw Error('AcerAgentService unavailable: ' + code);
    }
    throw e;
  });
  try { return await backlight(sdk, action); } finally { sdk.close(); }
}

function describe(v) {
  if (v.error) return v.setting + ': unavailable (' + v.error + ')';
  const detail = v.setting === 'battery-limit' ? v.limitPercent + '%'
    : v.setting === 'backlight-timeout' ? (v.enabled ? '30 s' : 'no 30 s timeout')
    : v.cutoffPercent == null ? 'unknown cutoff' : 'cutoff ' + v.cutoffPercent + '%';
  return v.setting + ': ' + (v.enabled ? 'on' : 'off') + ' (' + detail + ')' +
    (v.changed ? ' | Verified after 3 s.' : '');
}

async function run(args, dispatch = execute) {
  const {key,action} = parseDevice(args);
  if (key !== 'settings') {
    const result = await dispatch(key,action);
    return {data:result, message:describe(result),failed:false};
  }
  const data = {};
  for (const k of options) {
    try { data[k] = await dispatch(k,'status'); }
    catch (e) { data[k] = {setting:k,error:e.message}; }
  }
  return {data,message:Object.values(data).map(describe).join('\n'),failed:options.some(k=>data[k].error)};
}

module.exports = {options,run,backlight,parseDevice};
