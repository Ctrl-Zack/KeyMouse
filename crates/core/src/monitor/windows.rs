use super::{Meter, Sample};
use crate::{Error, Result};
use std::{
    cell::Cell,
    ffi::c_void,
    mem::size_of,
    ptr::{null, null_mut},
    sync::mpsc,
    thread::JoinHandle,
    time::{Duration, Instant},
};
use windows_sys::{
    w,
    Win32::{
        Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM},
        System::Threading::GetCurrentThreadId,
        UI::{
            Input::{
                GetRawInputData, GetRawInputDeviceInfoW, RegisterRawInputDevices, HRAWINPUT,
                MOUSE_MOVE_ABSOLUTE, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RIDEV_INPUTSINK,
                RIDEV_REMOVE, RIDI_DEVICENAME, RID_INPUT, RIM_TYPEMOUSE,
            },
            WindowsAndMessaging::{
                CallNextHookEx, CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW,
                PostMessageW, SetTimer, SetWindowsHookExW, UnhookWindowsHookEx, HC_ACTION, HHOOK, HWND_MESSAGE, MSG, PM_REMOVE,
                WH_GETMESSAGE, WM_APP, WM_INPUT, WM_MOUSEMOVE,
                WM_NCMOUSEMOVE,
            },
        },
    },
};

const STOP: u32 = WM_APP + 1;
const GENERIC_DESKTOP: u16 = 1;
const MOUSE: u16 = 2;
const TIMER_MS: u32 = 10;
const SHORTEST_UPDATE_GAP: Duration = Duration::from_millis(8);

thread_local! {
    static LIMIT_HOOK: Cell<HHOOK> = const { Cell::new(null_mut()) };
    static LAST_UPDATE: Cell<Option<Instant>> = const { Cell::new(None) };
}

pub struct Monitor {
    window: usize,
    thread: Option<JoinHandle<()>>,
}

impl Monitor {
    pub fn start(
        usb_ids: &'static [(u16, u16)],
        on_sample: impl Fn(Sample) + Send + 'static,
    ) -> Result<Self> {
        let (ready, started) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            let window = open_window();
            let _ = ready.send(window.map(|w| w as usize));
            if let Some(window) = window {
                listen(window, usb_ids, on_sample);
                close_window(window);
            }
        });
        let window = started
            .recv()
            .ok()
            .flatten()
            .ok_or_else(|| Error::Io("Windows refused raw mouse input".into()))?;
        Ok(Monitor { window, thread: Some(thread) })
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        unsafe { PostMessageW(self.window as HWND, STOP, 0, 0) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn register(flags: u32, target: HWND) -> bool {
    let device =
        RAWINPUTDEVICE { usUsagePage: GENERIC_DESKTOP, usUsage: MOUSE, dwFlags: flags, hwndTarget: target };
    unsafe { RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32) != 0 }
}

fn open_window() -> Option<HWND> {
    let window = unsafe {
        CreateWindowExW(
            0, w!("STATIC"), null(), 0, 0, 0, 0, 0, HWND_MESSAGE, null_mut(), null_mut(), null(),
        )
    };
    if window.is_null() {
        return None;
    }
    if !register(RIDEV_INPUTSINK, window) {
        unsafe { DestroyWindow(window) };
        return None;
    }
    unsafe { SetTimer(window, 1, TIMER_MS, None) };
    Some(window)
}

pub fn stop_raw_mouse_input() {
    register(RIDEV_REMOVE, null_mut());
}

pub fn limit_mouse_updates(limited: bool) {
    let hook = LIMIT_HOOK.get();
    if limited && hook.is_null() {
        LIMIT_HOOK.set(unsafe {
            SetWindowsHookExW(WH_GETMESSAGE, Some(pace_mouse_moves), null_mut(), GetCurrentThreadId())
        });
    } else if !limited && !hook.is_null() {
        unsafe { UnhookWindowsHookEx(hook) };
        LIMIT_HOOK.set(null_mut());
    }
}

unsafe extern "system" fn pace_mouse_moves(code: i32, removal: WPARAM, message: LPARAM) -> LRESULT {
    let removed = code == HC_ACTION as i32 && removal == PM_REMOVE as usize;
    let is_move = || {
        let kind = unsafe { (*(message as *const MSG)).message };
        matches!(kind, WM_MOUSEMOVE | WM_NCMOUSEMOVE)
    };
    if removed && is_move() {
        if let Some(last) = LAST_UPDATE.get() {
            std::thread::sleep(SHORTEST_UPDATE_GAP.saturating_sub(last.elapsed()));
        }
        LAST_UPDATE.set(Some(Instant::now()));
    }
    unsafe { CallNextHookEx(null_mut(), code, removal, message) }
}

fn close_window(window: HWND) {
    stop_raw_mouse_input();
    unsafe { DestroyWindow(window) };
}

fn listen(window: HWND, usb_ids: &[(u16, u16)], on_sample: impl Fn(Sample)) {
    let clock = Instant::now();
    let mut meter = Meter::default();
    let mut known_devices: Vec<(HANDLE, bool)> = Vec::new();
    let mut message = MSG::default();
    while unsafe { GetMessageW(&mut message, window, 0, 0) } > 0 {
        match message.message {
            STOP => return,
            WM_INPUT => {
                if let Some(input) = read_input(message.lParam as HRAWINPUT) {
                    let device = input.header.hDevice;
                    let wanted = known_devices.iter().find(|d| d.0 == device).map(|d| d.1);
                    let wanted = wanted.unwrap_or_else(|| {
                        let wanted = matches_usb_id(device, usb_ids);
                        known_devices.push((device, wanted));
                        wanted
                    });
                    if wanted {
                        record(&mut meter, clock, &input);
                    }
                }
            }
            _ => {}
        }
        if let Some(sample) = meter.sample(clock.elapsed()) {
            on_sample(sample);
        }
        unsafe { DispatchMessageW(&message) };
    }
}

fn record(meter: &mut Meter, clock: Instant, input: &RAWINPUT) {
    let mouse = unsafe { input.data.mouse };
    let buttons = unsafe { mouse.Anonymous.Anonymous };
    let relative = mouse.usFlags & MOUSE_MOVE_ABSOLUTE == 0;
    let (dx, dy) = if relative { (mouse.lLastX, mouse.lLastY) } else { (0, 0) };
    meter.report(clock.elapsed(), dx, dy, buttons.usButtonFlags, buttons.usButtonData as i16);
}

fn read_input(handle: HRAWINPUT) -> Option<RAWINPUT> {
    let mut input = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    let copied = unsafe {
        GetRawInputData(
            handle,
            RID_INPUT,
            (&raw mut input).cast::<c_void>(),
            &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    (copied != u32::MAX && input.header.dwType == RIM_TYPEMOUSE).then_some(input)
}

fn matches_usb_id(device: HANDLE, usb_ids: &[(u16, u16)]) -> bool {
    let mut name = [0u16; 512];
    let mut length = name.len() as u32;
    let copied = unsafe {
        GetRawInputDeviceInfoW(device, RIDI_DEVICENAME, name.as_mut_ptr().cast(), &mut length)
    };
    if copied == u32::MAX {
        return false;
    }
    let name = String::from_utf16_lossy(&name).to_uppercase();
    usb_ids.iter().any(|(vid, pid)| name.contains(&format!("VID_{vid:04X}&PID_{pid:04X}")))
}
