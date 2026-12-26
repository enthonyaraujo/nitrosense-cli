# NitroSense CLI

**English** · [Português do Brasil](README.pt-BR.md)

Version 0.4.0 identifies Acer Nitro laptops and enables hardware control through verified profiles. The Rust WMI/ACPI backend works without Node.js, the Acer SDK, the NitroSense app or its services. Windows PowerShell handles inventory, installation, shortcuts and legacy startup tasks.

## Compatibility and setup

- Windows x64. The catalog covers 60 names found in Acer packages. The full profile is verified on **Nitro ANV15-51, Sportage_RTH board, BIOS V1.60**. Experimental basic controls are available for eligible Nitro V 15 systems. Other models remain inventory-only.
- Use `nitrosense detect --json` to inspect hardware identity, PCI IDs, WMI instances and signatures. A `match` in `interfaceEvidence` confirms expected methods only. Firmware command semantics require independent testing. If `issues` reports restricted access, retry in an elevated terminal. See the [model investigation (Portuguese)](docs/compatibilidade-nitrosense.md).
- Performance requires AC, an NVIDIA driver with NVML and one of the 12 documented PCI combinations. Only the RTX 3050 Laptop 6 GB (25AC/171E1025) has been tested on hardware. Other combinations are experimental.
- Run `dist\NitroSense-CLI-Setup.exe` or use `dist\nitrosense.exe` directly. Use an administrator terminal for hardware commands. The dashboard and login shortcut may request Windows administrator approval.
- Per-user installation keeps the existing `%APPDATA%\npm\nitrosense.exe` path for compatibility. Close the dashboard before upgrading or uninstalling. Setup stops the power monitor automatically and restarts it after an upgrade if it was running. Removal keeps saved preferences.
- When available, a summary of the Acer scenarios is imported once into `%LOCALAPPDATA%\NitroSense-CLI\preferences\profiles.json`. Portable users should run `nitrosense profiles` before removing the Acer app. The active scenario is a snapshot. Use `status` for live settings.

## Experimental Nitro V 15 controls

ANV15-41, ANV15-42, ANV15-51 and ANV15-52 with V1.xx or V2.xx BIOS strings are candidates. ANV15-51 requires the Sportage_RTH board. Its V1.60 revision keeps the full profile. A BIOS version alone cannot enable control.

In an administrator terminal run `nitrosense detect --json` for metadata and `nitrosense v15-check --json` for a read-only firmware check. The latter reports the control profile, mode mask, temperatures, RPM and basic options for the current power source.

With `v15-basic`, use `status`, `rpm`, `hardware`, `mode quiet` or `mode performance` (AC), `mode balanced`, `mode eco` (battery), `fan auto`, `fan max` or `fan custom`. Every operation repeats the checks. Avoid running multiple controllers concurrently.

When both fans report positive RPM, `basicFans` includes `custom` and the dashboard enables **7** (CPU) and **8** (GPU). Adjust with **←/→** and press **Enter** to apply both. Use `nitrosense fan custom 4000 5000` for 4,000 CPU and 5,000 GPU RPM or `nitrosense fan custom 4000` for both. Targets are approximate, from 1,000 to 8,000 in steps of 1,000. Check `rpm`, `percent` and `withinTolerance` with `--json`. There is no continuous regulation. Run `nitrosense fan auto` to exit manual mode.

V15 saves mode and fans separately for **AC and battery**, scoped to the model and BIOS revision. On source changes and resume, the monitor checks the hardware and restores the active source's preferences. Manual fans use the confirmed percentages. Configure both sources again after a BIOS update.

For example, run `nitrosense mode performance` on AC and `nitrosense mode eco` on battery. Check both profiles with `nitrosense persist status`. Unplugging clears managed GPU offsets. Reconnecting restores Performance only if saved for AC and the GPU checks pass.

Press **Tab** in the dashboard or run `nitrosense settings --json` to check each setting. Use `battery-limit` for the 80% charge cap, `backlight-timeout` for the 30-second keyboard timeout and `usb-charging` for power-off USB charging. Append `on` or `off` to change a setting, for example `nitrosense battery-limit on`.

Each option depends on its firmware interfaces and readings. The timeout requires a recognized single-zone keyboard. The CLI preserves brightness and the USB cutoff. In `v15-check --json`, see `deviceSettings`. An `error` indicates an unavailable setting and `writable: false` means read only. Other options remain independent. Additional variants still need physical testing.

In `v15-check --json`, compare `performanceTarget` (Acer target) with `gpuOffsetMHz` and `gpuMemoryOffsetMHz` (P0 readings). Check the driver and limits if `gpuError` appears. Use Setup to upgrade if an older power monitor is running.

## Full profile usage

~~~powershell
nitrosense models
nitrosense detect
nitrosense detect --json
nitrosense tui
nitrosense status --json
nitrosense hardware
nitrosense rpm
nitrosense profiles
nitrosense settings
nitrosense mode quiet|balanced|performance|eco
nitrosense fan auto|max
nitrosense fan custom 4000 5000
nitrosense battery-limit [on|off]
nitrosense backlight-timeout [on|off]
nitrosense usb-charging [on|off]
nitrosense power status|start|stop
nitrosense persist status|enable|disable|save|apply
nitrosense startup status|disable|restore
nitrosense --help
~~~

Choose one alternative at each `|`. Omit `on` or `off` to read a setting. All hardware commands use the native backend. The compatibility form `mode performance --wmi` applies a profile without saving a preference.

In the dashboard, press **Tab** to switch pages, **↑/↓** or **J/K** to select and **Enter** to apply. **R** refreshes, **W** checks the firmware, **L** switches languages and **Q** or **Esc** quits. Minimum terminal size is 60 × 20.

For custom fan control, select **7** (CPU) or **8** (GPU), adjust in 1,000 RPM steps with **←/→** and press **Enter** to apply both targets. One command-line value sets both. The 1,000–8,000 RPM targets are approximate. Firmware accepts percentages. The CLI requires two positive RPM readings, uses a 30% floor and makes up to three adjustments. Confirmed percentages stay active even if the error exceeds 250 RPM. There is no continuous regulation.

## Power and performance

Use quiet, balanced or performance on AC, and balanced or eco on battery. **Performance sets the P0 graphics offset to +100 MHz**. It leaves VRAM untouched on zero-memory profiles or applies +200 MHz according to model and PCI subsystem. Leaving Performance clears managed offsets. Avoid running a second overclock or fan controller concurrently.

Applying a mode, fans or saved preferences starts one background instance of `nitrosense.exe` in the interactive session. It waits for Windows power and resume notifications. It restores separate AC and battery preferences and removes the managed GPU adjustment when unplugged. An incompatible profile falls back to balanced if no alternative is saved. `power status` shows the last event result. Use `power stop` to exit and clear the managed offset. Avoid force-stopping the worker.

Use `persist save` to snapshot the current mode and fans and `persist apply` to restore the active source. For login restore, opt in during setup or run `persist enable`. Windows may request administrator approval. `persist disable` removes the shortcut and keeps preferences. The legacy `startup` commands manage only Acer GUI startup tasks.

## Build and verify

For a clean build with Rust targeting `x86_64-pc-windows-gnu`, check that the MinGW-w64 tools, including `dlltool.exe` and the assembler `as.exe`, are on `PATH`. The prebuilt installer does not require them. See the [0.4.0 audit results in Portuguese](docs/auditoria-0.4.0.md).

~~~powershell
cargo test --locked
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\install.ps1 -BuildSetup
~~~

The build verifies the installer in a temporary profile. See the [validation report in Portuguese](docs/investigacao-anv15-51.md) for device tests and limitations.
