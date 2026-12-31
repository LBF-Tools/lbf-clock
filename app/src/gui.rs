// SPDX-License-Identifier: MIT
//! Tray icon (today's day number) + flyout with clock, three calendars and a month grid.

use crate::timers::{self, Alarm, Countdown, SavedTimer, Stopwatch};
use crate::{TOOL, WINDOW_CLASS};
use lbf_calendar::{self as cal, Calendar, Date, Lang};
use lbf_core::{AppPaths, CommonSettings, settings as cfg};
use lbf_i18n::{Arg, num, tr, tr_args};
use lbf_ui::dialogs::{self, Icon};
use lbf_ui::font::FontKind;
use lbf_ui::layout::Rect;
use lbf_ui::listview::Align;
use lbf_ui::theme::TextColor;
use lbf_ui::tray::{self, TrayIcon};
use lbf_ui::window::{self, WindowSpec};
use lbf_ui::{Ctl, EditOpts, Flow, Handler, ListView, Win};
use lbf_win::registry::{HKEY_CURRENT_USER, RegKey};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{COLORREF, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows::Win32::UI::WindowsAndMessaging::*;

const ID_TIME: u16 = 100;
const ID_DATE1: u16 = 101;
const ID_DATE2: u16 = 102;
const ID_DATE3: u16 = 103;
const ID_PREV: u16 = 104;
const ID_NEXT: u16 = 105;
const ID_TITLE: u16 = 106;
const ID_TODAY: u16 = 107;
const ID_CAL_BASE: u16 = 110; // 3 calendar choices
const ID_COPY: u16 = 120;
const ID_NOTE: u16 = 121;
const ID_VIEW_CAL: u16 = 130;
const ID_VIEW_TIMERS: u16 = 131;
const ID_T_LEFT: u16 = 140;
const ID_T_INPUT: u16 = 141;
const ID_T_START: u16 = 142;
const ID_T_RESET: u16 = 143;
const ID_T_POMO: u16 = 144;
const ID_SW_TIME: u16 = 150;
const ID_SW_START: u16 = 151;
const ID_SW_LAP: u16 = 152;
const ID_SW_RESET: u16 = 153;
const ID_SW_LAPS: u16 = 154;
const ID_AL_LIST: u16 = 160;
const ID_AL_INPUT: u16 = 161;
const ID_AL_ADD: u16 = 162;
const ID_AL_DEL: u16 = 163;
const ID_AL_TOGGLE: u16 = 164;
const ID_H_TIMER: u16 = 170;
const ID_H_SW: u16 = 171;
const ID_H_AL: u16 = 172;
const TIMER_TICK: usize = 3;

const MSG_TRAY: u32 = lbf_ui::WM_TOOL + 1;
const MSG_INIT: u32 = lbf_ui::WM_TOOL + 2;
const TIMER_SECOND: usize = 1;
/// Runs out at the next alarm or midnight.
const TIMER_EVENT: usize = 2;
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "LBF Clock";

const MENU_SHOW: u16 = 900;
const MENU_AUTOSTART: u16 = 901;
const MENU_LANG_SYS: u16 = 910;
const MENU_LANG_EN: u16 = 911;
const MENU_LANG_FA: u16 = 912;
const MENU_ABOUT: u16 = 930;
const MENU_EXIT: u16 = 999;

const CALENDARS: [Calendar; 3] = [Calendar::Jalali, Calendar::Gregorian, Calendar::Islamic];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Primary {
    #[default]
    Auto,
    Jalali,
    Gregorian,
    Islamic,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    primary: Primary,
    alarms: Vec<Alarm>,
    last_timer: String,
    /// A countdown that has not ended.
    timer: Option<SavedTimer>,
}

struct Ui {
    time: Ctl,
    dates: [Ctl; 3],
    prev: Ctl,
    next: Ctl,
    title: Ctl,
    today: Ctl,
    cals: Vec<Ctl>,
    copy: Ctl,
    note: Ctl,
    view_cal: Ctl,
    view_timers: Ctl,
    t: TimerUi,
}

/// Controls of the Timers view.
struct TimerUi {
    h_timer: Ctl,
    left: Ctl,
    input: Ctl,
    start: Ctl,
    reset: Ctl,
    pomo: Ctl,
    h_sw: Ctl,
    sw: Ctl,
    sw_start: Ctl,
    sw_lap: Ctl,
    sw_reset: Ctl,
    laps: Ctl,
    h_al: Ctl,
    alarms: ListView,
    al_input: Ctl,
    al_add: Ctl,
    al_del: Ctl,
    al_toggle: Ctl,
}

impl TimerUi {
    fn all(&self) -> Vec<Ctl> {
        vec![
            self.h_timer,
            self.left,
            self.input,
            self.start,
            self.reset,
            self.pomo,
            self.h_sw,
            self.sw,
            self.sw_start,
            self.sw_lap,
            self.sw_reset,
            self.laps,
            self.h_al,
            self.alarms.ctl(),
            self.al_input,
            self.al_add,
            self.al_del,
            self.al_toggle,
        ]
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Calendar,
    Timers,
}

struct App {
    paths: AppPaths,
    settings: Settings,
    ui: Option<Ui>,
    tray: Option<TrayIcon>,
    icon: HICON,
    taskbar_created: u32,
    /// Shown month in the primary calendar.
    view: (i64, u32),
    /// Day whose conversions are shown (defaults to today).
    selected: i64,
    today: i64,
    grid: Rect,
    exiting: bool,
    show_on_start: bool,
    tab: View,
    countdown: Countdown,
    stopwatch: Stopwatch,
    /// Local minute (see `timers::due`) up to which alarms have been looked at.
    checked: i64,
    /// When the focus went elsewhere and closed the flyout.
    hidden_at: Option<Instant>,
    /// "Copied" is shown on the button since then.
    copied_at: Option<Instant>,
}

pub fn run(paths: AppPaths, background: bool) {
    let settings: Settings = cfg::load(&paths.settings_file());
    let now = local_now();
    let today = now.jdn;
    let countdown = settings.timer.as_ref().map(|t| Countdown::restore(t, timers::ticks(), timers::unix_ms())).unwrap_or_default();
    let app = App {
        paths,
        settings,
        ui: None,
        tray: None,
        icon: HICON::default(),
        taskbar_created: tray::taskbar_created_message(),
        view: (0, 1),
        selected: today,
        today,
        grid: Rect::default(),
        exiting: false,
        show_on_start: !background,
        tab: View::Calendar,
        countdown,
        stopwatch: Stopwatch::default(),
        // An alarm of this very minute still rings.
        checked: now.minute() - 1,
        hidden_at: None,
        copied_at: None,
    };
    let spec = WindowSpec {
        class: WINDOW_CLASS.into(),
        title: tr("app-title"),
        width: 380,
        height: 600,
        min_width: 320,
        min_height: 420,
        accept_files: false,
        main: true,
        popup: true,
    };
    if window::create(spec, Box::new(app)).is_ok() {
        lbf_ui::run();
    }
}

fn lang() -> Lang {
    if lbf_i18n::lang() == "fa" { Lang::Fa } else { Lang::En }
}

/// Date and time of the clock here, read at one moment.
struct Now {
    jdn: i64,
    ms: i64,
}

impl Now {
    fn minute(&self) -> i64 {
        self.jdn * timers::DAY + self.ms / 60_000
    }
}

fn local_now() -> Now {
    // SAFETY: plain query.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let jdn = cal::gregorian_to_jdn(Date::new(t.wYear as i64, t.wMonth as u32, t.wDay as u32));
    Now { jdn, ms: ((t.wHour as i64 * 60 + t.wMinute as i64) * 60 + t.wSecond as i64) * 1000 + t.wMilliseconds as i64 }
}

/// "سه‌شنبه ۱ دی ۱۴۰۵" / "Tuesday, 22 December 2026".
fn format_date(c: Calendar, jdn: i64) -> String {
    let d = cal::from_jdn(c, jdn);
    let wd = cal::weekday_name(cal::weekday(jdn), lang(), false);
    let m = cal::month_name(c, d.month, lang());
    match lang() {
        Lang::Fa => format!("{wd} {} {m} {}", num(d.day), num(d.year)),
        Lang::En => format!("{wd}, {} {m} {}", d.day, d.year),
    }
}

/// Days shown in red. Besides the fixed holidays of `lbf-calendar`, the 30th of Esfand, which only leap years have, is one.
fn is_red(primary: Calendar, jdn: i64) -> bool {
    if primary == Calendar::Gregorian {
        return false;
    }
    let d = cal::jdn_to_jalali(jdn);
    cal::weekday(jdn) == 5 || (d.month, d.day) == (12, 30) || cal::IRAN_FIXED_HOLIDAYS.contains(&(d.month, d.day))
}

/// The month `delta` months later, if the conversions still hold there (Solar Hijri 1178 to 3177).
fn step(p: Calendar, view: (i64, u32), delta: i32) -> Option<(i64, u32)> {
    let n = view.0 * 12 + view.1 as i64 - 1 + delta as i64;
    let v = (n.div_euclid(12), n.rem_euclid(12) as u32 + 1);
    let first = cal::to_jdn(p, Date::new(v.0, v.1, 1));
    (cal::jalali_to_jdn(Date::new(1178, 1, 1))..cal::jalali_to_jdn(Date::new(3177, 1, 1))).contains(&first).then_some(v)
}

/// Changes the settings all LBF tools share. They are read again first: LBF Hub or another tool may have changed them.
fn change_common(file: &std::path::Path, change: impl FnOnce(&mut CommonSettings)) -> std::io::Result<()> {
    let mut c: CommonSettings = cfg::load(file);
    change(&mut c);
    cfg::save(file, &c)
}

impl App {
    fn primary(&self) -> Calendar {
        match self.settings.primary {
            Primary::Jalali => Calendar::Jalali,
            Primary::Gregorian => Calendar::Gregorian,
            Primary::Islamic => Calendar::Islamic,
            Primary::Auto => {
                if lang() == Lang::Fa {
                    Calendar::Jalali
                } else {
                    Calendar::Gregorian
                }
            }
        }
    }

    fn ui(&self) -> &Ui {
        self.ui.as_ref().expect("created")
    }

    fn reset_view(&mut self) {
        self.go_to(self.today);
    }

    /// Selects a day and shows its month.
    fn go_to(&mut self, jdn: i64) {
        let d = cal::from_jdn(self.primary(), jdn);
        self.view = (d.year, d.month);
        self.selected = jdn;
    }

    /// Saves the settings; if that fails, an alarm would be gone after a restart, so say it at `at`.
    fn save(&self, at: &Ctl) {
        if let Err(e) = cfg::save(&self.paths.settings_file(), &self.settings) {
            at.set_text(&tr_args("not-saved", &[("error", Arg::from(e.to_string()))]));
            at.set_color(Some(TextColor::Bad));
        }
    }

    /// Heading of a part of the timers view, or what is wrong with the text below it.
    fn head(&self, c: &Ctl, key: &str, bad: bool) {
        c.set_text(&tr(key));
        c.set_color(bad.then_some(TextColor::Bad));
    }

    /// Keeps the countdown for the next start.
    fn keep_timer(&mut self) {
        self.settings.timer = self.countdown.save(timers::ticks(), timers::unix_ms());
        self.save(&self.ui().t.h_timer);
    }

    /// The dates, or the time left.
    fn tip(&self) -> String {
        if self.countdown.running() {
            return format!("⏱ {}", num(timers::fmt_left(self.countdown.remaining(timers::ticks()))));
        }
        let p = self.primary();
        let rest: Vec<String> = CALENDARS.iter().filter(|c| **c != p).map(|c| format_date(*c, self.today)).collect();
        format!("{}\n{}", format_date(p, self.today), rest.join("\n"))
    }

    fn update_tray(&mut self, w: Win) {
        let p = self.primary();
        let d = cal::from_jdn(p, self.today);
        let size = w.s(32).max(16);
        let pal = lbf_ui::theme::palette();
        let new_icon = tray::text_icon(&num(d.day), size, pal.accent.0, 0x00FF_FFFF);
        let tip = self.tip();
        match &self.tray {
            Some(t) => t.update(Some(new_icon), Some(&tip)),
            None => self.tray = Some(TrayIcon::add(w.hwnd, 1, MSG_TRAY, new_icon, &tip)),
        }
        if !self.icon.is_invalid() {
            // SAFETY: the previous icon was created by us and is no longer used by the tray.
            unsafe {
                let _ = DestroyIcon(self.icon);
            }
        }
        self.icon = new_icon;
    }

    fn update_labels(&self) {
        let Some(ui) = &self.ui else { return };
        let s = local_now().ms / 1000;
        let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
        ui.time.set_text(&num(format!("{h:02}:{m:02}:{s:02}")));
        let p = self.primary();
        let order: Vec<Calendar> = std::iter::once(p).chain(CALENDARS.iter().copied().filter(|c| *c != p)).collect();
        for (i, c) in order.iter().enumerate() {
            let label = match c {
                Calendar::Islamic => format!("{} — {}", format_date(*c, self.selected), tr("cal-islamic")),
                _ => format_date(*c, self.selected),
            };
            ui.dates[i].set_text(&label);
        }
        let title = format!("{} {}", cal::month_name(p, self.view.1, lang()), num(self.view.0));
        ui.title.set_text(&title);
        ui.note.set_text(&if p == Calendar::Gregorian { String::new() } else { tr("holiday-note") });
        for (i, c) in ui.cals.iter().enumerate() {
            c.set_checked(CALENDARS[i] == p);
        }
    }

    fn show(&mut self, w: Win) {
        self.check_clock(w);
        self.reset_view();
        self.show_copied(None);
        let (cx, cy) = window::cursor_pos();
        let area = window::work_area_at(cx, cy);
        // Small screens with large scaling: the top has to stay on the screen.
        let (fw, fh) = (w.s(380), w.s(600).min(area.h - w.s(24)));
        let x = if lbf_i18n::is_rtl() { area.x + w.s(12) } else { area.right() - fw - w.s(12) };
        w.set_bounds(Rect::new(x, area.bottom() - fh - w.s(12), fw, fh));
        self.update_labels();
        w.set_visible(true);
        w.activate();
        self.next_second(w);
        self.update_timer_labels();
        self.sync_tick(w);
        w.invalidate();
    }

    fn hide(&self, w: Win) {
        w.kill_timer(TIMER_SECOND);
        w.set_visible(false);
        self.sync_tick(w);
    }

    /// Wakes up when the shown second changes.
    fn next_second(&self, w: Win) {
        w.set_timer(TIMER_SECOND, 1005 - (local_now().ms % 1000) as u32);
    }

    /// The text of the copy button: what came of copying, for a moment, or its name.
    fn show_copied(&mut self, done: Option<bool>) {
        self.copied_at = done.map(|_| Instant::now());
        self.ui().copy.set_text(&tr(match done {
            None => "copy-date",
            Some(true) => "copied",
            Some(false) => "not-copied",
        }));
    }

    fn step_month(&mut self, delta: i32) {
        if let Some(v) = step(self.primary(), self.view, delta) {
            self.view = v;
        }
    }

    /// Grid cells: (jdn, row, col) for the shown month.
    fn cells(&self) -> Vec<(i64, i32, i32)> {
        let p = self.primary();
        let first = cal::to_jdn(p, Date::new(self.view.0, self.view.1, 1));
        let len = cal::month_len(p, self.view.0, self.view.1) as i64;
        let fw = cal::first_weekday(p);
        let offset = ((cal::weekday(first) + 7 - fw) % 7) as i64;
        (0..len).map(|i| (first + i, ((offset + i) / 7) as i32, ((offset + i) % 7) as i32)).collect()
    }

    fn paint_grid(&self, w: Win, dc: HDC) {
        let g = self.grid;
        if g.w <= 0 {
            return;
        }
        let pal = lbf_ui::theme::palette();
        let cw = g.w / 7;
        let rh = g.h / 7;
        let p = self.primary();
        let secondary = if p == Calendar::Gregorian { Calendar::Jalali } else { Calendar::Gregorian };
        // SAFETY: GDI drawing on the paint DC; created objects are deleted here.
        unsafe {
            SetBkMode(dc, TRANSPARENT);
            let normal = lbf_ui::font::get(w.dpi(), FontKind::Normal);
            let bold = lbf_ui::font::get(w.dpi(), FontKind::Bold);
            let old = SelectObject(dc, HGDIOBJ(bold.0));
            let fw = cal::first_weekday(p);
            for col in 0..7 {
                let wd = (fw + col as u32) % 7;
                let mut t: Vec<u16> = cal::weekday_name(wd, lang(), true).encode_utf16().collect();
                let mut rc = RECT { left: g.x + col * cw, top: g.y, right: g.x + (col + 1) * cw, bottom: g.y + rh };
                SetTextColor(dc, if wd == 5 && p != Calendar::Gregorian { pal.bad } else { pal.muted });
                DrawTextW(dc, &mut t, &mut rc, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            }
            for (jdn, row, col) in self.cells() {
                let rc = RECT { left: g.x + col * cw + 2, top: g.y + (row + 1) * rh + 2, right: g.x + (col + 1) * cw - 2, bottom: g.y + (row + 2) * rh - 2 };
                let is_today = jdn == self.today;
                let is_sel = jdn == self.selected && !is_today;
                if is_today || is_sel {
                    let b = CreateSolidBrush(if is_today { pal.accent } else { COLORREF(pal.ctl_bg.0 ^ 0x0010_1010) });
                    let pen = CreatePen(PS_NULL, 0, COLORREF(0));
                    let ob = SelectObject(dc, HGDIOBJ(b.0));
                    let op = SelectObject(dc, HGDIOBJ(pen.0));
                    let _ = RoundRect(dc, rc.left, rc.top, rc.right, rc.bottom, w.s(10), w.s(10));
                    SelectObject(dc, ob);
                    SelectObject(dc, op);
                    let _ = DeleteObject(HGDIOBJ(b.0));
                    let _ = DeleteObject(HGDIOBJ(pen.0));
                }
                let d = cal::from_jdn(p, jdn);
                let color = if is_today {
                    COLORREF(0x00FF_FFFF)
                } else if is_red(p, jdn) {
                    pal.bad
                } else {
                    pal.fg
                };
                SetTextColor(dc, color);
                SelectObject(dc, HGDIOBJ(bold.0));
                let mut t: Vec<u16> = num(d.day).encode_utf16().collect();
                let mut top = RECT { bottom: rc.top + (rc.bottom - rc.top) * 2 / 3, ..rc };
                DrawTextW(dc, &mut t, &mut top, DT_CENTER | DT_BOTTOM | DT_SINGLELINE);
                // Small secondary-calendar day underneath.
                let sd = cal::from_jdn(secondary, jdn);
                SelectObject(dc, HGDIOBJ(normal.0));
                SetTextColor(dc, if is_today { COLORREF(0x00FF_FFFF) } else { pal.muted });
                let small = if secondary == Calendar::Gregorian { sd.day.to_string() } else { num(sd.day) };
                let mut t2: Vec<u16> = small.encode_utf16().collect();
                let mut bottom = RECT { top: rc.top + (rc.bottom - rc.top) * 3 / 5, ..rc };
                DrawTextW(dc, &mut t2, &mut bottom, DT_CENTER | DT_TOP | DT_SINGLELINE);
            }
            SelectObject(dc, old);
        }
    }

    fn cell_at(&self, x: i32, y: i32) -> Option<i64> {
        let g = self.grid;
        let (cw, rh) = (g.w / 7, g.h / 7);
        if cw == 0 || rh == 0 || x < g.x || y < g.y + rh {
            return None;
        }
        let (col, row) = ((x - g.x) / cw, (y - g.y) / rh - 1);
        self.cells().into_iter().find(|(_, r, c)| *r == row && *c == col).map(|(j, _, _)| j)
    }

    fn apply_view(&mut self, w: Win) {
        let Some(ui) = &self.ui else { return };
        let cal = self.tab == View::Calendar;
        let mut cal_ctls = vec![ui.dates[0], ui.dates[1], ui.dates[2], ui.prev, ui.next, ui.title, ui.today, ui.copy, ui.note];
        cal_ctls.extend(ui.cals.iter().copied());
        for c in cal_ctls {
            c.show(cal);
        }
        for c in ui.t.all() {
            c.show(!cal);
        }
        ui.view_cal.set_font_kind(w.dpi(), if cal { FontKind::Bold } else { FontKind::Normal });
        ui.view_timers.set_font_kind(w.dpi(), if cal { FontKind::Normal } else { FontKind::Bold });
        self.update_timer_labels();
        let r = w.client_rect();
        self.layout(w, r);
        w.invalidate();
    }

    fn fill_alarms(&self) {
        let Some(ui) = &self.ui else { return };
        ui.t.alarms.clear();
        for a in &self.settings.alarms {
            let on = if a.enabled { tr("yes") } else { tr("no") };
            ui.t.alarms.push_row(&[&num(format!("{:02}:{:02}", a.hour, a.minute)), &a.label, &on]);
        }
    }

    fn alarms_changed(&mut self, w: Win) {
        self.save(&self.ui().t.h_al);
        self.fill_alarms();
        self.arm(w);
    }

    fn update_timer_labels(&self) {
        let Some(ui) = &self.ui else { return };
        let t = &ui.t;
        let now = timers::ticks();
        t.left.set_text(&num(timers::fmt_left(self.countdown.remaining(now))));
        t.start.set_text(&tr(if self.countdown.running() { "pause" } else { "start" }));
        t.sw.set_text(&num(timers::fmt_hms(self.stopwatch.elapsed(now), true)));
        t.sw_start.set_text(&tr(if self.stopwatch.running() { "stop" } else { "start" }));
        let laps: Vec<String> =
            self.stopwatch.laps.iter().enumerate().rev().take(3).map(|(i, d)| num(format!("{}: {}", i + 1, timers::fmt_hms(*d, true)))).collect();
        t.laps.set_text(&laps.join("   "));
    }

    /// Ticks only while a countdown runs (once per second, and when it ends) or the timers are seen changing (10/s).
    fn sync_tick(&self, w: Win) {
        let left = self.countdown.running().then(|| self.countdown.remaining(timers::ticks()).as_millis() as u32);
        let seen = w.is_visible() && self.tab == View::Timers && (left.is_some() || self.stopwatch.running());
        match (seen, left) {
            (true, l) => w.set_timer(TIMER_TICK, l.unwrap_or(100).clamp(10, 100)),
            (_, Some(l)) => w.set_timer(TIMER_TICK, l.clamp(10, 1000)),
            _ => w.kill_timer(TIMER_TICK),
        }
    }

    /// After a change of the countdown or stopwatch by the user.
    fn timers_changed(&mut self, w: Win) {
        self.keep_timer();
        self.update_timer_labels();
        self.sync_tick(w);
        if let Some(t) = &self.tray {
            t.update(None, Some(&self.tip()));
        }
    }

    fn start_countdown(&mut self, d: Duration) {
        self.countdown.set(d);
        self.countdown.start(timers::ticks());
    }

    fn ring(&self, title: &str, text: &str) {
        // To try it out without disturbing anybody.
        #[cfg(debug_assertions)]
        if let Some(f) = std::env::var_os("LBF_CLOCK_RING_LOG") {
            let old = std::fs::read_to_string(&f).unwrap_or_default();
            let _ = std::fs::write(&f, format!("{old}{title}: {}\r\n", text.replace('\n', " | ")));
            return;
        }
        if let Some(t) = &self.tray {
            t.notify(title, text);
        }
        // SAFETY: plain system sound.
        unsafe {
            let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONASTERISK);
        }
    }

    /// Rings the alarms whose time has come, follows the date and sets the timer for the next event. Called then, and when
    /// Windows wakes up or its clock is changed.
    fn check_clock(&mut self, w: Win) {
        // Not before there is an icon to notify from.
        if self.tray.is_none() {
            return;
        }
        let now = local_now();
        let rang = timers::due(&mut self.settings.alarms, self.checked, now.minute());
        self.checked = now.minute();
        if !rang.is_empty() {
            self.save(&self.ui().t.h_al);
            // All in one notification: a second one would replace the first.
            let text: Vec<String> = rang.iter().map(|a| num(format!("{:02}:{:02}", a.hour, a.minute)) + "  " + &a.label).collect();
            self.ring(&tr("alarm"), &text.join("\n"));
        }
        if now.jdn != self.today {
            let old = std::mem::replace(&mut self.today, now.jdn);
            if self.selected == old {
                self.reset_view();
            }
            self.update_tray(w);
            self.update_labels();
            w.invalidate();
        }
        self.arm(w);
    }

    /// Nothing runs until the next alarm or midnight, except that an hour is the longest wait: a last resort if Windows does
    /// not tell about a changed clock.
    fn arm(&self, w: Win) {
        w.set_timer(TIMER_EVENT, timers::next_event(&self.settings.alarms, local_now().ms).clamp(10, 3_600_000) as u32);
    }

    /// Tells about a countdown that has ended.
    fn check_countdown(&mut self, w: Win) {
        if self.countdown.finished(timers::ticks()) {
            self.ring(&tr("timer-done"), &num(timers::fmt_hms(self.countdown.total, false)));
            self.timers_changed(w);
        }
    }

    fn autostart_enabled() -> bool {
        lbf_win::registry::read_string(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE).is_some()
    }

    fn set_autostart(on: bool) -> windows::core::Result<()> {
        let k = RegKey::create(HKEY_CURRENT_USER, RUN_KEY)?;
        if on { k.set_string(RUN_VALUE, &format!("\"{}\" --background", lbf_win::process::current_exe().display())) } else { k.delete_value(RUN_VALUE) }
    }

    fn tray_menu(&mut self, w: Win) {
        let check = |b: bool, s: String| if b { format!("✓ {s}") } else { s };
        let l = cfg::load::<CommonSettings>(&self.paths.common_file).language.unwrap_or_default();
        let items = [
            Some((MENU_SHOW, tr("menu-show"))),
            Some((MENU_AUTOSTART, check(Self::autostart_enabled(), tr("menu-autostart")))),
            None,
            Some((MENU_LANG_SYS, check(l.is_empty(), tr("menu-lang-system")))),
            Some((MENU_LANG_EN, check(l == "en", tr("menu-lang-en")))),
            Some((MENU_LANG_FA, check(l == "fa", tr("menu-lang-fa")))),
            None,
            Some((MENU_ABOUT, tr("menu-about"))),
            Some((MENU_EXIT, tr("menu-exit"))),
        ];
        let refs: Vec<tray::MenuItem> = items.iter().map(|i| i.as_ref().map(|(id, s)| (*id, s.as_str()))).collect();
        match tray::popup_menu(w.hwnd, &refs) {
            Some(MENU_SHOW) => self.show(w),
            Some(MENU_AUTOSTART) => {
                if let Err(e) = Self::set_autostart(!Self::autostart_enabled()) {
                    dialogs::message(None, &tr_args("not-saved", &[("error", Arg::from(e.message()))]), &tr("app-title"), Icon::Warning);
                }
            }
            Some(id @ (MENU_LANG_SYS | MENU_LANG_EN | MENU_LANG_FA)) => {
                let language = match id {
                    MENU_LANG_EN => Some("en".into()),
                    MENU_LANG_FA => Some("fa".into()),
                    _ => None,
                };
                match change_common(&self.paths.common_file, |c| c.language = language) {
                    Ok(()) => {
                        lbf_core::broadcast::settings_changed();
                        dialogs::message(None, &tr("restart-to-apply"), &tr("app-title"), Icon::Info);
                    }
                    Err(e) => dialogs::message(None, &tr_args("not-saved", &[("error", Arg::from(e.to_string()))]), &tr("app-title"), Icon::Warning),
                }
            }
            Some(MENU_ABOUT) => {
                let text = tr_args("about-text", &[("name", Arg::from(TOOL.name)), ("version", Arg::from(TOOL.version))]);
                dialogs::message(None, &text, &tr("about"), Icon::Info);
            }
            Some(MENU_EXIT) => {
                self.exiting = true;
                w.close();
            }
            _ => {}
        }
    }
}

impl Handler for App {
    fn on_create(&mut self, w: Win) {
        w.round_corners();
        let time = Ctl::label(w, ID_TIME, "");
        time.set_font_kind(w.dpi(), FontKind::Heading);
        let d1 = Ctl::label(w, ID_DATE1, "");
        d1.set_font_kind(w.dpi(), FontKind::Bold);
        let d2 = Ctl::label(w, ID_DATE2, "");
        d2.set_color(Some(TextColor::Muted));
        let d3 = Ctl::label(w, ID_DATE3, "");
        d3.set_color(Some(TextColor::Muted));
        let title = Ctl::label(w, ID_TITLE, "");
        title.set_font_kind(w.dpi(), FontKind::Bold);
        let cals =
            ["cal-jalali", "cal-gregorian", "cal-islamic"].iter().enumerate().map(|(i, k)| Ctl::checkbox(w, ID_CAL_BASE + i as u16, &tr(k), false)).collect();
        // Two lines: not `Ctl::label`, which has only one.
        let note = Ctl::raw(w, "STATIC", &tr("holiday-note"), 0x80 /*SS_NOPREFIX*/, 0, ID_NOTE);
        note.set_color(Some(TextColor::Muted));
        // Windows mirrors these two signs in right-to-left texts, so they point in reading direction there, too.
        self.ui = Some(Ui {
            time,
            dates: [d1, d2, d3],
            prev: Ctl::button(w, ID_PREV, "‹"),
            next: Ctl::button(w, ID_NEXT, "›"),
            title,
            today: Ctl::button(w, ID_TODAY, &tr("today")),
            cals,
            copy: Ctl::button(w, ID_COPY, &tr("copy-date")),
            note,
            view_cal: Ctl::button(w, ID_VIEW_CAL, &tr("view-calendar")),
            view_timers: Ctl::button(w, ID_VIEW_TIMERS, &tr("view-timers")),
            t: {
                let head = |id, k: &str| {
                    let c = Ctl::label(w, id, &tr(k));
                    c.set_font_kind(w.dpi(), FontKind::Bold);
                    c
                };
                let big = |id| {
                    let c = Ctl::label(w, id, "00:00");
                    c.set_font_kind(w.dpi(), FontKind::Heading);
                    c
                };
                let input = Ctl::edit(w, ID_T_INPUT, &self.settings.last_timer, EditOpts::default());
                input.set_cue(&tr("timer-cue"));
                let al_input = Ctl::edit(w, ID_AL_INPUT, "", EditOpts::default());
                al_input.set_cue(&tr("alarm-cue"));
                let alarms = ListView::create(w, ID_AL_LIST);
                alarms.set_columns(&[
                    (tr("col-time"), w.s(70), Align::Start),
                    (tr("col-label"), w.s(180), Align::Start),
                    (tr("col-on"), w.s(60), Align::Start),
                ]);
                let laps = Ctl::label(w, ID_SW_LAPS, "");
                laps.set_color(Some(TextColor::Muted));
                TimerUi {
                    h_timer: head(ID_H_TIMER, "timer"),
                    left: big(ID_T_LEFT),
                    input,
                    start: Ctl::button(w, ID_T_START, &tr("start")),
                    reset: Ctl::button(w, ID_T_RESET, &tr("reset")),
                    pomo: Ctl::button(w, ID_T_POMO, &tr("pomodoro")),
                    h_sw: head(ID_H_SW, "stopwatch"),
                    sw: big(ID_SW_TIME),
                    sw_start: Ctl::button(w, ID_SW_START, &tr("start")),
                    sw_lap: Ctl::button(w, ID_SW_LAP, &tr("lap")),
                    sw_reset: Ctl::button(w, ID_SW_RESET, &tr("reset")),
                    laps,
                    h_al: head(ID_H_AL, "alarms"),
                    alarms,
                    al_input,
                    al_add: Ctl::button(w, ID_AL_ADD, &tr("add")),
                    al_del: Ctl::button(w, ID_AL_DEL, &tr("delete")),
                    al_toggle: Ctl::button(w, ID_AL_TOGGLE, &tr("on-off")),
                }
            },
        });
        self.fill_alarms();
        self.apply_view(w);
        self.reset_view();
        if self.show_on_start {
            self.show(w);
        }
        w.handle().signal(MSG_INIT, 0);
    }

    fn layout(&mut self, w: Win, client: Rect) {
        let Some(ui) = &self.ui else { return };
        let mut f = Flow::new(client, w.dpi(), 14, 6);
        let full = f.remaining();
        let half = (full - f.gap) / 2;
        f.place(&ui.view_cal, half, f.line_h());
        f.place(&ui.view_timers, half, f.line_h());
        f.newline();
        f.place(&ui.time, full, f.s(40));
        f.newline();
        if self.tab == View::Timers {
            let t = &ui.t;
            let lh = f.line_h();
            f.place(&t.h_timer, full, f.s(20));
            f.newline();
            f.place(&t.left, full, f.s(36));
            f.newline();
            let bw = (full - f.gap * 3) / 4;
            f.place_edit(&t.input, bw);
            f.place(&t.start, bw, lh);
            f.place(&t.reset, bw, lh);
            f.place(&t.pomo, bw, lh);
            f.newline();
            f.space(6);
            f.place(&t.h_sw, full, f.s(20));
            f.newline();
            f.place(&t.sw, full, f.s(36));
            f.newline();
            let bw3 = (full - f.gap * 2) / 3;
            f.place(&t.sw_start, bw3, lh);
            f.place(&t.sw_lap, bw3, lh);
            f.place(&t.sw_reset, bw3, lh);
            f.newline();
            f.place(&t.laps, full, f.s(36));
            f.newline();
            f.place(&t.h_al, full, f.s(20));
            f.newline();
            let list_h = (client.h - f.y - lh - f.gap - f.s(14)).max(f.s(60));
            f.place(&t.alarms.ctl(), full, list_h);
            f.newline();
            let buttons = [&t.al_add, &t.al_toggle, &t.al_del].map(|b| (b, b.preferred_width() + f.s(18)));
            let aw = full - buttons.iter().map(|b| b.1 + f.gap).sum::<i32>();
            f.place_edit(&t.al_input, aw);
            for (b, bw) in buttons {
                f.place(b, bw, lh);
            }
            self.grid = Rect::default();
            return;
        }
        for d in &ui.dates {
            f.place(d, full, f.s(22));
            f.newline();
        }
        f.space(4);
        let bw = f.s(34);
        f.place(&ui.prev, bw, f.line_h());
        let today_w = ui.today.preferred_width() + f.s(24);
        let title_w = full - bw * 2 - today_w - f.gap * 3;
        f.place(&ui.title, title_w, f.line_h());
        f.place(&ui.next, bw, f.line_h());
        f.place(&ui.today, today_w, f.line_h());
        f.newline();
        let grid_h = f.s(7 * 38);
        self.grid = Rect::new(f.x, f.y, full, grid_h);
        f.y += grid_h + f.gap;
        for c in &ui.cals {
            let cw = c.preferred_width() + f.s(8);
            f.place(c, cw, f.s(24));
        }
        f.newline();
        f.place_auto(&ui.copy);
        f.newline();
        f.place(&ui.note, full, f.s(40));
    }

    fn on_command(&mut self, w: Win, id: u16, _code: u16) {
        // Enter means the box it was pressed in, or the button that has the focus.
        let id = if id == 1 {
            // SAFETY: plain query.
            let focus = Ctl(unsafe { GetFocus() }).id();
            match focus {
                ID_AL_INPUT => ID_AL_ADD,
                ID_T_INPUT => ID_T_START,
                f => f,
            }
        } else {
            id
        };
        match id {
            ID_PREV => self.step_month(-1),
            ID_NEXT => self.step_month(1),
            ID_TODAY => self.reset_view(),
            ID_COPY => {
                let text = format_date(self.primary(), self.selected);
                let done = lbf_win::clipboard::set_text(Some(w.hwnd), &text);
                self.show_copied(Some(done));
            }
            id if (ID_CAL_BASE..ID_CAL_BASE + 3).contains(&id) => {
                self.settings.primary = [Primary::Jalali, Primary::Gregorian, Primary::Islamic][(id - ID_CAL_BASE) as usize];
                self.save(&self.ui().note);
                // The same day in the other calendar.
                self.go_to(self.selected);
                self.update_tray(w);
            }
            2 => self.hide(w), // Escape
            ID_VIEW_CAL | ID_VIEW_TIMERS => {
                self.tab = if id == ID_VIEW_CAL { View::Calendar } else { View::Timers };
                self.apply_view(w);
                self.sync_tick(w);
            }
            ID_T_START | ID_T_POMO => {
                let text = self.ui().t.input.text();
                let typed = timers::parse_duration(&text);
                self.head(&self.ui().t.h_timer, "timer", false);
                if id == ID_T_POMO {
                    self.ui().t.input.set_text("25");
                    self.start_countdown(Duration::from_secs(25 * 60));
                } else if self.countdown.running() && (typed.is_none() || typed == Some(self.countdown.total)) {
                    self.countdown.pause(timers::ticks());
                } else if let Some(d) = typed {
                    self.settings.last_timer = text;
                    if d != self.countdown.total || self.countdown.remaining(timers::ticks()).is_zero() {
                        self.start_countdown(d);
                    } else {
                        self.countdown.start(timers::ticks());
                    }
                } else {
                    self.head(&self.ui().t.h_timer, "bad-timer", true);
                    return;
                }
                self.timers_changed(w);
                return;
            }
            ID_T_RESET => {
                self.countdown.reset();
                self.timers_changed(w);
                return;
            }
            ID_SW_START | ID_SW_LAP | ID_SW_RESET => {
                match id {
                    ID_SW_START => self.stopwatch.toggle(timers::ticks()),
                    ID_SW_LAP => self.stopwatch.lap(timers::ticks()),
                    _ => self.stopwatch.reset(),
                }
                self.update_timer_labels();
                self.sync_tick(w);
                return;
            }
            ID_AL_ADD => {
                let a = timers::parse_alarm(&self.ui().t.al_input.text());
                self.head(&self.ui().t.h_al, if a.is_some() { "alarms" } else { "bad-alarm" }, a.is_none());
                if let Some(a) = a {
                    self.settings.alarms.push(a);
                    self.settings.alarms.sort_by_key(|a| (a.hour, a.minute));
                    self.ui().t.al_input.set_text("");
                    self.alarms_changed(w);
                }
                return;
            }
            ID_AL_DEL | ID_AL_TOGGLE => {
                self.head(&self.ui().t.h_al, "alarms", false);
                let rows = self.ui().t.alarms.selected();
                // From the end, so that the numbers of the others stay right.
                for i in rows.iter().rev().map(|i| *i as usize).filter(|i| *i < self.settings.alarms.len()).collect::<Vec<_>>() {
                    if id == ID_AL_DEL {
                        self.settings.alarms.remove(i);
                    } else {
                        self.settings.alarms[i].enabled = !self.settings.alarms[i].enabled;
                    }
                }
                self.alarms_changed(w);
                if id == ID_AL_TOGGLE
                    && let [r] = rows[..]
                {
                    self.ui().t.alarms.select_only(r);
                }
                return;
            }
            _ => return,
        }
        self.update_labels();
        w.invalidate();
    }

    fn on_message(&mut self, w: Win, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                // SAFETY: standard paint cycle.
                unsafe {
                    let dc = BeginPaint(w.hwnd, &mut ps);
                    self.paint_grid(w, dc);
                    let _ = EndPaint(w.hwnd, &ps);
                }
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN => {
                let (x, y) = ((lparam.0 & 0xFFFF) as i16 as i32, ((lparam.0 >> 16) & 0xFFFF) as i16 as i32);
                if let Some(j) = self.cell_at(x, y) {
                    self.selected = j;
                    self.update_labels();
                    w.invalidate();
                }
                Some(LRESULT(0))
            }
            WM_MOUSEWHEEL if self.tab == View::Calendar => {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
                self.step_month(if delta > 0 { -1 } else { 1 });
                self.update_labels();
                w.invalidate();
                Some(LRESULT(0))
            }
            WM_TIMECHANGE | WM_POWERBROADCAST => {
                self.check_clock(w);
                self.check_countdown(w);
                None
            }
            _ => None,
        }
    }

    fn on_timer(&mut self, w: Win, id: usize) {
        match id {
            TIMER_SECOND => {
                self.update_labels();
                if self.copied_at.is_some_and(|t| t.elapsed() > Duration::from_millis(1500)) {
                    self.show_copied(None);
                }
                self.next_second(w);
            }
            TIMER_TICK => {
                self.check_countdown(w);
                self.update_timer_labels();
                if let Some(t) = &self.tray
                    && self.countdown.running()
                {
                    t.update(None, Some(&self.tip()));
                }
                self.sync_tick(w);
            }
            TIMER_EVENT => self.check_clock(w),
            _ => {}
        }
    }

    fn on_app(&mut self, w: Win, msg: u32, _wparam: WPARAM, lparam: LPARAM) {
        if msg == MSG_INIT {
            self.update_tray(w);
            self.check_clock(w);
            self.check_countdown(w);
            self.sync_tick(w);
        } else if msg == MSG_TRAY {
            match (lparam.0 & 0xFFFF) as u32 {
                // For one click Windows sends both the mouse message and NIN_SELECT or WM_CONTEXTMENU: only the latter count.
                0x0400 | 0x0401 => {
                    if w.is_visible() {
                        self.hide(w)
                    } else if self.hidden_at.take().is_none_or(|t| t.elapsed() > Duration::from_millis(400)) {
                        self.show(w)
                    }
                    // Otherwise this very click has just closed the flyout by taking the focus away.
                }
                0x007B => self.tray_menu(w),
                _ => {}
            }
        } else if msg == self.taskbar_created {
            self.tray = None;
            self.update_tray(w);
        }
    }

    fn on_forwarded_args(&mut self, w: Win, _args: Vec<String>) {
        self.show(w);
    }

    fn on_activate(&mut self, w: Win, active: bool) {
        if !active && w.is_visible() && !window::no_activate() {
            self.hidden_at = Some(Instant::now());
            self.hide(w);
        }
    }

    fn on_theme_changed(&mut self, w: Win) {
        self.update_tray(w);
    }

    fn on_close(&mut self, w: Win) -> bool {
        if self.exiting {
            self.tray = None;
            true
        } else {
            self.hide(w);
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holidays() {
        let red = |y, m, d| is_red(Calendar::Jalali, cal::jalali_to_jdn(Date::new(y, m, d)));
        // None of these is a Friday. The last day of 1403 (a leap year) is a holiday, too.
        assert!(red(1405, 1, 1) && red(1405, 1, 12) && red(1404, 3, 14) && red(1405, 11, 22) && red(1403, 12, 29) && red(1403, 12, 30));
        assert!(!red(1405, 10, 10) && !red(1405, 1, 5) && !red(1405, 12, 26));
        // 1 January 2027 is a Friday.
        assert!(red(1405, 10, 11) && !is_red(Calendar::Gregorian, cal::gregorian_to_jdn(Date::new(2027, 1, 1))));
    }

    /// First days of Solar Hijri years as they were or will be in Iran, with the lengths of the years in between.
    #[test]
    fn solar_hijri_years() {
        for (y, g) in [
            (1357, (1978, 21)),
            (1375, (1996, 20)),
            (1376, (1997, 21)),
            (1399, (2020, 20)),
            (1400, (2021, 21)),
            (1403, (2024, 20)),
            (1404, (2025, 21)),
            (1408, (2029, 20)),
            (1409, (2030, 21)),
        ] {
            assert_eq!(cal::from_jdn(Calendar::Gregorian, cal::jalali_to_jdn(Date::new(y, 1, 1))), Date::new(g.0, 3, g.1), "{y}");
        }
        // The usual four years, and five after 1370, 1403 and 1436.
        let leap: Vec<i64> = (1370..1445).filter(|y| cal::is_jalali_leap(*y)).collect();
        assert_eq!(leap, [1370, 1375, 1379, 1383, 1387, 1391, 1395, 1399, 1403, 1408, 1412, 1416, 1420, 1424, 1428, 1432, 1436, 1441]);
        assert_eq!([1403, 1404, 1407, 1408].map(|y| cal::month_len(Calendar::Jalali, y, 12)), [30, 29, 29, 30]);
    }

    #[test]
    fn months_stay_in_the_range_of_the_conversions() {
        for p in CALENDARS {
            for delta in [-1, 1] {
                let d = cal::from_jdn(p, cal::gregorian_to_jdn(Date::new(2027, 1, 1)));
                let (mut v, mut n) = ((d.year, d.month), 0);
                while let Some(next) = step(p, v, delta) {
                    let len = cal::month_len(p, next.0, next.1);
                    assert!((28..=31).contains(&len), "{p:?} {next:?} {len}");
                    v = next;
                    n += 1;
                }
                assert!((2_000..25_000).contains(&n), "{p:?} {n}");
            }
        }
        assert_eq!(step(Calendar::Jalali, (1405, 12), 1), Some((1406, 1)));
        assert_eq!(step(Calendar::Jalali, (1405, 1), -1), Some((1404, 12)));
    }

    #[test]
    fn shared_settings_of_other_tools_are_kept() {
        let dir = std::env::temp_dir().join(format!("lbf-clock-common-{}", std::process::id()));
        let file = dir.join("common.toml");
        cfg::save(&file, &CommonSettings { language: None, theme: lbf_core::ThemePref::Dark }).unwrap();
        change_common(&file, |c| c.language = Some("fa".into())).unwrap();
        assert_eq!(cfg::load::<CommonSettings>(&file), CommonSettings { language: Some("fa".into()), theme: lbf_core::ThemePref::Dark });
        std::fs::remove_dir_all(dir).unwrap();
    }
}
