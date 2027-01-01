# Changelog

## 0.1.0 — 2027-01-01

- Tray icon with today's day number; flyout with live clock, Solar Hijri / Gregorian / Hijri (tabular) dates, month grid with secondary day numbers, Fridays and Iran's fixed holidays in red, click-to-convert, copy date.
- Primary calendar choice (auto: Solar Hijri for Persian UI), start with Windows, English and Persian UI.
- Timers view: countdown (25, 5m, 1:30; Pomodoro preset) with tray notification and sound, stopwatch with laps, daily alarms; ticks only while something runs.
- Checked before the first release (2027-01-01), fixed:
  - alarms were missed when the PC was asleep at their minute or the clock jumped over it (summer time); now they ring once, on waking up;
  - alarms rang up to 30 seconds late; several at once are shown in one notification;
  - `7:30 pm` was taken as 7:30 in the morning;
  - a countdown was lost when the program or the PC was restarted; `5m30` meant 35 minutes;
  - very large numbers or `inf` as a timer ended the program;
  - Enter in the alarm box started the countdown instead of adding the alarm;
  - a click on the tray icon opened the flyout and closed it again;
  - changing the language here undid changes of the shared settings made by other LBF tools;
  - the 30th of Esfand was not marked as a holiday, nor was any fixed holiday in the Hijri month view;
  - choosing another calendar forgot the selected day; "Copied" stayed on the button, also if copying had failed;
  - wrong times and settings that could not be saved were ignored without a word;
  - the note about holidays was cut off; in the Persian UI the arrows of the months pointed the wrong way and "On/Off" was cut off;
  - it woke up every 30 seconds, now only for the next alarm, at midnight and once per hour.
