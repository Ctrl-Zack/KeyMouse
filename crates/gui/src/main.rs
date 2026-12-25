#![windows_subsystem = "windows"]

mod graph;
mod scroll;
mod worker;

use drivers::bk_mouse::{self as bk, Action, Link, Settings};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use graph::RateHistory;
use scroll::ScrollActivity;
use kmcore::monitor::{limit_mouse_updates, stop_raw_mouse_input, Monitor, Sample};
use std::{cell::RefCell, rc::Rc, sync::mpsc};
use worker::Update;

slint::include_modules!();

const KEY_ACTION: usize = bk::ACTIONS.len();
const OTHER_ACTION: usize = KEY_ACTION + 1;

fn keys() -> Vec<(String, u8)> {
    let mut keys: Vec<(String, u8)> = (b'A'..=b'Z').map(|c| ((c as char).into(), c - b'A' + 4)).collect();
    keys.extend((1..=9).map(|n| (n.to_string(), 29 + n)));
    keys.push(("0".into(), 39));
    keys.extend((1..=12).map(|n| (format!("F{n}"), 57 + n)));
    let named = [
        ("Enter", 40), ("Esc", 41), ("Backspace", 42), ("Tab", 43), ("Space", 44), ("-", 45), ("=", 46),
        ("[", 47), ("]", 48), ("\\", 49), (";", 51), ("'", 52), ("`", 53), (",", 54), (".", 55), ("/", 56),
        ("Caps Lock", 57), ("Print Screen", 70), ("Scroll Lock", 71), ("Pause", 72), ("Insert", 73),
        ("Home", 74), ("Page Up", 75), ("Delete", 76), ("End", 77), ("Page Down", 78),
        ("Right", 79), ("Left", 80), ("Down", 81), ("Up", 82),
    ];
    keys.extend(named.map(|(n, u)| (n.into(), u)));
    keys
}

fn names<T>(items: &[T], f: impl Fn(&T) -> String) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from_iter(items.iter().map(|i| f(i).into())))
}

fn index<T: PartialEq>(items: &[T], value: &T) -> i32 {
    items.iter().position(|i| i == value).map_or(-1, |i| i as i32)
}

fn pick<T: Copy>(items: &[T], i: i32, current: T) -> T {
    usize::try_from(i).ok().and_then(|i| items.get(i)).copied().unwrap_or(current)
}

fn row(slot: usize, a: Action, keys: &[(String, u8)]) -> ButtonRow {
    let [kind, mods, usage] = a.0;
    let key = keys.iter().position(|k| k.1 == usage);
    let action = match key {
        Some(_) if kind == 17 && mods < 16 => KEY_ACTION,
        _ if [mods, usage] == [0, 0] => {
            bk::ACTIONS.iter().position(|x| x.1 == kind).unwrap_or(OTHER_ACTION)
        }
        _ => OTHER_ACTION,
    };
    ButtonRow {
        name: bk::BUTTON_SLOTS[slot].0.into(),
        action: action as i32,
        ctrl: mods & 1 != 0,
        shift: mods & 2 != 0,
        alt: mods & 4 != 0,
        win: mods & 8 != 0,
        key: if action == KEY_ACTION { key.unwrap_or(0) as i32 } else { 0 },
    }
}

fn row_action(row: &ButtonRow, current: Action, keys: &[(String, u8)]) -> Action {
    let i = row.action as usize;
    if i == KEY_ACTION {
        let bit = |on, value| if on { value } else { 0u8 };
        let mods = bit(row.ctrl, 1) | bit(row.shift, 2) | bit(row.alt, 4) | bit(row.win, 8);
        Action::key(mods, keys.get(row.key as usize).map_or(4, |k| k.1))
    } else {
        bk::ACTIONS.get(i).map_or(current, |x| Action([x.1, 0, 0]))
    }
}

fn show(ui: &MainWindow, s: &Settings, keys: &[(String, u8)]) {
    let stages = s.dpi.stages.iter().map(|&v| Stage { dpi: v.into() });
    ui.set_stages(ModelRc::new(VecModel::from_iter(stages)));
    ui.set_active_stage(s.dpi.active as i32);
    ui.set_angle_snapping(s.dpi.angle_snapping);
    ui.set_ripple_control(s.dpi.ripple_control);
    ui.set_rate(index(&bk::RATES_HZ, &s.rate_hz));
    ui.set_debounce(index(&bk::DEBOUNCE_MS, &s.light.debounce_ms));
    ui.set_light_sleep(index(&bk::LIGHT_SLEEP_HALF_MIN, &s.light.light_sleep_half_min));
    ui.set_deep_sleep(index(&bk::DEEP_SLEEP_MIN, &s.light.deep_sleep_min));
    let rows = s.buttons.iter().enumerate().map(|(slot, &a)| row(slot, a, keys));
    ui.set_buttons(ModelRc::new(VecModel::from_iter(rows)));
    ui.set_dirty(false);
}

fn collect(ui: &MainWindow, stored: &Settings, keys: &[(String, u8)]) -> Settings {
    let mut s = stored.clone();
    s.dpi.stages = ui.get_stages().iter().map(|v| ((v.dpi + 25) / 50 * 50) as u16).collect();
    s.dpi.active = ui.get_active_stage() as usize;
    s.dpi.angle_snapping = ui.get_angle_snapping();
    s.dpi.ripple_control = ui.get_ripple_control();
    s.rate_hz = pick(&bk::RATES_HZ, ui.get_rate(), s.rate_hz);
    s.light.debounce_ms = pick(&bk::DEBOUNCE_MS, ui.get_debounce(), s.light.debounce_ms);
    s.light.light_sleep_half_min =
        pick(&bk::LIGHT_SLEEP_HALF_MIN, ui.get_light_sleep(), s.light.light_sleep_half_min);
    s.light.deep_sleep_min = pick(&bk::DEEP_SLEEP_MIN, ui.get_deep_sleep(), s.light.deep_sleep_min);
    for (a, row) in s.buttons.iter_mut().zip(ui.get_buttons().iter()) {
        *a = row_action(&row, *a, keys);
    }
    s
}

fn status(ui: &MainWindow, text: &str, failed: bool) {
    ui.set_status(text.into());
    ui.set_failed(failed);
}

thread_local! {
    static STORED: RefCell<Option<Settings>> = const { RefCell::new(None) };
    static HISTORY: RefCell<RateHistory> = RefCell::new(RateHistory::default());
    static SCROLL: RefCell<ScrollActivity> = RefCell::new(ScrollActivity::default());
    static SHOWN: RefCell<Option<(Sample, Option<u16>)>> = const { RefCell::new(None) };
}

fn stored() -> Option<Settings> {
    STORED.with_borrow(Clone::clone)
}

fn handle(ui: &MainWindow, update: Update, keys: &[(String, u8)]) {
    let accept = |s: Settings| {
        show(ui, &s, keys);
        STORED.set(Some(s));
    };
    match update {
        Update::Disconnected(why) => {
            ui.set_connected(false);
            ui.set_busy(false);
            ui.set_battery(-1);
            status(ui, &why, false);
        }
        Update::Loaded(link, s) => {
            accept(s);
            ui.set_link(match link { Link::Usb => "USB cable", Link::Receiver => "2.4G wireless" }.into());
            ui.set_connected(true);
            status(ui, "Settings loaded from the mouse.", false);
        }
        Update::Applied(s) => {
            accept(s);
            ui.set_busy(false);
            status(ui, "Saved to the mouse.", false);
        }
        Update::ApplyFailed(why, now) => {
            ui.set_busy(false);
            if let Some(s) = now {
                let edits_remain = collect(ui, &s, keys) != s;
                STORED.set(Some(s));
                ui.set_dirty(edits_remain);
            }
            status(ui, &format!("Not everything was saved: {why}"), true);
        }
        Update::Battery { percent, charging } => {
            ui.set_battery(percent.into());
            ui.set_charging(charging);
        }
        Update::DpiStage(n) => {
            STORED.with_borrow_mut(|s| {
                if let Some(s) = s.as_mut().filter(|s| n < s.dpi.stages.len()) {
                    if ui.get_active_stage() as usize == s.dpi.active {
                        ui.set_active_stage(n as i32);
                    }
                    s.dpi.active = n;
                }
            });
        }
    }
}

fn show_sample(ui: &MainWindow, sample: Sample) {
    let dpi = stored().and_then(|s| s.dpi.stages.get(s.dpi.active).copied());
    let unchanged = SHOWN.replace(Some((sample, dpi))) == Some((sample, dpi));
    let scrolled = SCROLL.with_borrow_mut(|scroll| {
        let changed = scroll.update(sample.scroll_up, sample.scroll_down);
        if changed {
            show_scroll(ui, scroll);
        }
        changed
    });
    if unchanged && !scrolled && HISTORY.with_borrow(RateHistory::is_empty) {
        return;
    }
    HISTORY.with_borrow_mut(|history| {
        history.push(sample.rate_hz);
        let rates = history.rates().map(|r| r.unwrap_or(-1.0));
        ui.set_rates(ModelRc::new(VecModel::from_iter(rates)));
        ui.set_rate_line(history.line(ui.get_graph_width(), ui.get_graph_height()).into());
        ui.set_rate_now(whole(sample.rate_hz));
        ui.set_rate_average(whole(history.average()));
    });
    let centimeters = dpi.map(|dpi| sample.counts_per_second / f32::from(dpi) * 2.54);
    ui.set_speed(whole(centimeters));
    ui.set_active_dpi(dpi.map_or("–".into(), |dpi| dpi.to_string().into()));
    let pressed = (0..5).map(|button| sample.buttons & (1 << button) != 0);
    ui.set_pressed(ModelRc::new(VecModel::from_iter(pressed)));
}

fn show_scroll(ui: &MainWindow, scroll: &ScrollActivity) {
    ui.set_scroll_up_count(scroll.up.count());
    ui.set_scroll_up_lit(scroll.up.is_lit());
    ui.set_scroll_down_count(scroll.down.count());
    ui.set_scroll_down_lit(scroll.down.is_lit());
}

fn whole(value: Option<f32>) -> SharedString {
    value.map_or("–".into(), |v| format!("{v:.0}").into())
}

fn main() -> Result<(), slint::PlatformError> {
    std::env::set_var("SLINT_BACKEND", "winit-software");
    let ui = MainWindow::new()?;
    let keys = Rc::new(keys());

    ui.set_rate_names(names(&bk::RATES_HZ, |v| format!("{v} Hz")));
    ui.set_debounce_names(names(&bk::DEBOUNCE_MS, |v| format!("{v} ms")));
    ui.set_light_sleep_names(names(&bk::LIGHT_SLEEP_HALF_MIN, |&v| match v {
        1 => "30 seconds".into(),
        2 => "1 minute".into(),
        v => format!("{} minutes", v / 2),
    }));
    ui.set_deep_sleep_names(names(&bk::DEEP_SLEEP_MIN, |&v| {
        if v == 1 { "1 minute".into() } else { format!("{v} minutes") }
    }));
    let mut actions: Vec<&str> = bk::ACTIONS.iter().map(|a| a.0).collect();
    actions.extend(["Keyboard key", "Other (keep as is)"]);
    ui.set_action_names(names(&actions, |a| a.to_string()));
    ui.set_key_names(names(&keys, |k| k.0.clone()));
    ui.set_key_action(KEY_ACTION as i32);
    status(&ui, "Looking for the mouse...", false);

    let (requests, inbox) = mpsc::channel();
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        worker::run(inbox, |update| {
            let _ = weak.upgrade_in_event_loop(move |ui| handle(&ui, update, &self::keys()));
        })
    });

    let on_edit = {
        let (weak, keys) = (ui.as_weak(), keys.clone());
        move || {
            if let (Some(ui), Some(s)) = (weak.upgrade(), stored()) {
                let wanted = collect(&ui, &s, &keys);
                ui.set_dirty(wanted != s);
                if wanted.buttons.contains(&Action::LEFT_CLICK) {
                    status(&ui, if wanted != s { "Unsaved changes." } else { "" }, false);
                } else {
                    status(&ui, "Keep one button as Left click, or you could not click anything.", true);
                }
            }
        }
    };
    ui.on_edited(on_edit.clone());
    for add in [true, false] {
        let (weak, on_edit) = (ui.as_weak(), on_edit.clone());
        let change = move || {
            let Some(ui) = weak.upgrade() else { return };
            let mut stages: Vec<Stage> = ui.get_stages().iter().collect();
            if add {
                stages.extend(stages.last().cloned());
            } else {
                stages.pop();
            }
            ui.set_active_stage(ui.get_active_stage().min(stages.len() as i32 - 1));
            ui.set_stages(ModelRc::new(VecModel::from(stages)));
            on_edit();
        };
        if add { ui.on_add_stage(change) } else { ui.on_remove_stage(change) }
    }
    {
        let (weak, keys) = (ui.as_weak(), keys.clone());
        ui.on_revert(move || {
            if let (Some(ui), Some(s)) = (weak.upgrade(), stored()) {
                show(&ui, &s, &keys);
                status(&ui, "Changes discarded.", false);
            }
        });
    }
    {
        let weak = ui.as_weak();
        ui.on_apply(move || {
            if let (Some(ui), Some(s)) = (weak.upgrade(), stored()) {
                ui.set_busy(true);
                status(&ui, "Saving to the mouse...", false);
                let _ = requests.send(collect(&ui, &s, &keys));
            }
        });
    }
    {
        let weak = ui.as_weak();
        let running = RefCell::new(None);
        ui.on_monitor(move |on| {
            let Some(ui) = weak.upgrade() else { return };
            running.replace(None);
            limit_mouse_updates(!on);
            if on {
                SCROLL.set(ScrollActivity::default());
                show_scroll(&ui, &ScrollActivity::default());
                let weak = ui.as_weak();
                let monitor = Monitor::start(&bk::F5V2_USB_IDS, move |sample| {
                    let _ = weak.upgrade_in_event_loop(move |ui| show_sample(&ui, sample));
                });
                ui.set_monitor_failed(monitor.is_err());
                running.replace(monitor.ok());
            }
        });
    }
    let _ = slint::invoke_from_event_loop(|| {
        stop_raw_mouse_input();
        limit_mouse_updates(true);
    });
    ui.run()
}
