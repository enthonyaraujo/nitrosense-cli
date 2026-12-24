'use strict';

const {test} = require('node:test');
const assert = require('node:assert/strict');
const {PassThrough} = require('node:stream');
const {setImmediate: tick} = require('node:timers/promises');
const {createPanel,frame,run} = require('./tui.cjs');

function mock() {
  const calls=[];
  const invoke=async args=>{
    calls.push(args);
    const [name,value]=args;
    if(name==='status') return {mode:'quiet',power:'ac',fan:'auto',service:'1.2'};
    if(name==='rpm') return {cpu:0,gpu:2900};
    if(name==='hardware') return {mode:'quiet',code:'0x0000'};
    if(name==='settings') return {
      'battery-limit':{enabled:true},'backlight-timeout':{enabled:false},
      'usb-charging':{enabled:false,cutoffPercent:30}
    };
    if(['mode','fan'].includes(name)) return {current:value,savedFor:'ac',changed:true};
    return {enabled:value==='on',changed:true};
  };
  return {invoke,calls};
}

test('performance and settings are read-only until Enter',async()=>{
  const {invoke,calls}=mock();
  const ui=createPanel(invoke);
  await ui.handle('r');
  await ui.handle('w');
  const view=frame(ui.state,60,20,false);
  for (const term of ['0 RPM','2900 RPM','quiet','Maximum speed','* active']) assert.ok(view.includes(term));
  ui.handle('up');
  assert.equal(ui.state.selected,5);
  ui.handle('down');
  ui.handle('3');
  assert.deepEqual(calls,[['status'],['rpm'],['hardware']]);
  await ui.handle('return');
  assert.deepEqual(calls.at(-1),['mode','performance']);
  assert.equal(ui.state.data.mode,'performance');
  assert.equal(ui.state.firmware,'');
  ui.handle('6');
  await ui.handle('enter');
  assert.deepEqual(calls.at(-1),['fan','max']);
  await ui.handle('tab');
  assert.equal(ui.state.selected,0);
  const devices=frame(ui.state,80,24,false);
  for (const term of ['cutoff 30%','Disable the 30-second timeout','Stop power-off charging']) assert.ok(devices.includes(term));
  assert.deepEqual(calls.at(-1),['settings']);
  for (let i=0;i<6;i++) {
    ui.handle(String(i+1));
    await ui.handle('return');
    assert.deepEqual(calls.at(-1),[['battery-limit','backlight-timeout','usb-charging'][Math.floor(i/2)],i%2?'off':'on']);
  }
});

test('a busy panel does not queue or duplicate writes',async()=>{
  let resolve,writes=0;
  const ui=createPanel(()=>new Promise(done=>{writes++;resolve=done;}));
  const pending=ui.handle('return');
  ui.handle('down');
  ui.handle('return');
  assert.equal(writes,1);
  assert.equal(ui.state.selected,0);
  resolve({current:'quiet',changed:false,savedFor:'ac'});
  await pending;
  assert.match(ui.state.message,/Already set/);
});

test('unavailable services and partial settings leave the panel usable',async()=>{
  const ui=createPanel(async ([key])=>{
    if(key==='settings') return {'battery-limit':{enabled:true},'usb-charging':{error:'Access denied'}};
    throw Error('AcerAgentService unavailable');
  });
  await ui.handle('r');
  assert.equal(ui.state.failed,true);
  await ui.handle('tab');
  assert.match(frame(ui.state,80,24,false),/Access denied/);
  assert.match(frame(ui.state,80,24,false),/active/);
  assert.match(frame(ui.state,50,15,false),/Resize/);
});

test('terminal cleanup and compact-window input guard',async()=>{
  const input=new PassThrough(),output=new PassThrough();
  let text='';
  output.on('data',chunk=>{text+=chunk;});
  input.isTTY=output.isTTY=true;
  input.setRawMode=raw=>{input.isRaw=raw;};
  output.columns=49;
  output.rows=18;
  const {invoke,calls}=mock();
  const pending=run(input,output,invoke);
  await tick();
  input.write('\r');
  assert.deepEqual(calls,[['status'],['rpm']]);
  output.columns=80;
  output.rows=24;
  output.emit('resize');
  input.write('\t');
  await tick();
  input.write('4');
  input.write('q');
  await pending;
  assert.equal(input.isRaw,false);
  assert.ok(text.includes('KEYBOARD BACKLIGHT'));
  assert.ok(text.endsWith('\x1b[?25h\x1b[?1049l'));
});

test('noninteractive sessions fail without accessing hardware',async()=>{
  await assert.rejects(run({isTTY:false},{isTTY:false}),/terminal is required/);
});
