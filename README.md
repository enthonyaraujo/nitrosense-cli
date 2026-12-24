# NitroSense CLI

**English** · [Português do Brasil](README.pt-BR.md)

Control performance modes, fans, battery charging, keyboard lighting and USB power from a Windows terminal. Keep the NitroSense window closed to save memory while gaming.

**Keep Acer NitroSense installed.** This unofficial companion relies on the Acer SDK and services. It does not fully replace the desktop app. Opening the app may reapply its saved scenario.

## Requirements and setup

- Windows x64 · Acer Nitro ANV15-51 · NitroSense **5.2.84.0**
- Windows PowerShell · Node.js 26 (`C:\Program Files\nodejs\node.exe`)
- The adapter checks the SDK version and file hashes. App updates may break compatibility.

Run `NitroSense-CLI-Setup.exe`. Choose **1** or press **Enter** for English, or choose **2** for Brazilian Portuguese. Setup saves this choice for the dashboard. Press **L** on either tab to switch languages and save your preference. If the CLI is already installed, close the dashboard and reopen the installer. Choose **1** to update while keeping your startup settings, **2** to uninstall, or **0** to cancel. Confirm removal with **Y** in English or **S** in Portuguese. Setup removes the CLI and its shortcuts, restores Acer tasks disabled by the CLI, and keeps saved preferences.

For the standalone executable, run the following in PowerShell from its directory.

~~~powershell
.\nitrosense.exe --help
.\nitrosense.exe status
.\nitrosense.exe tui
~~~

To build and install from source, run this from the repository root.

~~~powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\install.ps1 -DesktopShortcut -KeepStartup
~~~

The installer sets up Rust if needed, runs tests and installs the executable in `%APPDATA%\npm`.

- `-DesktopShortcut` adds a **NitroSense CLI** desktop shortcut that opens the dashboard. Omit it to skip the shortcut.
- `-KeepStartup` preserves startup settings. Without it, setup disables Acer GUI startup tasks and enables preference restoration at sign-in.
- `-BuildSetup` builds `dist\NitroSense-CLI-Setup.exe` and tests it in a temporary profile.

In a new terminal, use `Get-Command nitrosense -All` to check the path. If the Acer alias comes first, use `& "$env:APPDATA\npm\nitrosense.exe" tui`.

## Interactive dashboard

![Performance and fan control](docs/performance.png)

Use **Tab** to switch pages, **↑ ↓** or **J/K** to select and **Enter** to apply. **R** refreshes, **W** checks firmware on the performance page and **Q** or **Esc** quits. Minimum terminal size is 60 columns by 20 rows.

For **Custom**, select **7** for CPU or **8** for GPU. Use **← →** in 1,000 RPM steps. **Enter** applies both targets.

The 1,000–8,000 RPM targets are approximate. Acer accepts percentages. The CLI requires both fans to report positive RPM, uses a 30% floor and makes up to three adjustments. **Off target** means at least one fan differs by more than 250 RPM. Confirmed percentages remain applied and saved even then. There is no continuous regulation.

![Battery, keyboard and USB](docs/device.png)

These controls toggle the 80% charging cap, the 30-second keyboard backlight timeout and USB charging while powered off. If WMI denies access, try the command in an administrator terminal.

## Commands

~~~text
nitrosense tui
nitrosense status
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
nitrosense startup status|disable|restore
nitrosense persist status|enable|disable|save|apply
nitrosense status --json
nitrosense --help
nitrosense --version
~~~

Choose one alternative at a time. Omit device setting values to read them. Use quiet or performance on AC and eco on battery. For fan custom, specify CPU then GPU, or one value for both.

Mode and fan preferences are stored separately for AC and battery. Login restore runs once and exits. To disable login restore, run `nitrosense persist disable`. To re-enable Acer tasks disabled by the CLI, run `nitrosense startup restore`.
