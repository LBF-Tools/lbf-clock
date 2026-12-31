// SPDX-License-Identifier: MIT
//! Countdown timer, stopwatch and daily alarms (logic only; the flyout draws them). Every time comes from the caller, so
//! that sleep, a changed clock and midnight can be tested.

use serde::{Deserialize, Serialize};
use std::time::Duration;

pub const DAY: i64 = 24 * 60;
/// The longest timer.
const MAX_SECS: f64 = 1000.0 * 3600.0;

/// Milliseconds since Windows started, including the time asleep. Not touched when somebody sets the clock.
pub fn ticks() -> u64 {
    // SAFETY: plain query.
    unsafe { windows::Win32::System::SystemInformation::GetTickCount64() }
}

/// Milliseconds since 1970 (UTC), which also count while this program or the PC is off.
pub fn unix_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// A countdown as it is kept in the settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedTimer {
    total_ms: i64,
    left_ms: i64,
    /// When it ends (`unix_ms`), if it runs.
    #[serde(default)]
    end: Option<i64>,
}

#[derive(Debug, Default)]
pub struct Countdown {
    pub total: Duration,
    left: Duration,
    started: Option<u64>,
}

impl Countdown {
    pub fn set(&mut self, d: Duration) {
        *self = Countdown { total: d, left: d, started: None };
    }
    pub fn running(&self) -> bool {
        self.started.is_some()
    }
    pub fn remaining(&self, now: u64) -> Duration {
        match self.started {
            Some(s) => self.left.saturating_sub(Duration::from_millis(now.saturating_sub(s))),
            None => self.left,
        }
    }
    pub fn start(&mut self, now: u64) {
        if self.started.is_none() && !self.left.is_zero() {
            self.started = Some(now);
        }
    }
    pub fn pause(&mut self, now: u64) {
        self.left = self.remaining(now);
        self.started = None;
    }
    pub fn reset(&mut self) {
        self.left = self.total;
        self.started = None;
    }
    /// True once, when the countdown reaches zero.
    pub fn finished(&mut self, now: u64) -> bool {
        if self.running() && self.remaining(now).is_zero() {
            self.started = None;
            self.left = Duration::ZERO;
            return true;
        }
        false
    }

    /// For the settings; None when there is nothing to go on with.
    pub fn save(&self, now: u64, unix: i64) -> Option<SavedTimer> {
        let left = self.remaining(now);
        if left.is_zero() || (!self.running() && left == self.total) {
            return None;
        }
        let left_ms = left.as_millis() as i64;
        Some(SavedTimer { total_ms: self.total.as_millis() as i64, left_ms, end: self.running().then_some(unix + left_ms) })
    }

    /// Goes on after a restart. A timer that ended in the meantime ends now, unless that was more than a day ago.
    pub fn restore(s: &SavedTimer, now: u64, unix: i64) -> Countdown {
        let ms = |v: i64| Duration::from_millis(v.clamp(0, (MAX_SECS * 1000.0) as i64) as u64);
        let total = ms(s.total_ms);
        match s.end {
            None => Countdown { total, left: ms(s.left_ms).min(total), started: None },
            Some(end) if unix - end > DAY * 60_000 => Countdown { total, left: total, started: None },
            // If the clock was set back, it does not take longer than it did at the last start.
            Some(end) => Countdown { total, left: ms(end - unix).min(ms(s.left_ms)), started: Some(now) },
        }
    }
}

#[derive(Debug, Default)]
pub struct Stopwatch {
    acc: Duration,
    started: Option<u64>,
    pub laps: Vec<Duration>,
}

impl Stopwatch {
    pub fn running(&self) -> bool {
        self.started.is_some()
    }
    pub fn elapsed(&self, now: u64) -> Duration {
        self.acc + self.started.map(|s| Duration::from_millis(now.saturating_sub(s))).unwrap_or_default()
    }
    pub fn toggle(&mut self, now: u64) {
        self.acc = self.elapsed(now);
        self.started = if self.running() { None } else { Some(now) };
    }
    pub fn lap(&mut self, now: u64) {
        if self.running() {
            self.laps.push(self.elapsed(now));
        }
    }
    pub fn reset(&mut self) {
        *self = Stopwatch::default();
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Alarm {
    pub hour: u8,
    pub minute: u8,
    pub label: String,
    pub enabled: bool,
    /// Last day (JDN) it rang, so it rings once per day.
    #[serde(default)]
    pub last: i64,
}

impl Alarm {
    fn minute_of_day(&self) -> i64 {
        (self.hour as i64 * 60 + self.minute as i64).min(DAY - 1)
    }

    /// Rings if its time came after minute `from`, up to and including `now` (local minutes: day number × 1440 + minute of the
    /// day): also when the PC was asleep at that minute, or the clock jumped over it. Not twice for one day.
    fn due(&mut self, from: i64, now: i64) -> bool {
        let today = now.div_euclid(DAY);
        let day = if today * DAY + self.minute_of_day() <= now { today } else { today - 1 };
        let hit = self.enabled && day * DAY + self.minute_of_day() > from && self.last != day;
        if hit {
            self.last = day;
        }
        hit
    }
}

/// The alarms that ring now, if the last look was at minute `from`. At most a day is caught up.
pub fn due(alarms: &mut [Alarm], from: i64, now: i64) -> Vec<Alarm> {
    alarms.iter_mut().filter_map(|a| a.due(from.max(now - DAY), now).then(|| a.clone())).collect()
}

/// Milliseconds until something has to be done: the next alarm or the next day. `ms` is the time of the day.
pub fn next_event(alarms: &[Alarm], ms: i64) -> i64 {
    let day = DAY * 60_000;
    let until = |minute: i64| (minute * 60_000 - ms - 1).rem_euclid(day) + 1;
    alarms.iter().filter(|a| a.enabled).map(|a| until(a.minute_of_day())).chain([until(0)]).min().unwrap_or(day)
}

fn ascii_digits(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '۰'..='۹' => char::from(b'0' + (c as u32 - '۰' as u32) as u8),
            '٠'..='٩' => char::from(b'0' + (c as u32 - '٠' as u32) as u8),
            '٫' => '.',
            c => c,
        })
        .collect()
}

/// "25" (minutes), "90s", "5m", "1h30m", "1h30", "1:30" (m:s), "1:02:03" (h:m:s). From one second to 1000 hours.
pub fn parse_duration(s: &str) -> Option<Duration> {
    let s = ascii_digits(s.trim()).to_lowercase().replace(' ', "");
    let number = |s: &str| -> Option<f64> {
        // `parse` alone would also take "inf", "nan" and "1e9".
        s.chars().all(|c| c.is_ascii_digit() || c == '.').then(|| s.parse().ok()).flatten()
    };
    let mut total = 0.0;
    if s.contains(':') {
        let parts: Vec<f64> = s.split(':').map(number).collect::<Option<_>>()?;
        if parts.len() > 3 {
            return None;
        }
        total = parts.iter().fold(0.0, |t, p| t * 60.0 + p);
    } else {
        let mut rest = s.as_str();
        // A number without a letter counts one unit smaller than the one before it: "1h30", "5m30".
        let mut unit = 60.0;
        while !rest.is_empty() {
            let n = rest.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(rest.len());
            let v = number(&rest[..n])?;
            let c = rest[n..].chars().next();
            unit = match c {
                Some('h') => 3600.0,
                Some('m') => 60.0,
                Some('s') => 1.0,
                Some(_) => return None,
                None if unit == 0.0 => return None,
                None => unit,
            };
            total += v * unit;
            unit = if unit > 60.0 {
                60.0
            } else if unit > 1.0 {
                1.0
            } else {
                0.0
            };
            rest = &rest[n + c.map_or(0, char::len_utf8)..];
        }
    }
    (1.0..=MAX_SECS).contains(&total).then(|| Duration::from_secs_f64(total))
}

/// "07:30 Wake up", "7:30 pm Gym" → (7, 30, "Wake up"), (19, 30, "Gym").
pub fn parse_alarm(s: &str) -> Option<Alarm> {
    let s = s.trim();
    let (time, label) = s.split_once(char::is_whitespace).unwrap_or((s, ""));
    let time = ascii_digits(time).to_lowercase();
    let mut label = label.trim();
    let (word, rest) = label.split_once(char::is_whitespace).unwrap_or((label, ""));
    let half = |s: &str| match s {
        "am" | "a.m." => Some(0),
        "pm" | "p.m." => Some(12),
        _ => None,
    };
    let (mut add, mut time) = (None, time.as_str());
    if let Some(h) = half(&word.to_lowercase()) {
        (add, label) = (Some(h), rest.trim());
    } else if let Some(i) = time.find(['a', 'p']) {
        (add, time) = (Some(half(&time[i..])?), &time[..i]);
    }
    let (h, m) = time.split_once(':')?;
    if h.starts_with('+') || m.starts_with('+') || !(1..=2).contains(&h.len()) || !(1..=2).contains(&m.len()) {
        return None;
    }
    let (mut hour, minute): (u8, u8) = (h.parse().ok()?, m.parse().ok()?);
    if let Some(a) = add {
        if !(1..=12).contains(&hour) {
            return None;
        }
        hour = hour % 12 + a;
    }
    (hour < 24 && minute < 60).then_some(Alarm { hour, minute, label: label.to_string(), enabled: true, last: 0 })
}

pub fn fmt_hms(d: Duration, tenths: bool) -> String {
    let t = d.as_millis() as u64;
    let (h, m, s, ds) = (t / 3_600_000, t / 60_000 % 60, t / 1000 % 60, t / 100 % 10);
    let base = if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m:02}:{s:02}") };
    if tenths { format!("{base}.{ds}") } else { base }
}

/// What is left, in whole seconds: 0:00 only when the time is up.
pub fn fmt_left(d: Duration) -> String {
    fmt_hms(Duration::from_secs(d.as_millis().div_ceil(1000) as u64), false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration as D;

    #[test]
    fn durations() {
        for (s, secs) in [
            ("25", 1500),
            ("90s", 90),
            ("5m", 300),
            ("1h30m", 5400),
            ("1h30", 5400),
            ("5m30", 330),
            ("5m30s", 330),
            ("1.5h", 5400),
            ("1:30", 90),
            ("1:02:03", 3723),
            ("۵", 300),
            ("۱٫۵", 90),
            ("1000h", 3_600_000),
        ] {
            assert_eq!(parse_duration(s), Some(D::from_secs(secs)), "{s}");
        }
        for s in [
            "",
            "x",
            "0",
            "0:00",
            "0.001",
            "inf",
            "nan",
            "1e3",
            "-5",
            "1e30",
            "9".repeat(40).as_str(),
            "999999999999999999:00",
            "5s30",
            "1:2:3:4",
            ":",
            ".",
            "m",
            "1001h",
            "5é",
        ] {
            assert_eq!(parse_duration(s), None, "{s}");
        }
        assert_eq!(fmt_hms(D::from_millis(3_723_400), true), "1:02:03.4");
        assert_eq!([0, 1, 1000, 1001].map(|m| fmt_left(D::from_millis(m))), ["00:00", "00:01", "00:01", "00:02"]);
    }

    #[test]
    fn alarm_texts() {
        let p = |s: &str| parse_alarm(s).map(|a| (a.hour, a.minute, a.label));
        assert_eq!(p("07:30 Wake up"), Some((7, 30, "Wake up".into())));
        assert_eq!(p("۲۲:۰۵"), Some((22, 5, "".into())));
        assert_eq!(p("۷:۳۰ دور ۲"), Some((7, 30, "دور ۲".into())));
        assert_eq!(p("7:30 pm Gym"), Some((19, 30, "Gym".into())));
        assert_eq!(p("12:15am"), Some((0, 15, "".into())));
        assert_eq!(p("12:15 PM"), Some((12, 15, "".into())));
        assert_eq!(p("7:30 pmdarim"), Some((7, 30, "pmdarim".into())));
        for bad in ["", "25:00", "7:60", "7", "x", "-1:30", "+7:30", "13:00 pm", "7:30:15", "7:30px", ":", "0007:30"] {
            assert_eq!(p(bad), None, "{bad}");
        }
    }

    #[test]
    fn countdown_and_stopwatch() {
        let mut c = Countdown::default();
        c.set(D::from_secs(60));
        c.start(1000);
        assert!(c.running() && !c.finished(60_999));
        c.pause(31_000);
        assert_eq!(c.remaining(999_999), D::from_secs(30));
        c.start(100_000);
        // Asleep far beyond the end: once, not again.
        assert!(c.finished(9_000_000));
        assert!(!c.finished(9_000_001) && !c.running());
        let mut s = Stopwatch::default();
        s.toggle(0);
        s.lap(20);
        s.toggle(50);
        s.toggle(1000);
        assert_eq!((s.elapsed(1010), s.laps.len()), (D::from_millis(60), 1));
    }

    #[test]
    fn a_timer_survives_a_restart() {
        let mut c = Countdown::default();
        assert_eq!(c.save(0, 0), None);
        c.set(D::from_secs(600));
        assert_eq!(c.save(0, 0), None);
        c.start(5_000);
        let s = c.save(65_000, 1_000_000).unwrap();
        // The PC was restarted: ticks begin again. Two minutes later:
        let mut r = Countdown::restore(&s, 10, 1_120_000);
        assert!(r.running() && !r.finished(10));
        assert_eq!((r.remaining(10), r.total), (D::from_secs(420), D::from_secs(600)));
        // It ended in the meantime: once, now. Two days ago: not any more.
        assert!(Countdown::restore(&s, 10, 2_000_000).finished(10));
        let mut old = Countdown::restore(&s, 10, 1_000_000 + 2 * 86_400_000);
        assert!(!old.finished(10) && old.remaining(0) == D::from_secs(600));
        // The clock was set back a year: it does not run for a year.
        assert_eq!(Countdown::restore(&s, 10, -9_000_000_000).remaining(10), D::from_secs(540));
        c.pause(65_000);
        let p = Countdown::restore(&c.save(65_000, 0).unwrap(), 0, 99);
        assert!(!p.running() && p.remaining(0) == D::from_secs(540));
    }

    fn at(h: u8, m: u8) -> Alarm {
        Alarm { hour: h, minute: m, label: format!("{h}:{m}"), enabled: true, last: 0 }
    }
    /// Minute `h:m` of day 1000 + `d`.
    fn t(d: i64, h: i64, m: i64) -> i64 {
        (1000 + d) * DAY + h * 60 + m
    }
    fn names(v: Vec<Alarm>) -> String {
        v.iter().map(|a| a.label.as_str()).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn alarms_ring_once_a_day() {
        let mut a = vec![at(7, 30), at(7, 30), at(9, 0), at(0, 0), at(23, 59)];
        a[2].enabled = false;
        // Three days, minute by minute, looking twice per minute.
        let mut n = 0;
        for now in t(0, 0, 1)..=t(3, 0, 0) {
            n += due(&mut a, now - 1, now).len() + due(&mut a, now - 1, now).len();
        }
        assert_eq!(n, 4 * 3);
        // Several at once.
        let mut a = vec![at(7, 30), at(7, 30), at(7, 31)];
        assert_eq!(names(due(&mut a, t(0, 7, 29), t(0, 7, 30))), "7:30 7:30");
    }

    #[test]
    fn sleep_clock_changes_and_midnight() {
        // Asleep from 23:00 to 8:00: what was missed rings once, on waking up.
        let mut a = vec![at(7, 30), at(23, 30), at(9, 0), at(22, 0)];
        assert_eq!(names(due(&mut a, t(0, 23, 0), t(1, 8, 0))), "7:30 23:30");
        assert_eq!(names(due(&mut a, t(1, 8, 0), t(1, 22, 0))), "9:0 22:0");
        // A week asleep: once, not seven times.
        assert_eq!(due(&mut a, t(1, 22, 0), t(8, 22, 0)).len(), 4);
        // Summer time begins: 2:00 becomes 3:00, 2:30 does not exist.
        let mut a = vec![at(2, 30)];
        assert_eq!(due(&mut a, t(0, 1, 59), t(0, 3, 0)).len(), 1);
        // It ends: 2:30 comes twice.
        assert_eq!(due(&mut a, t(1, 2, 29), t(1, 2, 30)).len(), 1);
        assert_eq!(due(&mut a, t(1, 2, 0), t(1, 2, 30)).len(), 0);
        // The clock was a day ahead by mistake: the right day still counts.
        let mut a = vec![at(7, 0)];
        assert_eq!(due(&mut a, t(5, 6, 59), t(5, 7, 0)).len(), 1);
        assert_eq!(due(&mut a, t(4, 6, 59), t(4, 7, 0)).len(), 1);
        // An alarm for a time that has passed waits for tomorrow.
        let mut a = vec![at(7, 0)];
        assert_eq!(due(&mut a, t(0, 9, 0), t(0, 9, 1)).len(), 0);
    }

    #[test]
    fn sleeps_until_the_next_event() {
        let ms = |h: i64, m: i64, s: i64| ((h * 60 + m) * 60 + s) * 1000;
        let mut a = vec![at(7, 30), at(20, 0)];
        assert_eq!(next_event(&a, ms(7, 0, 0)), ms(0, 30, 0));
        assert_eq!(next_event(&a, ms(7, 30, 0)), ms(12, 30, 0));
        assert_eq!(next_event(&a, ms(20, 0, 1)), ms(3, 59, 59));
        a[1].enabled = false;
        assert_eq!(next_event(&a, ms(7, 30, 1)), ms(16, 29, 59));
        assert_eq!(next_event(&[], 0), ms(24, 0, 0));
    }
}
