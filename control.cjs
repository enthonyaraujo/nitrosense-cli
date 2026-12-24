'use strict';

const fs = require('node:fs');
const { execFileSync } = require('node:child_process');
const { setTimeout: delay } = require('node:timers/promises');
const modes = { silencioso: 0, equilibrado: 1, desempenho: 4, eco: 6 };
const fans = { auto: 0, max: 1, personalizado: 2 };
const profilePath = 'C:\\ProgramData\\OEM\\NitroSense\\ProfilePool\\config.json';

function label(map, value) {
  return Object.keys(map).find(key => map[key] === value) ?? 'desconhecido (' + value + ')';
}

function number(value) {
  if (typeof value === 'string' && /^\d+$/.test(value)) value = Number(value);
  if (!Number.isSafeInteger(value) || value < 0) throw Error('Resposta numérica inválida do serviço Acer.');
  return value;
}

function power(value) {
  const bits = number(value);
  if ((bits & 3) && !(bits & 12)) return 'tomada';
  if (!(bits & 3) && (bits === 0 || (bits & 12))) return 'bateria';
  return 'desconhecida';
}

function profiles() {
  const { Scenario } = JSON.parse(fs.readFileSync(profilePath, 'utf8').replace(/^\uFEFF/, ''));
  return Scenario.profiles.map((p, i) => ({
    nome: p.name, ativoNoArquivo: i === Scenario.active,
    tomada: label(modes, p.opMode), bateria: label(modes, p.dcMode),
    ventoinhas: label(fans, p.fanControl?.mode)
  }));
}

// A read-only firmware query, independent of Electron and AcerAgentService.
function hardware(run = execFileSync) {
  const script = [
    "$ErrorActionPreference = 'Stop'",
    "$device = Get-WmiObject -Namespace root\\WMI -Class AcerGamingFunction | Select-Object -First 1",
    "$result = $device.GetGamingMiscSetting(11)",
    "$fields = @($result.PSBase.Properties | Where-Object { $_.Name -ne 'ReturnValue' })",
    "if ($fields.Count -ne 1 -or $null -eq $fields[0].Value) { throw 'WMI output' }",
    "if ($null -ne $result.ReturnValue -and $result.ReturnValue -ne 0) { throw 'WMI error' }",
    "[uint64]$fields[0].Value"
  ].join('\n');
  let raw;
  try {
    raw = run('C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe',
      ['-NoProfile', '-NonInteractive', '-Command', script],
      { encoding: 'utf8', windowsHide: true, timeout: 6000, stdio: ['ignore', 'pipe', 'pipe'] }).trim();
  } catch (e) {
    if (/80041003|acesso negado|access denied/i.test(String(e.stderr)))
      throw Error('Acesso ao WMI negado. Use nitrosense status para consultar o serviço.');
    throw Error('Leitura WMI indisponível. Use nitrosense status para consultar o serviço.');
  }
  const value = number(raw);
  const codigo = '0x' + value.toString(16).toUpperCase().padStart(4, '0');
  if (!Object.values(modes).includes(value / 256))
    throw Error('Código WMI não reconhecido (' + codigo + ').');
  return { modo: label(modes, value / 256), codigo };
}

function parse(args) {
  const [cmd, value] = args;
  if (args.length === 1 && ['status', 'hardware', 'perfis', 'rpm', 'ajuda', '--help', '-h'].includes(cmd)) return { cmd };
  if (args.length === 2 && cmd === 'modo' && Object.hasOwn(modes, value))
    return { cmd, name: value, target: modes[value] };
  if (args.length === 2 && cmd === 'fan' && ['auto', 'max'].includes(value))
    return { cmd, name: value, target: fans[value] };
  throw Error('Comando inválido. Use nitrosense ajuda.');
}

async function status(sdk) {
  const supply = power(await sdk.getUpdatedData('ADAPTOR_STATUS'));
  const mode = number(await sdk.getUpdatedData('OPERATING_MODE'));
  const fan = await sdk.getUpdatedData('FAN_CONTROL');
  return {
    servico: sdk.getServiceVersion(),
    energia: supply,
    modo: label(modes, mode),
    ventoinhas: label(fans, number(fan?.mode))
  };
}

async function rpm(sdk) {
  const data = await sdk.getMonitorData();
  const cpu = data?.CPU_FANSPEED;
  const gpu = data?.GPU1_FANSPEED ?? data?.GPU_FANSPEED;
  if (cpu == null && gpu == null) throw Error('O serviço não informou a rotação das ventoinhas.');
  return { cpu: cpu == null ? null : number(cpu), gpu: gpu == null ? null : number(gpu) };
}

async function change(sdk, request, wait = delay) {
  if (!['modo', 'fan'].includes(request.cmd) || parse([request.cmd, request.name]).target !== request.target)
    throw Error('Solicitação inválida.');
  const isMode = request.cmd === 'modo';
  const key = isMode ? 'OPERATING_MODE' : 'FAN_CONTROL';
  const map = isMode ? modes : fans;
  const current = await sdk.getUpdatedData(key);
  const previous = number(isMode ? current : current?.mode);
  const target = request.target;
  if (previous === target) return { alterado: false, anterior: request.name, atual: request.name };
  let payload;
  if (isMode) {
    const supported = await sdk.getSupportOperatingMode();
    if (!Array.isArray(supported) || !supported.map(number).includes(target))
      throw Error('O serviço não anunciou suporte ao modo ' + request.name + '.');
    const supply = power(await sdk.getUpdatedData('ADAPTOR_STATUS'));
    if (supply === 'desconhecida' || (supply === 'tomada' && target === modes.eco) ||
        (supply === 'bateria' && ![modes.eco, modes.equilibrado].includes(target)))
      throw Error('Modo indisponível para a alimentação atual (' + supply + ').');
    payload = target;
  } else {
    const supported = await sdk.getSupportFanControl();
    if (!Array.isArray(supported) || !supported.length || !Array.isArray(current.custom_fan_data))
      throw Error('Dados de controle das ventoinhas indisponíveis.');
    payload = { mode: target, custom_fan_data: current.custom_fan_data };
  }
  await sdk.setDeviceData(key, payload);
  // The service can restore a previously saved value shortly after the write.
  for (const ms of [500, 2500]) {
    await wait(ms);
    const result = await sdk.getUpdatedData(key);
    const actual = number(isMode ? result : result?.mode);
    if (actual !== target)
      throw Error('Mudança não confirmada. O serviço informou ' + label(map, actual) + '.');
  }
  return { alterado: true, anterior: label(map, previous), atual: request.name };
}

module.exports = { profiles, parse, status, change, power, rpm, hardware };
