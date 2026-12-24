'use strict';

const fs = require('node:fs');
const { hash } = require('node:crypto');
const { EventEmitter } = require('node:events');
const { execFileSync } = require('node:child_process');
const { setTimeout: delay } = require('node:timers/promises');

const archive = 'C:\\Program Files\\WindowsApps\\ULICTekInc.NitroSenseforNotebook_5.2.84.0_x64__nt9dgb7efx6bt\\app\\resources\\app.asar';
const mainHash = '8dfad247b6fc019e9c308e86e982eda6e99ffc8f7e2fbb761bb7a6bf3d3fa440';
const rxHash = 'c2cda7e814706bb49ee85d8762d58ba07d7df438247b95f2aeb07d9629ddf4bc';

// Read only the two required files. Never evaluate an unrecognized bundle.
function readBundle() {
  const fd = fs.openSync(archive, 'r');
  function read(offset, size) {
    if (!Number.isSafeInteger(offset) || offset < 0 || !Number.isSafeInteger(size) || size < 1 || size > 16 * 1024 * 1024)
      throw Error('Tamanho ou posição inválida no arquivo ASAR.');
    const data = Buffer.alloc(size);
    if (fs.readSync(fd, data, 0, size, offset) !== size) throw Error('ASAR incompleto.');
    return data;
  }
  try {
    const header = read(0, 16);
    const base = 8 + header.readUInt32LE(4);
    const tree = JSON.parse(read(16, header.readUInt32LE(12)));
    function source(name, expected) {
      const file = name.split('/').reduce((node, part) => node.files[part], tree);
      const data = read(base + Number(file.offset), file.size);
      if (hash('sha256', data) !== expected) throw Error('Versão do NitroSense incompatível.');
      return data.toString('utf8');
    }
    return [source('main.js', mainHash), source('node_modules/rxjs/dist/bundles/rxjs.umd.min.js', rxHash)];
  } finally {
    fs.closeSync(fd);
  }
}

// Windows registry bridge for the native Electron add-on. Read only.
function getRegistryValue(hive, path, name) {
  const key = (hive === 2 ? 'HKLM' : 'HKCU') + '\\' + path;
  try {
    const result = execFileSync('C:\\Windows\\System32\\reg.exe', ['query', key, '/v', name, '/reg:64'],
      { windowsHide: true, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] });
    return result.match(/\bREG_\w+\s+([^\r\n]+)/)?.[1].trim() || '';
  } catch {
    return '';
  }
}

class WritableStreamBuffer {
  chunks = [];
  write(chunk) { this.chunks.push(Buffer.from(chunk)); }
  getContents() { return Buffer.concat(this.chunks); }
}

function loadAdapter() {
  const [main, rx] = readBundle();
  const start = main.indexOf('([function(e,t){e.exports=require("electron")');
  if (start < 0) throw Error('Formato do pacote incompatível.');
  const modules = main.slice(start + 2, -1).split(/,(?=function\(e,t(?:,r)?\)\{(?:"use strict";|e.exports=|var |Object.defineProperty))/);
  const rxjs = {};
  new Function('exports', 'module', rx)(rxjs, { exports: rxjs });
  const silent = () => {};
  const log = { debug: silent, info: silent, error: silent, warn: silent };
  // Only the SDK is loaded. No Electron entry point, tray, MQTT or UI.
  const bindings = new Map([
    [0, { powerMonitor: new EventEmitter() }], [1, { getRegistryValue }],
    [2, require('node:path')], [4, fs],
    [5, { MqttFunctionCall: { getInstance: () => ({ broadcast: silent }) } }],
    [10, rxjs], [12, require('node:events')], [13, { getLogger: () => log }],
    [14, require('node:child_process')], [15, require('node:crypto')],
    [19, require('node:net')], [20, { WritableStreamBuffer }]
  ]);
  function load(id) {
    if (bindings.has(id)) return bindings.get(id);
    if (![8, 11, 18, 22, 31, 32, 40, 41, 42].includes(id)) throw Error('Dependência inesperada do SDK ' + id);
    const mod = { exports: {} };
    const factory = new Function('return (' + modules[id] + ')')();
    factory.call(mod.exports, mod, mod.exports, load);
    bindings.set(id, mod.exports);
    return mod.exports;
  }
  return load(22).PSSdkAdapter;
}

async function open() {
  const Adapter = loadAdapter();
  const model = getRegistryValue(2, 'HARDWARE\\DESCRIPTION\\System\\BIOS', 'SystemProductName');
  if (model !== 'Nitro ANV15-51') throw Error('Modelo não reconhecido. Esperado Nitro ANV15-51.');
  const sdk = new Adapter();
  sdk.autoReconnect = false;
  let failure;
  sdk.socket.once('error', e => { failure = e.code; });
  sdk.socket.once('close', () => { failure ||= 'conexão encerrada'; });
  const deadline = Date.now() + 6000;
  while (!failure && !sdk.getServiceVersion() && Date.now() < deadline) await delay(25);
  if (failure || !sdk.getServiceVersion()) {
    sdk.close();
    throw Error('Falha na inicialização do AcerAgentService (' + (failure || 'tempo esgotado') + ').');
  }
  return sdk;
}

module.exports = { open, loadAdapter };
