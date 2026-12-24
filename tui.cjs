'use strict';

const {execFile} = require('node:child_process');
const path = require('node:path');
const {emitKeypressEvents} = require('node:readline');

const groups = [
  [
    ['Performance mode','mode', [['quiet','Quiet'],['balanced','Balanced'],['performance','Performance'],['eco','Eco']]],
    ['Fan control','fan', [['auto','Automatic'],['max','Maximum speed']]]
  ],
  [
    ['Battery charge limit','battery-limit', [['on','Limit to 80%'],['off','Allow full charge']]],
    ['Keyboard backlight','backlight-timeout', [['on','Turn off after 30 seconds'],['off','Disable the 30-second timeout']]],
    ['Power-off USB charging','usb-charging', [['on','Supply power while off'],['off','Stop power-off charging']]]
  ]
];
const choices = groups.map(page => page.flatMap(([,key,values])=>values.map(([value])=>[key,value])));

// Use the same validation, readback, timeouts and preference store as the CLI.
// Run outside the event loop so slow WMI reads do not freeze the terminal.
function query(args, signal) {
  return new Promise((resolve,reject)=>{
    execFile(process.execPath,[path.join(__dirname,'cli.cjs'),...args,'--json'],
      {encoding:'utf8',windowsHide:true,timeout:45000,signal},(error,out,err)=>{
        try {
          // A partial settings report has a nonzero exit code but still contains valid rows.
          if (out.trim() && (!error || args[0]==='settings')) return resolve(JSON.parse(out));
          const message = err.trim() && JSON.parse(err).error;
          reject(Error(message || 'Command interrupted. Press R to retry.'));
        } catch { reject(Error('Unexpected CLI response. Press R to retry.')); }
      });
  });
}

const esc = '\x1b[';
const reset = esc+'0m';
const colors = {accent:'1;38;5;208', muted:'38;5;245', ok:'38;5;78', bad:'38;5;203', title:'1', selected:'1;30;48;5;208'};
const clean = text=>String(text).replace(/[\x00-\x1f\x7f-\x9f]/g,' ');
const speed = n=>n==null?'--':n+' RPM';

function frame(state,width,height,color=true) {
  const w = Math.min(72,width-1);
  const left = Math.max(0, Math.floor((width-w)/2));
  const top = Math.max(0, Math.floor((height-20)/2));
  let output = esc+'H'+esc+'2J';
  const line = (y,text,style='')=>{
    const content=clean(text).slice(0,w);
    output+=esc+(top+y+1)+';'+(left+1)+'H'+(style && color ? esc+colors[style]+'m' : '')+content+reset;
  };
  if (width<60 || height<20) {
    line(0,'Resize to 60 x 20 or larger. Q quits.','accent');
    return output;
  }
  const {page,selected,data,rpm,firmware,busy,message,failed} = state;
  const active = page ? 'Performance    [ Device settings ]' : '[ Performance ]    Device settings';
  line(0,'  NITROSENSE'+' '.repeat(w-24)+'ANV15-51','accent');
  line(1,'  '+active,'title');
  line(2,'─'.repeat(w),'muted');
  if (!page) {
    line(3,'  Power   '+(data.power || '--').toUpperCase().padEnd(12)+'Mode   '+(data.mode || '--').padEnd(15)+'Fans   '+(data.fan || '--'));
    line(4,'  CPU     '+speed(rpm.cpu).padEnd(12)+'GPU    '+speed(rpm.gpu).padEnd(15)+'WMI    '+(firmware || '--'));
  }
  let i=0;
  let y=page?3:5;
  for (const [title,key,values] of groups[page]) {
    const value = data[key];
    const current = !page ? value : typeof value?.enabled==='boolean' ? (value.enabled?'on':'off') : null;
    let detail = current || (busy?'reading':'unavailable');
    if (value?.cutoffPercent) detail+=' / cutoff '+value.cutoffPercent+'%';
    line(y++,'  '+title.toUpperCase().padEnd(w-29)+detail,'muted');
    for (const [id,label] of values) {
      const selectedRow=selected===i;
      const status = current===id ? '* active' : id==='eco' ? 'Battery' : ['performance','quiet'].includes(id) ? 'AC' : '';
      const row = ' '+(selectedRow?'>':' ')+'  '+(i+1)+'   '+label.padEnd(w-24)+status;
      line(y++,row.padEnd(w),selectedRow?'selected':current===id?'ok':'');
      i++;
    }
    y++;
  }
  line(14,'─'.repeat(w),'muted');
  const text=clean(message);
  const split=text.length>w-3 ? text.lastIndexOf(' ',w-3) : -1;
  const cut=split>0 ? split : w-3;
  line(15,'  '+text.slice(0,cut),failed?'bad':busy?'accent':'ok');
  line(16,'  '+text.slice(cut).trimStart(),failed?'bad':'muted');
  line(18,'  ↑ ↓ / 1-6  Select    Enter  Apply    Tab  Switch page','title');
  line(19,'  R  Refresh      W  Read firmware      Q / Esc  Quit','muted');
  return output;
}

function createPanel(invoke=query, repaint=()=>{}) {
  const state = {page:0,selected:0,data:{},rpm:{},firmware:'',busy:false,writing:false,failed:false,message:''};
  let controller;
  async function perform(action) {
    if (state.busy) return;
    state.busy=true;
    state.writing=action==='apply';
    state.failed=false;
    state.message=state.writing?'Applying and checking...':'Reading device...';
    controller = new AbortController();
    const request = args => invoke(args,controller.signal);
    repaint();
    try {
      if (action==='firmware') {
        state.firmware='';
        const result=await request(['hardware']);
        state.firmware=result.mode;
        state.message='Firmware: '+result.mode+' ('+result.code+')';
      } else if (action==='apply') {
        const [key,value]=choices[state.page][state.selected];
        const result=await request([key,value]);
        if (state.page) state.data[key]=result;
        else {
          state.data[key]=result.current;
          state.data.power=result.savedFor;
          state.firmware='';
          state.rpm={};
        }
        state.message=(result.changed?'Verified: ':'Already set: ')+key+' '+value+
          (result.savedFor?'  |  Saved for '+result.savedFor.toUpperCase()+'  |  R refreshes RPM.':'');
      } else if (state.page) {
        state.data={};
        state.data=await request(['settings']);
        const errors=Object.values(state.data).filter(v=>v.error);
        state.failed=errors.length>0;
        state.message=errors.length ? errors[0].error : 'Device settings updated.';
      } else {
        state.data={}; state.rpm={}; state.firmware='';
        state.data=await request(['status']);
        state.message='AcerAgentService '+state.data.service+'  |  Snapshot updated.';
        state.rpm=await request(['rpm']);
      }
    } catch (error) {
      if (state.writing) {
        const [key]=choices[state.page][state.selected];
        delete state.data[key];
        state.firmware='';
      }
      state.failed=true;
      state.message=error.message.includes('AcerAgentService') ?
        'AcerAgentService unavailable. Press R to retry.' : error.message;
    } finally {
      state.busy=false;
      state.writing=false;
      repaint();
    }
  }
  function handle(name) {
    if (state.busy) return;
    if (name==='tab') {
      state.page=1-state.page;
      state.selected=0;
      state.data={};
      return perform('refresh');
    }
    if (name==='r') return perform('refresh');
    if (name==='w') return perform('firmware');
    if (name==='return' || name==='enter') return perform('apply');
    if (name==='up' || name==='k') state.selected=(state.selected+5)%6;
    else if (name==='down' || name==='j') state.selected=(state.selected+1)%6;
    else if (/^[1-6]$/.test(name)) state.selected=Number(name)-1;
    else return;
    repaint();
  }
  return {state,handle,abortRead(){ if (!state.writing) controller?.abort(); }};
}

async function run(input=process.stdin,output=process.stdout,invoke=query) {
  if (!input.isTTY || !output.isTTY) throw Error('A terminal is required. Use nitrosense --help for commands.');
  const wasRaw=input.isRaw;
  let closed=false, quitAfterWrite=false;
  let finish;
  const done=new Promise(resolve=>{finish=resolve;});
  function draw() {
    if (!closed) output.write(frame(panel.state,output.columns,output.rows,!process.env.NO_COLOR));
  }
  const panel=createPanel(invoke,draw);
  function quit() {
    if (panel.state.writing) {
      quitAfterWrite=true;
      panel.state.message='Finishing verification before exit...';
      draw();
      return;
    }
    closed=true;
    panel.abortRead();
    finish();
  }
  function keypress(_,key) {
    if (!key || closed) return;
    if (['q','escape'].includes(key.name) || (key.ctrl && key.name==='c')) return quit();
    if (key.ctrl || key.meta || panel.state.busy) return;
    if (['return','enter'].includes(key.name) && (output.columns<60 || output.rows<20)) return;
    Promise.resolve(panel.handle(key.name)).then(()=>{if (quitAfterWrite) quit();});
  }
  function restore() {
    output.write(reset+esc+'?25h'+esc+'?1049l');
    input.setRawMode(!!wasRaw);
  }
  emitKeypressEvents(input);
  try {
    input.setRawMode(true);
    input.on('keypress',keypress).on('end',quit).resume();
    output.on('resize',draw);
    process.once('exit',restore);
    process.on('SIGINT',quit);
    output.write(esc+'?1049h'+esc+'?25l');
    void panel.handle('r');
    await done;
  } finally {
    input.off('keypress',keypress).off('end',quit).pause();
    output.off('resize',draw);
    process.off('SIGINT',quit);
    process.off('exit',restore);
    restore();
  }
}

module.exports={run,createPanel,frame};
