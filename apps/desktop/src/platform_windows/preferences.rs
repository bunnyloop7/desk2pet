use super::*;
use crate::settings::{native, SettingsForm};
use windows_sys::Win32::Graphics::Gdi::{CreateFontIndirectW, COLOR_BTNFACE, HFONT};
use windows_sys::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, GetDpiForWindow, SystemParametersInfoForDpi,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetDlgItem, IsDialogMessageW, IsWindow, SendMessageW, SetWindowTextW, CBN_SELCHANGE,
    CBS_DROPDOWNLIST, CB_ADDSTRING, CB_GETCURSEL, CB_RESETCONTENT, CB_SETCURSEL, CW_USEDEFAULT,
    IDC_ARROW, NONCLIENTMETRICSW, SPI_GETNONCLIENTMETRICS, SWP_NOMOVE, SWP_NOZORDER, SW_SHOW,
    WM_COMMAND, WM_DPICHANGED, WM_SETFONT, WS_CAPTION, WS_CHILD, WS_SYSMENU, WS_TABSTOP,
    WS_VISIBLE, WS_VSCROLL,
};

const FIRST_CHOICE: usize = 100;
const STYLE: u32 = WS_CAPTION | WS_SYSMENU;

unsafe extern "system" fn proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_COMMAND if w >> 16 == CBN_SELCHANGE as usize => {
            let id = w & 0xffff;
            if let Some(row) = id.checked_sub(FIRST_CHOICE) {
                let combo = GetDlgItem(window, id as i32);
                if !combo.is_null() && combo == l as HWND {
                    let index = SendMessageW(combo, CB_GETCURSEL, 0, 0);
                    if let Some(action) = native::choice(row, index as usize) {
                        push(PlatformEvent::MenuAction(action));
                    }
                }
            }
        }
        WM_COMMAND if w == 14 => {
            if let Some(action) = native::guide_action() {
                push(PlatformEvent::MenuAction(action));
            }
        }
        WM_COMMAND if w == 2 => {
            DestroyWindow(window);
        }
        WM_DPICHANGED => {
            let frame = &*(l as *const RECT);
            SetWindowPos(
                window,
                null_mut(),
                frame.left,
                frame.top,
                frame.right - frame.left,
                frame.bottom - frame.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        _ => return DefWindowProcW(window, message, w, l),
    }
    0
}

pub(super) unsafe fn system_font(dpi: u32) -> HFONT {
    let mut metrics: NONCLIENTMETRICSW = zeroed();
    metrics.cbSize = size_of::<NONCLIENTMETRICSW>() as u32;
    if SystemParametersInfoForDpi(
        SPI_GETNONCLIENTMETRICS,
        metrics.cbSize,
        (&mut metrics as *mut NONCLIENTMETRICSW).cast(),
        0,
        dpi,
    ) != 0
    {
        CreateFontIndirectW(&metrics.lfMessageFont)
    } else {
        null_mut()
    }
}

unsafe fn create() -> HWND {
    let name = wide("Desk2petSettings");
    let class = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(proc),
        hInstance: GetModuleHandleW(null()),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        hbrBackground: (COLOR_BTNFACE + 1) as _,
        lpszClassName: name.as_ptr(),
        ..zeroed()
    };
    RegisterClassExW(&class);
    CreateWindowExW(
        0,
        name.as_ptr(),
        null(),
        STYLE,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        480,
        490,
        null_mut(),
        null_mut(),
        class.hInstance,
        null(),
    )
}

#[derive(Default)]
pub(super) struct Preferences {
    pub requested: bool,
    window: HWND,
    dpi: u32,
    font: HFONT,
}

impl Preferences {
    pub fn active(&self) -> bool {
        self.requested || !self.window.is_null()
    }

    pub unsafe fn route(&self, message: &MSG) -> bool {
        !self.window.is_null()
            && IsWindow(self.window) != 0
            && IsDialogMessageW(self.window, message) != 0
    }

    pub fn collect_closed(&mut self) {
        if self.window.is_null() {
            return;
        }
        unsafe {
            if IsWindow(self.window) == 0 {
                self.window = null_mut();
                self.dpi = 0;
                native::install(None);
                self.clear_font();
            } else if GetDpiForWindow(self.window) != self.dpi {
                native::with_form(|form| self.render(form));
            }
        }
    }

    unsafe fn clear_font(&mut self) {
        if !self.font.is_null() {
            DeleteObject(self.font);
            self.font = null_mut();
        }
    }

    unsafe fn render(&mut self, form: &SettingsForm) {
        let window = self.window;
        let dpi = GetDpiForWindow(window);
        let px = |value: i32| (value * dpi as i32 + 48) / 96;
        let previous = self.font;
        if dpi != self.dpi {
            self.dpi = dpi;
            self.font = system_font(dpi);
            let mut bounds = RECT {
                left: 0,
                top: 0,
                right: px(480),
                bottom: px(490),
            };
            AdjustWindowRectExForDpi(&mut bounds, STYLE, 0, 0, dpi);
            SetWindowPos(
                window,
                null_mut(),
                0,
                0,
                bounds.right - bounds.left,
                bounds.bottom - bounds.top,
                SWP_NOZORDER | SWP_NOMOVE | SWP_NOACTIVATE,
            );
        }
        SetWindowTextW(window, wide(&form.title).as_ptr());
        let control = |id: usize, kind: &str, style: u32, [x, y, w, h]: [i32; 4]| {
            let mut child = GetDlgItem(window, id as i32);
            if child.is_null() {
                child = CreateWindowExW(
                    0,
                    wide(kind).as_ptr(),
                    null(),
                    WS_CHILD | WS_VISIBLE | style,
                    0,
                    0,
                    0,
                    0,
                    window,
                    id as HMENU,
                    GetModuleHandleW(null()),
                    null(),
                );
            }
            SendMessageW(child, WM_SETFONT, self.font as usize, 1);
            SetWindowPos(
                child,
                null_mut(),
                px(x),
                px(y),
                px(w),
                px(h),
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            child
        };
        let label = |id, frame, text: &str| {
            let child = control(id, "STATIC", 0, frame);
            SetWindowTextW(child, wide(text).as_ptr());
        };
        label(10, [24, 20, 270, 22], &form.hint);
        let button = control(14, "BUTTON", WS_TABSTOP, [294, 12, 162, 30]);
        SetWindowTextW(button, wide(form.guide_label).as_ptr());
        for (i, row) in form.rows.iter().enumerate() {
            let y = 54 + 38 * i as i32;
            label(20 + i, [24, y + 3, 174, 23], &row.label);
            let combo = control(
                FIRST_CHOICE + i,
                "COMBOBOX",
                WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
                [204, y, 252, 220],
            );
            SendMessageW(combo, CB_RESETCONTENT, 0, 0);
            for item in &row.choices {
                SendMessageW(combo, CB_ADDSTRING, 0, wide(&item.label).as_ptr() as LPARAM);
            }
            SendMessageW(combo, CB_SETCURSEL, row.selected, 0);
            EnableWindow(combo, i32::from(row.choices.len() > 1));
        }
        label(11, [24, 407, 432, 30], &form.shortcuts);
        label(12, [24, 438, 432, 46], &form.notice);
        if !previous.is_null() && previous != self.font {
            DeleteObject(previous);
        }
    }

    pub fn sync(&mut self, form: SettingsForm) -> bool {
        let requested = std::mem::take(&mut self.requested);
        unsafe {
            if self.window.is_null() {
                self.window = create();
                if self.window.is_null() {
                    return false;
                }
            }
            self.render(&form);
            native::install(Some(form));
            if requested {
                ShowWindow(self.window, SW_SHOW);
                SetForegroundWindow(self.window);
                SetFocus(GetDlgItem(self.window, FIRST_CHOICE as i32));
            }
            requested && IsWindowVisible(self.window) != 0
        }
    }
}

impl Drop for Preferences {
    fn drop(&mut self) {
        unsafe {
            if !self.window.is_null() && IsWindow(self.window) != 0 {
                DestroyWindow(self.window);
            }
            native::install(None);
            self.clear_font();
        }
    }
}
