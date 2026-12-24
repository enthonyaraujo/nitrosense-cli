'use strict';

const { test } = require('node:test');
const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { spawnSync } = require('node:child_process');
const { join } = require('node:path');
const source = name => readFileSync(join(__dirname, name), 'utf8');

function run(requests) {
  const adapter = source('acer.cjs');
  // Keep the installed SDK's data methods, but never construct a live connection.
  const fake = [
    'open = async () => {',
    'const sdk = Object.create(loadAdapter().prototype);',
    'sdk.close = () => {};',
    'sdk.ServiceVer = "1.2.2111.3";',
    'const store = { ADAPTOR_STATUS:{ status:1 }, OPERATING_MODE:{ mode:1 },',
    ' BACKLIGHT_30S:{ status:1 },',
    ' FAN_CONTROL:{ mode:0, custom_fan_data:[] }, SUPPORT_OPERATING_MODE_CAPABILITY:[0,1,4,6],',
    ' SUPPORT_FAN_CONTROL:[{fan_name:"CPU",fan_index:0,fan_custom_min_speed:0,fan_custom_max_speed:100}] };',
    'sdk.sendRequest = async (_, {Function:key,Parameter:param}) => {',
    ' if (!key) return { CPU_FANSPEED:0, GPU1_FANSPEED:2100 };',
    ' if (param) store[key] = param;',
    ' return store[key];',
    '};',
    'return sdk; };'
  ].join('\n');
  const script = [adapter, fake, source('src/bridge.cjs')].join('\n');
  const child = spawnSync(process.execPath, ['-e',script], {
    input: requests.map(([op,value])=>JSON.stringify({op,value})).join('\n')+'\n',
    encoding:'utf8',timeout:10000
  });
  assert.equal(child.status,0,child.stderr);
  return child.stdout.trim().split('\n').map(s => JSON.parse(s));
}

test('JSON bridge supports consecutive queries and simulated changes',()=>{
  const replies = run([['version'],['power'],['modes'],['mode'],['set-mode',0],['mode'],
    ['fans'],['fan'],['set-fan',{mode:1,custom_fan_data:[]}],['fan'],['rpm']]);
  assert.equal(replies.length,11);
  assert.deepEqual(replies.slice(0,6).map(r=>r.result), ['1.2.2111.3',1,[0,1,4,6],1,true,0]);
  assert.equal(replies[6].result[0].fan_name,'CPU');
  assert.equal(replies[7].result.mode,0);
  assert.equal(replies[8].result,true);
  assert.equal(replies[9].result.mode,1);
  assert.deepEqual(replies[10].result,{cpu:0,gpu:2100});
});

test('JSON bridge rejects unsupported writes',()=>{
  for (const invalid of [['set-mode',99],['set-fan',{mode:2}],['set-backlight',2],['set-other',1]]) {
    assert.ok(run([invalid])[0].error);
  }
});

test('installed SDK packs the 30-second timer as a status field',()=>{
  const result=run([['backlight'],['set-backlight',0],['backlight'],['set-backlight',1],['backlight']]);
  assert.deepEqual(result.map(r=>r.result), [1,true,0,true,1]);
});

test('custom fan data round-trips through the installed SDK without a socket',()=>{
  const fan = {mode:2, custom_fan_data:[
    {fan_name:'CPU', fan_index:0, fan_custom_speed:55, fan_custom_auto:0},
    {fan_name:'GPU', fan_index:0, fan_custom_speed:65, fan_custom_auto:0},
    {fan_name:'GPU2', fan_index:1, fan_custom_speed:30, fan_custom_auto:1}
  ]};
  const result = run([['set-fan',fan],['fan']]);
  assert.deepEqual(result.map(r=>r.result), [true,fan]);
  fan.custom_fan_data[0].fan_custom_speed = 4000;
  assert.ok(run([['set-fan',fan]])[0].error);
});
