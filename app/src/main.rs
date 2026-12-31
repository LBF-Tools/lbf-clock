// SPDX-License-Identifier: MIT
//! LBF Clock — tray clock and calendar with Solar Hijri, Gregorian and Hijri dates.
#![windows_subsystem = "windows"]

mod gui;
mod timers;

use lbf_core::{AppPaths, CommonSettings, ToolInfo, settings as cfg, single_instance};

pub const TOOL: ToolInfo = ToolInfo { id: "clock", name: "LBF Clock", version: env!("CARGO_PKG_VERSION") };
pub const WINDOW_CLASS: &str = "LBF.Clock.Flyout";
const FTL: &[(&str, &str)] = &[("en", include_str!("../i18n/en/lbfclock.ftl")), ("fa", include_str!("../i18n/fa/lbfclock.ftl"))];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let paths = AppPaths::new(TOOL.id);
    let mut common: CommonSettings = cfg::load(&paths.common_file);
    if let Ok(l) = std::env::var("LBF_LANG") {
        common.language = Some(l);
    }
    match std::env::var("LBF_THEME").as_deref() {
        Ok("dark") => common.theme = lbf_core::ThemePref::Dark,
        Ok("light") => common.theme = lbf_core::ThemePref::Light,
        _ => {}
    }
    lbf_i18n::init(FTL, common.language.as_deref());
    lbf_core::crash::install(TOOL, &paths);
    let instance = single_instance::SingleInstance::acquire(TOOL.id);
    let background = args.iter().any(|a| a == "--background");
    if !instance.is_primary() {
        // Started with Windows while it already runs: nothing to show.
        if !background {
            single_instance::forward_to_primary(WINDOW_CLASS, &["--show".to_string()]);
        }
        return;
    }
    let _com = lbf_win::com::ComGuard::sta();
    lbf_ui::init(common.theme);
    gui::run(paths, background);
}
