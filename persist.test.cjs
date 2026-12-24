'use strict';

const {test} = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const {spawnSync} = require('node:child_process');
const {parse} = require('./control.cjs');
const {createStore} = require('./persist.cjs');
const instant = async () => {};

function fixture(t) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(),'nitrosense-check-'));
  t.after(()=>fs.rmSync(root,{recursive:true,force:true}));
  const store = createStore(root);
  const state = {
    ADAPTOR_STATUS:1, OPERATING_MODE:1,
    FAN_CONTROL:{mode:0,custom_fan_data:[{fan_name:'CPU',fan_custom_speed:67}]}
  };
  const sdk = {
    writes:[], closed:0,
    getServiceVersion:()=> 'test',
    getSupportOperatingMode:async()=>[0,1,4,6],
    getSupportFanControl:async()=>[{fan_name:'CPU'}],
    getUpdatedData:async key=> structuredClone(state[key]),
    setDeviceData:async (key,value)=>{ sdk.writes.push(key); state[key]=value; },
    close(){ this.closed++; }
  };
  return {root, store, state, sdk};
}

test('explicit changes, including an unchanged value, save only the confirmed fields', async t=>{
  const {store,sdk,state}=fixture(t);
  await store.remember(sdk,parse(['modo','equilibrado']),instant);
  assert.deepEqual(store.profile('ac'),{mode:'balanced'});
  assert.deepEqual(sdk.writes,[]);
  await store.remember(sdk,parse(['fan','max']),instant);
  await store.remember(sdk,parse(['modo','desempenho']),instant);
  assert.deepEqual(store.profile('ac'),{mode:'performance',fan:'max'});
  state.ADAPTOR_STATUS=4;
  await store.remember(sdk,parse(['modo','eco']),instant);
  assert.deepEqual(store.profile('battery'),{mode:'eco'});
  assert.deepEqual(store.profile('ac'),{mode:'performance',fan:'max'});
});

test('snapshot and restore use the correct power source, mode before fans', async t=>{
  const {store,sdk,state}=fixture(t);
  state.OPERATING_MODE=4;
  state.FAN_CONTROL.mode=1;
  await store.snapshot(sdk);
  state.ADAPTOR_STATUS=0;
  state.OPERATING_MODE=1;
  state.FAN_CONTROL.mode=0;
  await store.restore(async()=>sdk,instant);
  assert.equal(sdk.writes.length,0);
  state.ADAPTOR_STATUS=1;
  await store.restore(async()=>sdk,instant);
  assert.deepEqual(sdk.writes,['OPERATING_MODE','FAN_CONTROL']);
  assert.equal(state.OPERATING_MODE,4);
  assert.equal(state.FAN_CONTROL.mode,1);
  assert.equal(state.FAN_CONTROL.custom_fan_data[0].fan_custom_speed,67);
  assert.equal(sdk.closed,2);
});

test('no settings does not open the SDK', async t=>{
  const {store}=fixture(t);
  const result = await store.restore(()=>assert.fail('Unexpected open'),instant);
  assert.match(result.message,/No preferences/);
});

test('invalid files and custom fans cannot trigger a partial restore', async t=>{
  const {store,sdk,root,state}=fixture(t);
  state.FAN_CONTROL.mode=2;
  await assert.rejects(store.snapshot(sdk), /Custom/);
  assert.deepEqual(store.profile('ac'),{});
  store.save('ac','mode','quiet');
  fs.writeFileSync(path.join(root,'ac-fan.txt'),'other');
  await assert.rejects(store.restore(async()=>sdk,instant),/Invalid/);
  assert.equal(sdk.writes.length,0);
  assert.throws(()=>store.save('battery','mode','performance'),/Invalid/);
});

test('reverted changes leave saved preferences intact', async t=>{
  const {store,sdk,state}=fixture(t);
  store.save('ac','mode','balanced');
  await assert.rejects(store.remember(sdk,parse(['modo','silencioso']),async ms=>{
    if (ms===2500) state.OPERATING_MODE=1;
  }),/não confirmada/);
  assert.deepEqual(store.profile('ac'),{mode:'balanced'});
});

test('bounded retries before connection, but no repeated write', async t=>{
  const {store,sdk}=fixture(t);
  store.save('ac','mode','performance');
  let opens=0;
  const waits=[];
  await assert.rejects(store.restore(async()=>{ opens++; throw Error('offline'); },async ms=>waits.push(ms)),/offline/);
  assert.equal(opens,4);
  assert.deepEqual(waits,[2000,5000,10000]);
  sdk.setDeviceData=async key=>{sdk.writes.push(key); throw Error('write failed');};
  await assert.rejects(store.restore(async()=>sdk,instant),/write failed/);
  assert.equal(sdk.writes.length,1);
  assert.equal(sdk.closed,1);
});

test('power transition cancels restore before a write', async t=>{
  const {store,sdk}=fixture(t);
  store.save('ac','mode','performance');
  const values=[1,0];
  sdk.getUpdatedData=async()=>values.shift();
  await assert.rejects(store.restore(async()=>sdk,instant), /Power source changed/);
  assert.equal(sdk.writes.length,0);
});

test('isolated login shortcut can be enabled, checked and removed without touching Acer startup', t=>{
  const {root}=fixture(t);
  const folder=path.join(root,'Microsoft','Windows','Start Menu','Programs','Startup');
  fs.mkdirSync(folder,{recursive:true});
  const run=op=>spawnSync(process.execPath,[path.join(__dirname,'cli.cjs'),'persist',op,'--json'],
    {env:{...process.env,APPDATA:root,LOCALAPPDATA:root},encoding:'utf8',windowsHide:true,timeout:15000});
  for (const [action,expected] of [['status',false],['enable',true],['enable',true],['status',true],['disable',false],['disable',false]]) {
    const result=run(action);
    assert.equal(result.status,0,result.stderr);
    const data=JSON.parse(result.stdout);
    assert.equal(data.enabled,expected);
    assert.equal(path.dirname(data.shortcut),folder);
    assert.equal(fs.existsSync(data.shortcut),expected);
  }
  const unrelated = path.join(folder,'NitroSense CLI - Restore.lnk');
  fs.writeFileSync(unrelated,'unrelated file');
  assert.notEqual(run('disable').status,0);
  assert.equal(fs.readFileSync(unrelated,'utf8'),'unrelated file');
});
