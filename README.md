# NitroSense CLI

**English** · [Português do Brasil](README.pt-BR.md)

Change performance modes, control fans and check your Acer Nitro from a Windows terminal. The goal is to avoid opening the memory-heavy NitroSense desktop app for everyday adjustments, especially while gaming. One-shot commands exit when finished.

**Keep Acer NitroSense installed.** This unofficial companion uses the SDK bundled with NitroSense and the Acer services. It does not fully replace the app. Use the original app for features the CLI does not cover. Opening it may reapply the saved Acer scenario.

## Quick start

The current target is the Acer Nitro ANV15-51 running Windows x64 with NitroSense **5.2.84.0**, Windows PowerShell and Node.js 26. The adapter checks the installed package version and file hashes. Other models or versions may be incompatible.

From the project folder, try the Node launcher before installing anything. These commands only read information.

~~~powershell
.\nitrosense.cmd --help
.\nitrosense.cmd status
.\nitrosense.cmd settings
~~~

Use `.\nitrosense.cmd tui` for the interactive dashboard. The Node launcher has been tested on the target laptop. The native Rust build still needs validation.

The Acer desktop app also registers a Windows execution alias named `NitroSense.exe`. If the app opens, check `Get-Command nitrosense -All` and use `nitrosense.cmd --help` to select the CLI launcher explicitly. After installing the CLI, `nitrosense-cli --help` also works.

## Install

Run the installer from the project folder. **By default it disables dedicated Acer GUI startup tasks and enables CLI restore at sign-in.** Use the command below to keep startup unchanged. Omit the flag to opt into the default behavior.

~~~powershell
.\install.cmd --keep-startup
nitrosense --help
nitrosense --version
nitrosense status
nitrosense hardware
~~~

The installer downloads [Rust for Windows](https://rust-lang.github.io/rustup/installation/windows.html) and Cargo dependencies into `.tools` on the first run. It uses the x64 GNU toolchain, checks the rustup download against its published SHA-256, runs the Rust tests, then builds and installs two copies of the same executable in `%APPDATA%\npm`. For bare commands, this directory must be on your PATH. No registry or system PATH edits are made. If the command isn't found, run `& "$env:APPDATA\npm\nitrosense.exe" --version`.

Use `.\prepare.cmd` for dependencies only or `.\build.cmd` for a local release in `target\release\nitrosense.exe`. The generated Cargo.lock should be retained for repeat builds.

## Acer GUI startup

After copying and checking the binaries, `.\install.cmd` runs `nitrosense startup disable` and then `nitrosense persist enable`. Use `.\install.cmd --keep-startup` to leave both startup settings alone. The Node launcher supports the same commands before the Rust build is available.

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

Successful mode and fan commands, including selections in the Rust dashboard, automatically save that individual setting. An explicit selection of the current value also saves it. AC and battery preferences are independent. If you want both configured, choose settings while connected to each source. The CLI leaves missing settings alone and preserves custom fan data. A manual snapshot only accepts automatic or maximum fan control.

The per-user Windows Startup shortcut **NitroSense CLI - Restore** runs `persist apply` once at sign-in and exits. It uses the absolute executable path, independently of the Acer alias. When the service is unavailable, the CLI waits 2, 5 and 10 seconds between connection attempts. It never retries a failed write. It restores the mode first, then the fans. No monitoring process runs after the command exits. There is no automatic action on unplugging or resuming from sleep.

Preferences are stored in `%LOCALAPPDATA%\NitroSense-CLI\preferences`. Use `persist status` to inspect the shortcut, the saved settings and the last recorded restore result. If Windows has disabled the shortcut in Startup apps, enable it there as well. Check `nitrosense hardware` after signing in. Opening the Acer GUI manually may still reapply its scenario.

## Dashboard

Run `nitrosense` or `nitrosense tui` from a terminal at least 60 columns wide and 20 rows tall. The installed Node launcher includes a dashboard using only built-in Node modules. If the Rust executable is installed, the launcher uses its native dashboard instead.

| Key | Action |
| --- | --- |
| Tab | Switch between performance and device settings |
| Up / Down, J / K, or 1–6 | Select an option on the current page |
| Enter | Apply the selected setting |
| R | Refresh the current page |
| W | Read the firmware mode via WMI |
| Q or Esc | Exit and restore the terminal |

The dashboard reads on demand. Values are snapshots. Moving the selection does not write to the device.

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
| `nitrosense --help` | Display usage |

For automation, add `--json` to a noninteractive command. Success uses stdout and exit code 0. Failure uses stderr and exit code 1. For example, `nitrosense status --json | ConvertFrom-Json`.

The CLI queries the service or firmware approximately 0.5 and 3 seconds after a write. A later change of power source, sleep or reopening the NitroSense GUI can restore the Acer scenario. To verify the performance mode without reopening the GUI, run `nitrosense hardware`. The CLI leaves the Acer scenario file untouched. Only the battery and USB setting commands write through WMI.

## Runtime and tests

Rust handles arguments, TUI events, settings validation, power restrictions, readback, saved profiles and the WMI query. Live service operations launch the installed Node.js runtime at `C:\Program Files\nodejs\node.exe` for the duration of the operation. The executable embeds the JS adapter loader and bridge. It reads the pinned Acer SDK from the installed NitroSense package. No Electron window or resident CLI agent is needed. The SDK and Node.js are still required for service operations. Firmware and saved profile reads work independently of Node.js.

A NitroSense package update can invalidate the pinned adapter. Check the version before investigating connection errors. If a change times out, read status and firmware before retrying.

Rust tests use a simulated Acer service. Run `node bridge.test.cjs` to exercise the bundled bridge against the installed SDK with simulated data and no real socket. The Node launcher supports English commands and the [original Portuguese aliases](README-node.md). Run `node tui.test.cjs` to check dashboard navigation and actions with simulated responses. Run `.\startup.test.ps1` from the repository root for the simulated scheduler tests.

Run `node persist.test.cjs` for simulated hardware and temporary Windows shortcut tests. Run `node device.test.cjs` and `.\device.test.ps1` from the project directory to test the three device commands with simulated responses. The PowerShell fixtures replace the WMI calls.

Before uninstalling, run `nitrosense persist disable` and optionally `nitrosense startup restore`. Remove the project's `nitrosense.cmd`, `nitrosense.exe`, `nitrosense-cli.exe` and `nitrosense-cli.install.json` from the installation directory. Leave the Acer alias under WindowsApps intact.
