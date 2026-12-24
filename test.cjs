'use strict';

const { test } = require('node:test');
const assert = require('node:assert/strict');
const { parse, change, status, power, rpm, hardware } = require('./control.cjs');
const { loadAdapter } = require('./acer.cjs');

const instant = async () => {};
test('hardware lê o modo WMI sem consultar o serviço', () => {
  assert.equal(parse(['hardware']).cmd, 'hardware');
  for (const [raw, mode] of [[0, 'silencioso'], [256, 'equilibrado'], [1024, 'desempenho'], [1536, 'eco']]) {
    assert.equal(hardware(() => String(raw) + '\r\n').modo, mode);
  }
  assert.throws(() => hardware(() => ''), /inválida/);
  assert.throws(() => hardware(() => '11'), /não reconhecido/);
  assert.throws(() => hardware(() => { throw Error(); }), /indisponível/);
});

function mockService() {
  const state = {
    ADAPTOR_STATUS: 1,
    OPERATING_MODE: 1,
    FAN_CONTROL: { mode: 0, custom_fan_data: [
      { fan_name: 'CPU', fan_index: 0, fan_custom_auto: 1, fan_custom_speed: 30 },
      { fan_name: 'GPU', fan_index: 0, fan_custom_auto: 0, fan_custom_speed: 76 }
    ] }
  };
  const writes = [];
  return {
    state, writes,
    getServiceVersion: () => 'test',
    getSupportOperatingMode: async () => [0, 1, 4, 6],
    getSupportFanControl: async () => [{ fan_name: 'CPU' }, { fan_name: 'GPU' }],
    getUpdatedData: async key => structuredClone(state[key]),
    setDeviceData: async (key, value) => {
      writes.push([key, value]);
      state[key] = value;
    }
  };
}

test('comandos inválidos não chegam ao adaptador', () => {
  for (const cmd of ['modo turbo', 'modo constructor', 'fan personalizado', 'fan 0', 'status extra', 'fan', 'modo'])
    assert.throws(() => parse(cmd.split(' ')), /inválido/);
});

test('status consulta sem escrever', async () => {
  const sdk = mockService();
  assert.deepEqual(await status(sdk), {
    servico: 'test', energia: 'tomada', modo: 'equilibrado', ventoinhas: 'auto'
  });
  assert.deepEqual(sdk.writes, []);
});

test('rpm distingue zero de uma leitura ausente', async () => {
  const sdk = mockService();
  sdk.getMonitorData = async () => ({ CPU_FANSPEED: 0, GPU1_FANSPEED: '2850' });
  assert.deepEqual(await rpm(sdk), { cpu: 0, gpu: 2850 });
  sdk.getMonitorData = async () => ({ CPU_FANSPEED: 2000 });
  assert.deepEqual(await rpm(sdk), { cpu: 2000, gpu: null });
  sdk.getMonitorData = async () => null;
  await assert.rejects(rpm(sdk), /rotação/);
  assert.deepEqual(sdk.writes, []);
});

test('tomada e bateria usam os indicadores de alimentação da Acer', () => {
  for (const bit of [1, 2]) assert.equal(power(bit), 'tomada');
  for (const bit of [0, 4, 8]) assert.equal(power(bit), 'bateria');
  assert.equal(power(5), 'desconhecida');
  assert.throws(() => power(null));
});

test('aplica os três modos da tomada uma vez por solicitação', async () => {
  const sdk = mockService();
  for (const value of ['desempenho', 'silencioso', 'equilibrado'])
    await change(sdk, parse(['modo', value]), instant);
  assert.deepEqual(sdk.writes, [4, 0, 1].map(v => ['OPERATING_MODE', v]));
});

test('não reenvia o modo atual', async () => {
  const sdk = mockService();
  const r = await change(sdk, parse(['modo', 'equilibrado']), instant);
  assert.equal(r.alterado, false);
  assert.equal(sdk.writes.length, 0);
});

test('recusa modo não anunciado e bloqueia desempenho na bateria', async () => {
  const sdk = mockService();
  await assert.rejects(change(sdk, parse(['modo', 'eco']), instant), /alimentação/);
  sdk.state.ADAPTOR_STATUS = 0;
  await assert.rejects(change(sdk, parse(['modo', 'desempenho']), instant), /alimentação/);
  sdk.getSupportOperatingMode = async () => [0, 1, 4];
  await assert.rejects(change(sdk, parse(['modo', 'eco']), instant), /suporte/);
  assert.equal(sdk.writes.length, 0);
});

test('permite Eco quando disponível na bateria', async () => {
  const sdk = mockService();
  sdk.state.ADAPTOR_STATUS = 4;
  await change(sdk, parse(['modo', 'eco']), instant);
  assert.equal(sdk.state.OPERATING_MODE, 6);
});

test('detecta reversão tardia e não insiste', async () => {
  const sdk = mockService();
  const waits = [];
  await assert.rejects(change(sdk, parse(['modo', 'desempenho']), async ms => {
    waits.push(ms);
    if (waits.length === 2) sdk.state.OPERATING_MODE = 1;
  }), /não confirmada.*equilibrado/);
  assert.deepEqual(waits, [500, 2500]);
  assert.equal(sdk.writes.length, 1);
});

test('max e auto preservam ajustes por ventoinha', async () => {
  const sdk = mockService();
  const original = structuredClone(sdk.state.FAN_CONTROL.custom_fan_data);
  for (const value of ['max', 'auto']) await change(sdk, parse(['fan', value]), instant);
  assert.deepEqual(sdk.writes, [1, 0].map(mode => ['FAN_CONTROL', { mode, custom_fan_data: original }]));
});

test('sem dados de ventoinhas não há escrita', async () => {
  const sdk = mockService();
  delete sdk.state.FAN_CONTROL.custom_fan_data;
  await assert.rejects(change(sdk, parse(['fan', 'max']), instant), /indisponíveis/);
  assert.deepEqual(sdk.writes, []);
});

test('adaptador Acer instalado interpreta respostas e prepara parâmetros, sem abrir socket', async () => {
  const Adapter = loadAdapter();
  // Exercise only public data methods. The constructor would connect to the real service.
  const sdk = Object.create(Adapter.prototype);
  const calls = [];
  const values = {
    ADAPTOR_STATUS: { status: 1 }, OPERATING_MODE: { mode: 4 },
    FAN_CONTROL: { mode: 0, custom_fan_data: [] },
    SUPPORT_OPERATING_MODE_CAPABILITY: [0, 1, 4, 6],
    SUPPORT_FAN_CONTROL: [{ fan_name: 'CPU', fan_index: '0', fan_custom_min_speed: '0', fan_custom_max_speed: '100' }]
  };
  sdk.sendRequest = async (packet, data) => {
    calls.push(data);
    return values[data.Function];
  };
  const result = await status(sdk);
  assert.equal(result.modo, 'desempenho');
  assert.equal(result.energia, 'tomada');
  assert.equal(result.ventoinhas, 'auto');
  assert.deepEqual(await sdk.getSupportOperatingMode(), [0, 1, 4, 6]);
  assert.equal((await sdk.getSupportFanControl())[0].fan_index, 0);
  await sdk.setDeviceData('OPERATING_MODE', 1);
  assert.deepEqual(calls.at(-1), { Function: 'OPERATING_MODE', Parameter: { mode: 1 } });
  await sdk.setDeviceData('FAN_CONTROL', values.FAN_CONTROL);
  assert.deepEqual(calls.at(-1), { Function: 'FAN_CONTROL', Parameter: values.FAN_CONTROL });
});
