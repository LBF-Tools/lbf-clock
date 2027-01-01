# LBF Clock

**Clock and calendar with Solar Hijri (Jalali), Gregorian and Hijri dates** — part of [LBF Tools](https://github.com/LBF-Tools).

[فارسی](README.fa.md)

- Tray icon shows **today's day** in your primary calendar; hover for all three dates.
- Click for a flyout: live clock, today in **Solar Hijri, Gregorian and Hijri**, and a month grid (weeks start on Saturday, for Gregorian on Monday) with the other calendar's day under each date.
- **Fridays and Iran's fixed official holidays** in red (in the Solar Hijri and Hijri months). Click any day to see it in all calendars; **Copy date**.
- Persian digits and names in the Persian UI; English names in the English UI. Mouse wheel changes month.
- **Timers:** countdown (type `25`, `5m` or `1:30`; a 25-minute Pomodoro button) with a notification when done, stopwatch with
  laps, and daily alarms (`07:30 Wake up`, `7:30 pm Gym`). A running countdown goes on after a restart. LBF Clock has to run
  for an alarm, and it does not wake the PC: what was missed during sleep rings on waking up. Notifications follow the
  settings of Windows, so "Do not disturb" hides them.
- ~2 MB of memory. While it waits it only wakes up for the next alarm, at midnight and once per hour; once per second while the
  flyout is open or a countdown runs.

Solar Hijri dates use the standard Borkowski / jalaali algorithm for the years 1178–3177. The first days of all years up to
1502 are the same as in the astronomical calendar of .NET; after that 26 years differ by a day (the first is 1503).
The holidays are the fixed ones of the official calendar, as in `python-holidays`. Hijri dates are the
tabular (arithmetic) calendar and can differ by a day from official, moon-sighting-based dates; lunar holidays
are therefore not marked yet.

## Install

Portable: download the zip from [Releases](https://github.com/LBF-Tools/lbf-clock/releases), extract it anywhere and run
`lbfclock.exe`. The program is not signed yet, so Windows SmartScreen may warn on first start; `SHA256SUMS` on the release
page lets you check the download.

## Uninstall

1. Right-click the tray icon, untick **Start with Windows** if it is ticked, then choose **Exit**.
2. Delete the folder you extracted it to.
3. To delete your settings and data too, delete `%APPDATA%\LBF\clock` and `%LOCALAPPDATA%\LBF\clock`, as far as they exist.

With a file named `portable` next to the program, its data is in the `data` folder there instead. Preferences shared by all LBF
tools are in `%APPDATA%\LBF\common.toml`.

[Code signing policy](https://github.com/LBF-Tools/.github/blob/main/CODE_SIGNING.md) · [Privacy](https://github.com/LBF-Tools/.github/blob/main/PRIVACY.md)

MIT License.
