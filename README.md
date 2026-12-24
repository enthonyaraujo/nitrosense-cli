# NitroSense CLI

**English** · [Português do Brasil](README.pt-BR.md)

Change performance modes, control fans and check your Acer Nitro from a Windows terminal. The goal is to avoid opening the memory-heavy NitroSense desktop app for everyday adjustments, especially while gaming. One-shot commands exit when finished.

**Keep Acer NitroSense installed.** This unofficial companion uses the SDK bundled with NitroSense and the Acer services. It does not fully replace the app. Use the original app for features the CLI does not cover. Opening it may reapply the saved Acer scenario.

## Quick start

The current target is the Acer Nitro ANV15-51 running Windows x64 with NitroSense **5.2.84.0**, Windows PowerShell and Node.js 26. The adapter checks the installed package version and file hashes. Other models or versions may be incompatible.

Run the installer in PowerShell from the project directory. It installs Rust GNU x64 if Cargo is missing, runs tests and builds the release. The first installation requires internet access. The only command installed is `%APPDATA%\npm\nitrosense.exe`. SDK operations still require `C:\Program Files\nodejs\node.exe`.

~~~powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\install.ps1
~~~

By default the installer disables Acer GUI startup and enables preference restoration at sign-in. Append `-KeepStartup` to preserve current settings. Open a new terminal and check that the command resolves to the executable under `npm`. If WindowsApps comes first, use the full executable path.

~~~powershell
Get-Command nitrosense -All
nitrosense --help
nitrosense status
nitrosense tui
~~~

## Acer GUI startup

The default installation runs `nitrosense startup disable` followed by `nitrosense persist enable`.

~~~powershell
nitrosense startup status
nitrosense startup disable
nitrosense startup restore
~~~

The startup command inspects Windows Task Scheduler. It only changes tasks with one action pointing directly to the Acer launcher in Program Files or the packaged Acer GUI and only [logon or boot triggers](https://learn.microsoft.com/en-us/windows/win32/taskschd/taskschedulerschema-enabled-triggerbasetype-element). A task may apply to multiple users. Mixed tasks, Acer services, registry startup commands and the CLI executable are left alone. A detected Run entry is reported for manual review in Windows Settings > Apps > Startup. If the Acer app is running, exit it manually.

The CLI verifies changes and stores task identity markers under `%LOCALAPPDATA%\NitroSense-CLI\startup`. Restore uses the same Windows account and only re-enables matching tasks previously disabled by this CLI. Run restore before removing the CLI if you want the original startup behavior back.

An **unverified** result means Windows could not confirm the operation. If permissions are the cause, run just the startup command as administrator under the same account. A **not found** result means no matching dedicated task was visible. Check Startup apps and the Task Scheduler manually. Neither result confirms that the GUI will stay closed. Recheck after an Acer update.

## Restore preferences at sign-in

The Acer GUI startup task and CLI restore are independent. To keep the settings currently reported by the service, run these commands on the power source you want to configure.

~~~powershell
nitrosense persist save
nitrosense persist status
~~~

Successful mode and fan commands, including selections in the Rust dashboard, automatically save that individual setting. An explicit selection of the current value also saves it. AC and battery preferences are independent. If you want both configured, choose settings while connected to each source. The CLI leaves missing settings alone. For custom fans it saves the confirmed CPU and GPU percentages. Login restore reapplies those percentages without running a new tuning cycle.

The per-user Windows Startup shortcut **NitroSense CLI - Restore** runs `persist apply` once at sign-in and exits. It uses the absolute executable path, independently of the Acer alias. When the service is unavailable, the CLI waits 2, 5 and 10 seconds between connection attempts. It never retries a failed write. It restores the mode first, then the fans. No monitoring process runs after the command exits. There is no automatic action on unplugging or resuming from sleep.

Preferences are stored in `%LOCALAPPDATA%\NitroSense-CLI\preferences`. Use `persist status` to inspect the shortcut, the saved settings and the last recorded restore result. If Windows has disabled the shortcut in Startup apps, enable it there as well. Check `nitrosense hardware` after signing in. Opening the Acer GUI manually may still reapply its scenario.

## Dashboard

Run `nitrosense` or `nitrosense tui` from a terminal at least 60 columns wide and 20 rows tall.

| Key | Action |
| --- | --- |
| Tab | Switch between performance and device settings |
| Up / Down, J / K, or numbers | Select 1–8 on Performance or 1–6 on Device |
| 7 / 8, then Left / Right | Select the CPU / GPU target and adjust by 1,000 RPM |
| Enter | Apply the selected setting |
| R | Refresh the current page |
| W | Read the firmware mode via WMI |
| Q or Esc | Exit and restore the terminal |

Tab switches pages immediately. The dashboard loads device settings in the background after the first performance read. On a page switch it reuses performance readings for up to 3 seconds and device settings for up to 30 seconds. Press R to refresh the current page. Only Enter applies a change, using a fresh device check.

### Custom fan control

Press **7** for CPU or **8** for GPU. Adjust each bar with **Left / Right**. **Enter** on either bar applies both targets. The top row shows measured RPM. Use `nitrosense fan custom 4000 5000` for 4,000 CPU and 5,000 GPU RPM, or `nitrosense fan custom 4000` for the same target on both. Return to automatic control with `nitrosense fan auto`.

The slider range of 1,000–8,000 RPM is a CLI choice. Actual speeds depend on the device. Acer accepts percentages, so the CLI reads both tachometers and makes up to three adjustments, allowing three seconds to verify each one. It requires both RPM readings to be positive and respects the reported percentage limits with a 30% minimum. **Off target** means at least one measurement differs by more than 250 RPM. The confirmed percentages remain applied and saved even in this case. There is no continuous speed regulation. Check `nitrosense rpm` or press **R** for fresh readings.

## Device settings

Run `nitrosense settings` to read all three options. Each command also accepts `status` or no argument for a read-only check. A failed query is shown as unavailable, and the other results are still printed. Read the results with `--json` for scripts.

| Command | On | Off |
| --- | --- | --- |
| `nitrosense battery-limit on` or `off` | Limit charging to 80% | Allow charging to 100% |
| `nitrosense backlight-timeout on` or `off` | Turn the keyboard backlight off after 30 seconds of inactivity | Disable the 30-second timer without changing brightness |
| `nitrosense usb-charging on` or `off` | Supply power to the supported USB port while the notebook is off | Disable power-off USB charging |

The timer uses the Acer SDK. Battery and USB use the Acer WMI interfaces on the ANV15-51. If Windows denies WMI access, run the individual command in an administrator PowerShell. The CLI checks the current state before writing, verifies changes twice and does not retry a failed write. It blocks charge-limit changes during battery calibration and keeps the USB battery cutoff at its existing 10%, 20% or 30%. An unknown USB cutoff blocks changes. No Quick Access service settings are changed.

These are direct device settings. Only performance mode and fan preferences are managed by `persist`. Check the settings again after a restart to see which values your firmware retains.

The WMI parameter mapping follows the public [battery charge limit example](https://github.com/bimoalfarrabi/acer-battery-charge-limit) and the [Acer USB power interface](https://github.com/dxrk666/N-Helper/blob/main/app/Managers/AcerWmiProtocol.cs).

## Commands

| Command | Effect |
| --- | --- |
| `nitrosense status` | Read power source, active mode and fan control from AcerAgentService |
| `nitrosense hardware` | Independently read the firmware mode via WMI |
| `nitrosense rpm` | Show CPU and GPU fan speeds |
| `nitrosense profiles` | List saved scenarios. The star marks the active scenario on disk |
| `nitrosense startup status` | Check the Acer GUI startup tasks without changing them |
| `nitrosense startup disable` | Disable dedicated GUI startup tasks and verify the result |
| `nitrosense startup restore` | Undo changes made by this CLI |
| `nitrosense persist status` | Show the restore shortcut and AC/battery settings |
| `nitrosense persist save` | Save the current mode and fan control for this power source |
| `nitrosense persist apply` | Apply the saved preferences once, without waiting for another login |
| `nitrosense persist enable` | Create or update the per-user sign-in shortcut |
| `nitrosense persist disable` | Remove only the CLI shortcut. Preferences remain available |
| `nitrosense mode quiet` | Quiet mode on AC power |
| `nitrosense mode balanced` | Balanced mode |
| `nitrosense mode performance` | Performance mode on AC power |
| `nitrosense mode eco` | Eco mode on battery where supported |
| `nitrosense fan auto` | Automatic fan control |
| `nitrosense fan max` | Maximum fan speed |
| `nitrosense fan custom 4000 5000` | Approximate CPU and GPU RPM targets |
| `nitrosense --help` | Display usage |

For automation, add `--json` to a noninteractive command. Success uses stdout and exit code 0. Failure uses stderr and exit code 1. For example, `nitrosense status --json | ConvertFrom-Json`.

The CLI queries the service or firmware approximately 0.5 and 3 seconds after a write. A later change of power source, sleep or reopening the NitroSense GUI can restore the Acer scenario. To verify the performance mode without reopening the GUI, run `nitrosense hardware`. The CLI leaves the Acer scenario file untouched. Only the battery and USB setting commands write through WMI.

## Runtime and tests

Rust handles arguments, TUI events, settings validation, power restrictions, readback, saved profiles and the WMI query. Live service operations launch the installed Node.js runtime at `C:\Program Files\nodejs\node.exe` for the duration of the operation. The executable embeds the JS adapter loader and bridge. It reads the pinned Acer SDK from the installed NitroSense package. No Electron window or resident CLI agent is needed. The SDK and Node.js are still required for service operations. Firmware and saved profile reads work independently of Node.js.

A NitroSense package update can invalidate the pinned adapter. Check the version before investigating connection errors. If a change times out, read status and firmware before retrying.

Rust tests use a simulated Acer service. Run `node bridge.test.cjs` to exercise the bundled bridge against the installed SDK with simulated data and no real socket. Run `node tui.test.cjs` to check dashboard navigation and actions with simulated responses. Run `.\startup.test.ps1` from the repository root for the simulated scheduler tests.

Run `node persist.test.cjs` for simulated hardware and temporary Windows shortcut tests. Run `node device.test.cjs` and `.\device.test.ps1` from the project directory to test the three device commands with simulated responses. The PowerShell fixtures replace the WMI calls.

Before uninstalling, run `nitrosense persist disable` and optionally `nitrosense startup restore`. Remove the project's `nitrosense.exe` and `nitrosense-cli.install.json` from the installation directory. Leave the Acer alias under WindowsApps intact.
