'use strict';
const {test} = require('node:test');
const assert = require('node:assert/strict');
const {run, parseDevice, backlight, options} = require('./device.cjs');

function fake(value) {
  return {
    value, writes: [],
    getUpdatedData(key) { assert.equal(key, 'BACKLIGHT_30S'); return this.value; },
    setDeviceData(key,v) { this.writes.push([key,v]); this.value = v; }
  };
}

test('device queries default to status, writes require literal on/off',()=>{
  for (const key of options) {
    assert.deepEqual(parseDevice([key]),{key,action:'status'});
    for (const action of ['on','off','status']) assert.deepEqual(parseDevice([key,action]), {key,action});
    for (const bad of [[key,'toggle'],[key,'1'],[key,'off','on'],['settings','on']])
      assert.throws(()=>parseDevice(bad));
  }
});

test('settings queries stay read-only and report partial failures',async()=>{
  const calls=[];
  const result = await run(['settings'],async (key,op)=>{
    calls.push([key,op]);
    if (key === 'usb-charging') throw Error('unavailable');
    return {setting:key,enabled:true,changed:false,limitPercent:80};
  });
  assert.deepEqual(calls,options.map(key=>[key,'status']));
  assert.equal(result.failed,true);
  assert.match(result.message,/battery-limit: on \(80%\)/);
  assert.match(result.message,/backlight-timeout: on \(30 s\)/);
  assert.equal(result.data['usb-charging'].error,'unavailable');
});

test('timer changes use the SDK setting and verify both reads',async()=>{
  const sdk=fake(1), waits=[];
  const wait=async ms=>waits.push(ms);
  assert.equal((await backlight(sdk,'status',wait)).enabled,true);
  assert.equal((await backlight(sdk,'on',wait)).changed,false);
  assert.deepEqual(sdk.writes,[]);
  assert.equal((await backlight(sdk,'off',wait)).timeoutSeconds,null);
  assert.equal((await backlight(sdk,'on',wait)).timeoutSeconds,30);
  assert.deepEqual(sdk.writes,[['BACKLIGHT_30S',0],['BACKLIGHT_30S',1]]);
  assert.deepEqual(waits,[500,2500,500,2500]);
});

test('unknown state blocks a timer change and reversions are not retried',async()=>{
  for (const value of [null,undefined,'',2,'false']) {
    const sdk=fake(value);
    await assert.rejects(backlight(sdk,'on'),/Unknown/);
    assert.equal(sdk.writes.length,0);
  }
  const sdk=fake(0);
  await assert.rejects(backlight(sdk,'on',async ms=>{ if(ms===2500) sdk.value=0; }),/not confirmed/);
  assert.equal(sdk.writes.length,1);
});
