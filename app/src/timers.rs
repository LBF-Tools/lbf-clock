// SPDX-License-Identifier: MIT
//! Countdown timer, stopwatch and daily alarms (logic only; the flyout draws them).

use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Debug, Default)]
pub struct Countdown {
    pub total: Duration,
    left: Duration,
    started: Option<Instant>,
}

impl Countdown {
    pub fn set(&mut self, d: Duration) {
        *self = Countdown { total: d, left: d, started: None };
    }
    pub fn running(&self) -> bool {
        self.started.is_some()
    }
    pub fn remaining(&self) -> Duration {
        match self.started {
            Some(s) => self.left.saturating_sub(s.elapsed()),
            None => self.left,
        }
    }
    pub fn start(&mut self) {
        if self.started.is_none() && !self.left.is_zero() {
            self.started = Some(Instant::now());
        }
    }
    pub fn pause(&mut self) {
        self.left = self.remaining();
        self.started = None;
    }
    pub fn reset(&mut self) {
        self.left = self.total;
        self.started = None;
    }
    /// True once, when the countdown reaches zero.
    pub fn finished(&mut self) -> bool {
        if self.running() && self.remaining().is_zero() {
            self.started = None;
            self.left = Duration::ZERO;
            return true;
        }
        false
    }
}

#[derive(Debug, Default)]
pub struct Stopwatch {
    acc: Duration,
    started: Option<Instant>,
    pub laps: Vec<Duration>,
}

impl Stopwatch {
    pub fn running(&self) -> bool {
        self.started.is_some()
    }
    pub fn elapsed(&self) -> Duration {
        self.acc + self.started.map(|s| s.elapsed()).unwrap_or_default()
    }
    pub fn toggle(&mut self) {
        match self.started.take() {
            Some(s) => self.acc += s.elapsed(),
            None => self.started = Some(Instant::now()),
        }
    }
    pub fn lap(&mut self) {
        if self.running() {
            self.laps.push(self.elapsed());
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

fn ascii_digits(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '۰'..='۹' => char::from(b'0' + (c as u32 - '۰' as u32) as u8),
            '٠'..='٩' => char::from(b'0' + (c as u32 - '٠' as u32) as u8),
            c => c,
        })
        .collect()
}

/// "25" (minutes), "90s", "5m", "1h30m", "1:30" (m:s), "1:02:03" (h:m:s).
pub fn parse_duration(s: &str) -> Option<Duration> {
    let s = ascii_digits(s.trim()).to_lowercase().replace(' ', "");
    if s.is_empty() {
        return None;
    }
    if s.contains(':') {
        let parts: Vec<u64> = s.split(':').map(|p| p.parse().ok()).collect::<Option<_>>()?;
        let secs = match parts.as_slice() {
            [m, sec] => m * 60 + sec,
            [h, m, sec] => h * 3600 + m * 60 + sec,
            _ => return None,
        };
        return (secs > 0).then(|| Duration::from_secs(secs));
    }
    if let Ok(m) = s.parse::<f64>() {
        return (m > 0.0).then(|| Duration::from_secs_f64(m * 60.0));
    }
    let mut total = 0f64;
    let mut num = String::new();
    for c in s.chars() {
        if c.is_ascii_digit() || c == '.' {
            num.push(c);
        } else {
            let n: f64 = num.parse().ok()?;
            num.clear();
            total += n * match c {
                'h' => 3600.0,
                'm' => 60.0,
                's' => 1.0,
                _ => return None,
            };
        }
    }
    if !num.is_empty() {
        total += num.parse::<f64>().ok()? * 60.0;
    }
    (total > 0.0).then(|| Duration::from_secs_f64(total))
}

/// "07:30 Wake up" → (7, 30, "Wake up").
pub fn parse_alarm(s: &str) -> Option<Alarm> {
    let s = ascii_digits(s.trim());
    let (time, label) = s.split_once(' ').map(|(a, b)| (a.to_string(), b.trim().to_string())).unwrap_or((s.clone(), String::new()));
    let (h, m) = time.split_once(':')?;
    let (hour, minute): (u8, u8) = (h.parse().ok()?, m.parse().ok()?);
    (hour < 24 && minute < 60).then_some(Alarm { hour, minute, label, enabled: true, last: 0 })
}

pub fn fmt_hms(d: Duration, tenths: bool) -> String {
    let t = d.as_millis() as u64;
    let (h, m, s, ds) = (t / 3_600_000, t / 60_000 % 60, t / 1000 % 60, t / 100 % 10);
    let base = if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m:02}:{s:02}") };
    if tenths { format!("{base}.{ds}") } else { base }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations() {
        assert_eq!(parse_duration("25"), Some(Duration::from_secs(1500)));
        assert_eq!(parse_duration("90s"), Some(Duration::from_secs(90)));
        assert_eq!(parse_duration("1h30m"), Some(Duration::from_secs(5400)));
        assert_eq!(parse_duration("1:30"), Some(Duration::from_secs(90)));
        assert_eq!(parse_duration("1:02:03"), Some(Duration::from_secs(3723)));
        assert_eq!(parse_duration("۵"), Some(Duration::from_secs(300)));
        assert_eq!(parse_duration("x"), None);
        assert_eq!(fmt_hms(Duration::from_millis(3_723_400), true), "1:02:03.4");
    }

    #[test]
    fn alarms() {
        assert_eq!(parse_alarm("07:30 Wake up").map(|a| (a.hour, a.minute, a.label)), Some((7, 30, "Wake up".into())));
        assert_eq!(parse_alarm("۲۲:۰۵").map(|a| (a.hour, a.minute)), Some((22, 5)));
        assert!(parse_alarm("25:00").is_none());
    }

    #[test]
    fn countdown_and_stopwatch() {
        let mut c = Countdown::default();
        c.set(Duration::from_millis(30));
        c.start();
        assert!(c.running() && !c.finished());
        std::thread::sleep(Duration::from_millis(40));
        assert!(c.finished());
        assert!(!c.finished());
        let mut s = Stopwatch::default();
        s.toggle();
        std::thread::sleep(Duration::from_millis(20));
        s.lap();
        s.toggle();
        assert!(s.elapsed() >= Duration::from_millis(20) && s.laps.len() == 1);
    }
}
