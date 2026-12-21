# Installing Drift

Drift is a browser that hides off the edge of your screen. Push your mouse against the right edge and it slides in; move away and it slides back.

It isn't signed with a paid Apple or Microsoft certificate, so your computer will warn you the first time. That's expected; the steps below get past it once.

## Which file?

- **Mac with Apple Silicon (M1, M2, M3, M4…)**: `Drift_<version>_aarch64.dmg`
- **Mac with Intel**: `Drift_<version>_x64.dmg`
  - Not sure? Apple menu > About This Mac. "Chip: Apple M…" means Apple Silicon; "Processor: Intel" means Intel.
- **Windows 10 or 11**: `Drift_<version>_x64-setup.exe`

Drift needs macOS 14 (Sonoma) or newer.

## Mac

1. Open the `.dmg` and drag **Drift** onto **Applications**.
2. Open Drift from Applications. macOS says it can't be opened. Click **Done** (not Move to Trash).
3. Open **System Settings > Privacy & Security**, scroll down, and click **Open Anyway** next to the Drift message. Confirm with your password.
4. Drift now runs. It has no Dock icon: push the mouse to the right edge of the screen.

## Windows

1. Run `Drift_<version>_x64-setup.exe`.
2. If "Windows protected your PC" appears, click **More info**, then **Run anyway**.
3. Finish the installer and start Drift from the Start menu. It has no taskbar button: push the mouse to the right edge of the screen.

## Using it

- **Add a site**: press **+** in the left strip and type an address, e.g. `gmail.com`. Each site is a *pad* and stays signed in.
- **Tabs**: links that open a new window open as a tab in the same pad. **+** in the tab bar opens another tab.
- **Remove or reorder pads**: right-click a pad to remove it; drag pads to reorder.
- **Stay** (pin icon) keeps the panel open. **Tuck** (arrow) slides it away now.
- **Shield** icon: ad and tracker blocking for this pad. Turn it off if a site breaks.
- **Bell** icon: desktop notifications from this pad.
- **Gear**: dock on the left edge instead, choose the glass look (Mica or Acrylic on Windows, Liquid Glass or Frosted on Mac), or quit.

Everything (pads, tabs, sign-ins) comes back when you reopen Drift.

## Where your data lives, and how to reset

All data stays on your computer:

- Mac: `~/Library/Application Support/app.drift.Drift/`
- Windows: `%APPDATA%\drift\Drift\data\`

Quit Drift and delete that folder to start fresh.
