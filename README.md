# NitroSense CLI

**English** · [Português do Brasil](README.pt-BR.md)

Version 0.4.0 identifies Acer Nitro laptops and enables hardware control through verified profiles. The Rust WMI/ACPI backend works without Node.js, the Acer SDK, the NitroSense app or its services. Windows PowerShell handles inventory, installation, shortcuts and legacy startup tasks.

## Compatibility and setup

- Windows x64. The catalog covers 60 names found in Acer packages. The full profile is verified on **Nitro ANV15-51, Sportage_RTH board, BIOS V1.60**. Experimental basic controls are available for eligible Nitro V 15 systems. Other models remain inventory-only.
- Use `nitrosense detect --json` to inspect hardware identity, PCI IDs, WMI instances and signatures. A `match` in `interfaceEvidence` confirms expected methods only. Firmware command semantics require independent testing. If `issues` reports restricted access, retry in an elevated terminal. See the [model investigation (Portuguese)](docs/compatibilidade-nitrosense.md).
- Performance mode requires the NVIDIA driver with NVML and the verified RTX 3050 Laptop 6 GB (PCI 25AC, subsystem 171E1025).
- Run `dist\NitroSense-CLI-Setup.exe` or use `dist\nitrosense.exe` directly. Use an administrator terminal for hardware commands. The dashboard and login shortcut may request Windows administrator approval.
- Per-user installation keeps the existing `%APPDATA%\npm\nitrosense.exe` path for compatibility. Close the dashboard before upgrading or uninstalling. Setup stops the power monitor automatically and restarts it after an upgrade if it was running. Removal keeps saved preferences.
- When available, a summary of the Acer scenarios is imported once into `%LOCALAPPDATA%\NitroSense-CLI\preferences\profiles.json`. Portable users should run `nitrosense profiles` before removing the Acer app. The active scenario is a snapshot. Use `status` for live settings.

## Experimental Nitro V 15 controls

ANV15-41, ANV15-42, ANV15-51 and ANV15-52 with V1.xx or V2.xx BIOS strings are candidates. ANV15-51 requires the Sportage_RTH board. Its V1.60 revision keeps the full profile. A BIOS version alone cannot enable control.

In an administrator terminal run `nitrosense detect --json` for metadata and `nitrosense v15-check --json` for a read-only firmware check. The latter reports the control profile, mode mask, temperatures, RPM and basic options for the current power source.

With `v15-basic`, use `status`, `rpm`, `hardware`, `mode quiet` (AC), `mode balanced`, `mode eco` (battery), `fan auto` or `fan max`. The dashboard offers these five controls. Every operation repeats the checks. If already in Performance, leave that mode using the controller that enabled it before changing modes. Avoid running multiple controllers concurrently.

Basic commands do not save preferences, start a monitor or reapply settings on power transitions. Firmware may retain the last setting. Performance, GPU offsets, manual RPM, device settings and automatic restore require the full profile.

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

## Full profile power and performance

Use quiet, balanced or performance on AC, and balanced or eco on battery. **Performance sets the P0 graphics offset to +100 MHz** and leaves memory unchanged. Leaving performance restores 0 MHz. Avoid running a second overclock or fan controller concurrently.

Applying a mode, fans or saved preferences starts one background instance of `nitrosense.exe` in the interactive session. It waits for Windows power and resume notifications. It restores separate AC and battery preferences and removes the managed GPU adjustment when unplugged. An incompatible profile falls back to balanced if no alternative is saved. `power status` shows the last event result. Use `power stop` to exit and clear the managed offset. Avoid force-stopping the worker.

Use `persist enable` for login restore and `persist disable` to remove the shortcut. The legacy `startup` commands manage only Acer GUI startup tasks. New installations leave them unchanged by default.

## Build and verify

~~~powershell
cargo test --locked
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\install.ps1 -BuildSetup
~~~

The build verifies the installer in a temporary profile. See the [validation report in Portuguese](docs/investigacao-anv15-51.md) for device tests and limitations.
