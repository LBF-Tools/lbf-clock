// SPDX-License-Identifier: MIT
//! Tray icon (today's day number) + flyout with clock, three calendars and a month grid.

use crate::timers::{self, Alarm, Countdown, Stopwatch};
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
use std::time::Duration;
use windows::Win32::Foundation::{COLORREF, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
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
const TIMER_MINUTE: usize = 2;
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
    common: CommonSettings,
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
}

pub fn run(paths: AppPaths, common: CommonSettings, background: bool) {
    let settings: Settings = cfg::load(&paths.settings_file());
    let today = cal::today_jdn();
    let app = App {
        paths,
        common,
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
        countdown: Countdown::default(),
        stopwatch: Stopwatch::default(),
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

fn local_time() -> (u16, u16, u16) {
    // SAFETY: plain query.
    let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (st.wHour, st.wMinute, st.wSecond)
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
        let d = cal::from_jdn(self.primary(), self.today);
        self.view = (d.year, d.month);
        self.selected = self.today;
    }

    fn update_tray(&mut self, w: Win) {
        let p = self.primary();
        let d = cal::from_jdn(p, self.today);
        let size = w.s(32).max(16);
        let pal = lbf_ui::theme::palette();
        let new_icon = tray::text_icon(&num(d.day), size, pal.accent.0, 0x00FF_FFFF);
        let tip = format!(
            "{}\n{}",
            format_date(p, self.today),
            CALENDARS.iter().filter(|c| **c != p).map(|c| format_date(*c, self.today)).collect::<Vec<_>>().join("\n")
        );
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
        let (h, m, s) = local_time();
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
        for (i, c) in ui.cals.iter().enumerate() {
            c.set_checked(CALENDARS[i] == p);
        }
    }

    fn show(&mut self, w: Win) {
        self.today = cal::today_jdn();
        self.reset_view();
        let (cx, cy) = window::cursor_pos();
        let area = window::work_area_at(cx, cy);
        let (fw, fh) = (w.s(380), w.s(600));
        let x = if lbf_i18n::is_rtl() { area.x + w.s(12) } else { area.right() - fw - w.s(12) };
        w.set_bounds(Rect::new(x, area.bottom() - fh - w.s(12), fw, fh));
        self.update_labels();
        w.set_visible(true);
        w.activate();
        w.set_timer(TIMER_SECOND, 1000);
        self.update_timer_labels();
        self.sync_tick(w);
        w.invalidate();
    }

    fn hide(&self, w: Win) {
        w.kill_timer(TIMER_SECOND);
        w.set_visible(false);
    }

    fn step_month(&mut self, delta: i32) {
        let (mut y, mut m) = (self.view.0, self.view.1 as i32 + delta);
        while m < 1 {
            m += 12;
            y -= 1;
        }
        while m > 12 {
            m -= 12;
            y += 1;
        }
        self.view = (y, m as u32);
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

    fn is_red(&self, jdn: i64) -> bool {
        if cal::weekday(jdn) == 5 && self.primary() != Calendar::Gregorian {
            return true;
        }
        if self.primary() == Calendar::Jalali {
            let d = cal::jdn_to_jalali(jdn);
            return cal::IRAN_FIXED_HOLIDAYS.contains(&(d.month, d.day));
        }
        false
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
                } else if self.is_red(jdn) {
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

    fn update_timer_labels(&self) {
        let Some(ui) = &self.ui else { return };
        let t = &ui.t;
        t.left.set_text(&num(timers::fmt_hms(self.countdown.remaining(), false)));
        t.start.set_text(&tr(if self.countdown.running() { "pause" } else { "start" }));
        t.sw.set_text(&num(timers::fmt_hms(self.stopwatch.elapsed(), true)));
        t.sw_start.set_text(&tr(if self.stopwatch.running() { "stop" } else { "start" }));
        let laps: Vec<String> =
            self.stopwatch.laps.iter().enumerate().rev().take(3).map(|(i, d)| num(format!("{}: {}", i + 1, timers::fmt_hms(*d, true)))).collect();
        t.laps.set_text(&laps.join("   "));
    }

    /// Ticks only while a countdown or stopwatch runs (10/s visible, 1/s hidden).
    fn sync_tick(&self, w: Win) {
        if self.countdown.running() || self.stopwatch.running() {
            w.set_timer(TIMER_TICK, if w.is_visible() && self.tab == View::Timers { 100 } else { 1000 });
        } else {
            w.kill_timer(TIMER_TICK);
        }
    }

    fn ring(&self, title: &str, text: &str) {
        if let Some(t) = &self.tray {
            t.notify(title, text);
        }
        // SAFETY: plain system sound.
        unsafe {
            let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONASTERISK);
        }
    }

    fn check_alarms(&mut self) {
        let (h, m, _) = local_time();
        let today = cal::today_jdn();
        let mut rang = Vec::new();
        for a in &mut self.settings.alarms {
            if a.enabled && a.last != today && (a.hour as u16, a.minute as u16) == (h, m) {
                a.last = today;
                rang.push(if a.label.is_empty() { num(format!("{:02}:{:02}", a.hour, a.minute)) } else { a.label.clone() });
            }
        }
        if !rang.is_empty() {
            let _ = cfg::save(&self.paths.settings_file(), &self.settings);
            for r in rang {
                self.ring(&tr("alarm"), &r);
            }
        }
    }

    fn autostart_enabled() -> bool {
        lbf_win::registry::read_string(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE).is_some()
    }

    fn set_autostart(on: bool) {
        if let Ok(k) = RegKey::create(HKEY_CURRENT_USER, RUN_KEY) {
            if on {
                let exe = lbf_win::process::current_exe().display().to_string();
                let _ = k.set_string(RUN_VALUE, &format!("\"{exe}\" --background"));
            } else {
                let _ = k.delete_value(RUN_VALUE);
            }
        }
    }

    fn tray_menu(&mut self, w: Win) {
        let check = |b: bool, s: String| if b { format!("✓ {s}") } else { s };
        let l = self.common.language.clone().unwrap_or_default();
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
            Some(MENU_AUTOSTART) => Self::set_autostart(!Self::autostart_enabled()),
            Some(id @ (MENU_LANG_SYS | MENU_LANG_EN | MENU_LANG_FA)) => {
                self.common.language = match id {
                    MENU_LANG_EN => Some("en".into()),
                    MENU_LANG_FA => Some("fa".into()),
                    _ => None,
                };
                let _ = cfg::save(&self.paths.common_file, &self.common);
                dialogs::message(None, &tr("restart-to-apply"), &tr("app-title"), Icon::Info);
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
        let note = Ctl::label(w, ID_NOTE, &tr("holiday-note"));
        note.set_color(Some(TextColor::Muted));
        // Arrow glyphs point in reading direction (mirrored automatically in RTL).
        self.ui = Some(Ui {
            time,
            dates: [d1, d2, d3],
            prev: Ctl::button(w, ID_PREV, if lbf_i18n::is_rtl() { "›" } else { "‹" }),
            next: Ctl::button(w, ID_NEXT, if lbf_i18n::is_rtl() { "‹" } else { "›" }),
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
            let aw = full - bw3 / 2 * 3 - f.gap * 3;
            f.place_edit(&t.al_input, aw);
            f.place(&t.al_add, bw3 / 2, lh);
            f.place(&t.al_toggle, bw3 / 2, lh);
            f.place(&t.al_del, bw3 / 2, lh);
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
        match id {
            ID_PREV => self.step_month(-1),
            ID_NEXT => self.step_month(1),
            ID_TODAY => self.reset_view(),
            ID_COPY => {
                let text = format_date(self.primary(), self.selected);
                lbf_win::clipboard::set_text(Some(w.hwnd), &text);
                self.ui().copy.set_text(&tr("copied"));
            }
            id if (ID_CAL_BASE..ID_CAL_BASE + 3).contains(&id) => {
                self.settings.primary = [Primary::Jalali, Primary::Gregorian, Primary::Islamic][(id - ID_CAL_BASE) as usize];
                let _ = cfg::save(&self.paths.settings_file(), &self.settings);
                self.reset_view();
                self.update_tray(w);
            }
            2 => self.hide(w), // Escape
            ID_VIEW_CAL | ID_VIEW_TIMERS => {
                self.tab = if id == ID_VIEW_CAL { View::Calendar } else { View::Timers };
                self.apply_view(w);
                self.sync_tick(w);
            }
            ID_T_START | ID_T_POMO | 1 if self.tab == View::Timers || id != 1 => {
                if id == ID_T_POMO {
                    self.ui().t.input.set_text("25");
                    self.countdown.set(Duration::from_secs(25 * 60));
                    self.countdown.start();
                } else if self.countdown.running() {
                    self.countdown.pause();
                } else {
                    let text = self.ui().t.input.text();
                    if let Some(d) = timers::parse_duration(&text) {
                        if d != self.countdown.total || self.countdown.remaining().is_zero() {
                            self.countdown.set(d);
                        }
                        self.settings.last_timer = text;
                        let _ = cfg::save(&self.paths.settings_file(), &self.settings);
                        self.countdown.start();
                    }
                }
                self.update_timer_labels();
                self.sync_tick(w);
                return;
            }
            ID_T_RESET => {
                self.countdown.reset();
                self.update_timer_labels();
                self.sync_tick(w);
                return;
            }
            ID_SW_START | ID_SW_LAP | ID_SW_RESET => {
                match id {
                    ID_SW_START => self.stopwatch.toggle(),
                    ID_SW_LAP => self.stopwatch.lap(),
                    _ => self.stopwatch.reset(),
                }
                self.update_timer_labels();
                self.sync_tick(w);
                return;
            }
            ID_AL_ADD => {
                let text = self.ui().t.al_input.text();
                if let Some(a) = timers::parse_alarm(&text) {
                    self.settings.alarms.push(a);
                    self.settings.alarms.sort_by_key(|a| (a.hour, a.minute));
                    let _ = cfg::save(&self.paths.settings_file(), &self.settings);
                    self.ui().t.al_input.set_text("");
                    self.fill_alarms();
                }
                return;
            }
            ID_AL_DEL | ID_AL_TOGGLE => {
                if let Some(i) = self.ui().t.alarms.selected().first().map(|i| *i as usize).filter(|i| *i < self.settings.alarms.len()) {
                    if id == ID_AL_DEL {
                        self.settings.alarms.remove(i);
                    } else {
                        self.settings.alarms[i].enabled = !self.settings.alarms[i].enabled;
                    }
                    let _ = cfg::save(&self.paths.settings_file(), &self.settings);
                    self.fill_alarms();
                }
                return;
            }
            _ => return,
        }
        self.update_labels();
        w.invalidate();
    }

    fn on_message(&mut self, w: Win, msg: u32, _wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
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
            WM_MOUSEWHEEL => {
                let delta = ((_wparam.0 >> 16) & 0xFFFF) as i16;
                self.step_month(if delta > 0 { -1 } else { 1 });
                self.update_labels();
                w.invalidate();
                Some(LRESULT(0))
            }
            _ => None,
        }
    }

    fn on_timer(&mut self, w: Win, id: usize) {
        match id {
            TIMER_SECOND => self.update_labels(),
            TIMER_TICK => {
                if self.countdown.finished() {
                    self.ring(&tr("timer-done"), &num(timers::fmt_hms(self.countdown.total, false)));
                    self.update_tray(w);
                }
                self.update_timer_labels();
                if let Some(t) = &self.tray
                    && self.countdown.running()
                {
                    t.update(None, Some(&format!("⏱ {}", num(timers::fmt_hms(self.countdown.remaining(), false)))));
                }
                self.sync_tick(w);
            }
            TIMER_MINUTE => {
                self.check_alarms();
                let t = cal::today_jdn();
                if t != self.today {
                    self.today = t;
                    self.update_tray(w);
                    w.invalidate();
                }
            }
            _ => {}
        }
    }

    fn on_app(&mut self, w: Win, msg: u32, _wparam: WPARAM, lparam: LPARAM) {
        if msg == MSG_INIT {
            self.update_tray(w);
            w.set_timer(TIMER_MINUTE, 30_000);
        } else if msg == MSG_TRAY {
            match (lparam.0 & 0xFFFF) as u32 {
                0x0400 | 0x0401 | 0x0202 => {
                    if w.is_visible() {
                        self.hide(w)
                    } else {
                        self.show(w)
                    }
                }
                0x007B | 0x0205 => self.tray_menu(w),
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
        if !active && w.is_visible() {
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
