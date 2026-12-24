// Appended to acer.cjs at compile time. Rust owns command validation, state
// changes and readback. Only the vendor's SDK handles the authenticated link.
const input = require('node:readline').createInterface({ input: process.stdin });
async function request(sdk, op, value) {
  switch (op) {
    case 'version': return sdk.getServiceVersion();
    case 'power': return sdk.getUpdatedData('ADAPTOR_STATUS');
    case 'mode': return sdk.getUpdatedData('OPERATING_MODE');
    case 'backlight': return sdk.getUpdatedData('BACKLIGHT_30S');
    case 'set-backlight':
      if (value !== 0 && value !== 1) break;
      await sdk.setDeviceData('BACKLIGHT_30S', value);
      return true;
    case 'fan': return sdk.getUpdatedData('FAN_CONTROL');
    case 'modes': return sdk.getSupportOperatingMode();
    case 'fans': return sdk.getSupportFanControl();
    case 'rpm': {
      const data = await sdk.getMonitorData();
      return {cpu: data?.CPU_FANSPEED, gpu: data?.GPU1_FANSPEED ?? data?.GPU_FANSPEED};
    }
    case 'set-mode':
      if (![0,1,4,6].includes(value)) break;
      await sdk.setDeviceData('OPERATING_MODE', value);
      return true;
    case 'set-fan':
      if (![0,1,2].includes(value?.mode) || !Array.isArray(value.custom_fan_data)) break;
      if (value.mode === 2) {
        const rows = value.custom_fan_data;
        if (!rows.length || !rows.some(row => Number(row?.fan_custom_auto) === 0)) break;
        if (!rows.every(row => row && typeof row.fan_name === 'string' &&
          /^[01]$/.test(String(row.fan_custom_auto)) &&
          /^\d{1,3}$/.test(String(row.fan_custom_speed)) && Number(row.fan_custom_speed) <= 100)) break;
      }
      await sdk.setDeviceData('FAN_CONTROL', value);
      return true;
  }
  throw Error('Invalid SDK request.');
}

async function serve() {
  let sdk;
  try {
    for await (const line of input) {
      const timer = setTimeout(() => {
        process.stdout.write(JSON.stringify({error:'Acer service timed out. Check status before retrying.'})+'\n',
          () => process.exit(1));
      }, 12000);
      try {
        const {op, value} = JSON.parse(line);
        sdk ??= await open();
        const result = await request(sdk, op, value);
        process.stdout.write(JSON.stringify({result:result ?? null})+'\n');
      } finally {
        clearTimeout(timer);
      }
    }
  } catch (err) {
    const error = err.code === 'ENOENT' ? 'NitroSense 5.2.84.0 was not found.'
      : err.message.startsWith('Modelo') ? 'This build requires a Nitro ANV15-51.'
      : err.message.includes('AcerAgentService') ? 'AcerAgentService unavailable (' +
          (err.message.match(/\(([A-Z_]+)\)/)?.[1] || 'timeout or closed connection') + ').'
      : 'Acer SDK error. Check the service and NitroSense version (5.2.84.0).';
    process.stdout.write(JSON.stringify({error})+'\n');
  } finally {
    sdk?.close();
    input.close();
  }
}
serve();
