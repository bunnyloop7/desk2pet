use super::*;
use crate::settings::{native, SettingsForm};
use crate::store::{MAX_SLIDER_SIZE, MIN_SLIDER_SIZE};
use windows_sys::Win32::Graphics::Gdi::{CreateBitmap, CreateFontIndirectW, COLOR_BTNFACE, HFONT};
use windows_sys::Win32::UI::Controls::{
    InitCommonControlsEx, ICC_BAR_CLASSES, INITCOMMONCONTROLSEX, TBM_SETLINESIZE, TBM_SETPAGESIZE,
    TBM_SETPOS, TBM_SETRANGEMAX, TBM_SETRANGEMIN, TBS_NOTICKS,
};
use windows_sys::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, GetDpiForWindow, SystemParametersInfoForDpi,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyIcon, GetDlgItem, IsDialogMessageW, IsWindow, SendMessageW,
    SetWindowTextW, BM_SETCHECK, BM_SETIMAGE, BS_ICON, BS_PUSHLIKE, BS_RADIOBUTTON, CBN_SELCHANGE,
    CBS_DROPDOWNLIST, CB_ADDSTRING, CB_GETCURSEL, CB_RESETCONTENT, CB_SETCURSEL, CW_USEDEFAULT,
    HICON, ICONINFO, IDC_ARROW, IMAGE_ICON, NONCLIENTMETRICSW, SPI_GETNONCLIENTMETRICS, SWP_NOMOVE,
    SWP_NOZORDER, SW_SHOW, WM_COMMAND, WM_DPICHANGED, WM_HSCROLL, WM_MOUSEWHEEL, WM_SETFONT,
    WM_USER, WS_CAPTION, WS_CHILD, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

const GALLERY: i32 = 104;
const BASE_HEIGHT: i32 = 626;
const SIZE_SLIDER: usize = 15;
const SIZE_READOUT: usize = 16;
const TBM_GETPOS: u32 = WM_USER;
const FIRST_PET: usize = 50;
const FIRST_CHOICE: usize = 100;
const STYLE: u32 = WS_CAPTION | WS_SYSMENU;

unsafe fn preview_size(window: HWND, slider: HWND) {
    let px = SendMessageW(slider, TBM_GETPOS, 0, 0) as u32;
    let field = GetDlgItem(window, SIZE_READOUT as i32);
    SetWindowTextW(field, wide(&format!("{px} px")).as_ptr());
    push(PlatformEvent::SizePreview(px));
}

unsafe extern "system" fn proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_HSCROLL if l != 0 && l as HWND == GetDlgItem(window, SIZE_SLIDER as i32) => {
            preview_size(window, l as HWND);
        }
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
        WM_COMMAND if (FIRST_PET..FIRST_CHOICE).contains(&w) => {
            if let Some(action) = native::portrait_action(w - FIRST_PET) {
                push(PlatformEvent::MenuAction(action));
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
    if InitCommonControlsEx(&INITCOMMONCONTROLSEX {
        dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
        dwICC: ICC_BAR_CLASSES,
    }) == 0
    {
        return null_mut();
    }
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
        BASE_HEIGHT + GALLERY,
        null_mut(),
        null_mut(),
        class.hInstance,
        null(),
    )
}

struct Portrait(HICON);

impl Portrait {
    unsafe fn new(look: pet_render::PetLook, side: u32) -> Option<Self> {
        let surface = Surface::new(side)?;
        let pixels = rasterize_frame(&native::portrait(look), side, side);
        let bytes = convert_pixels(pixels.data, true);
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), surface.bits, bytes.len());
        SelectObject(surface.context, surface.previous);
        let opaque = vec![0u16; (side.div_ceil(16) * side) as usize];
        let mask = CreateBitmap(side as i32, side as i32, 1, 1, opaque.as_ptr().cast());
        if mask.is_null() {
            return None;
        }
        let icon = CreateIconIndirect(&ICONINFO {
            fIcon: 1,
            hbmMask: mask,
            hbmColor: surface.bitmap,
            ..Default::default()
        });
        DeleteObject(mask);
        (!icon.is_null()).then(|| Self(icon))
    }
}

impl Drop for Portrait {
    fn drop(&mut self) {
        unsafe {
            DestroyIcon(self.0);
        }
    }
}

#[derive(Default)]
pub(super) struct Preferences {
    pub requested: bool,
    window: HWND,
    dpi: u32,
    font: HFONT,
    portraits: Vec<Option<Portrait>>,
    wheel_delta: i32,
}

impl Preferences {
    pub fn set_size_slider(&self, px: u32) -> bool {
        unsafe {
            let slider = GetDlgItem(self.window, SIZE_SLIDER as i32);
            if slider.is_null() {
                return false;
            }
            SendMessageW(slider, TBM_SETPOS, 1, px as LPARAM);
            SendMessageW(self.window, WM_HSCROLL, 0, slider as LPARAM);
            true
        }
    }

    pub fn activate_pet_button(&self, index: usize) -> bool {
        use windows_sys::Win32::UI::WindowsAndMessaging::{BM_CLICK, BM_GETIMAGE};
        unsafe {
            let button = GetDlgItem(self.window, (FIRST_PET + index) as i32);
            if button.is_null() || SendMessageW(button, BM_GETIMAGE, IMAGE_ICON as usize, 0) == 0 {
                return false;
            }
            SendMessageW(button, BM_CLICK, 0, 0);
        }
        true
    }

    pub fn active(&self) -> bool {
        self.requested || !self.window.is_null()
    }

    pub unsafe fn route(&mut self, message: &MSG) -> bool {
        if self.window.is_null() || IsWindow(self.window) == 0 {
            return false;
        }
        if message.message == WM_MOUSEWHEEL {
            let slider = GetDlgItem(self.window, SIZE_SLIDER as i32);
            let mut rect: RECT = zeroed();
            if !slider.is_null()
                && GetWindowRect(slider, &mut rect) != 0
                && (rect.left..rect.right).contains(&message.pt.x)
                && (rect.top..rect.bottom).contains(&message.pt.y)
            {
                self.wheel_delta += (message.wParam >> 16) as i16 as i32;
                let step = self.wheel_delta / 30;
                self.wheel_delta %= 30;
                if step != 0 {
                    let value = SendMessageW(slider, TBM_GETPOS, 0, 0);
                    SendMessageW(slider, TBM_SETPOS, 1, value + step as isize);
                    preview_size(self.window, slider);
                }
                return true;
            }
        }
        IsDialogMessageW(self.window, message) != 0
    }

    pub fn collect_closed(&mut self) {
        if self.window.is_null() {
            return;
        }
        unsafe {
            if IsWindow(self.window) == 0 {
                self.window = null_mut();
                self.dpi = 0;
                self.portraits.clear();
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
                bottom: px(BASE_HEIGHT + GALLERY),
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
        let mut icons = Vec::new();
        for (i, (look, item)) in native::portraits(form).enumerate() {
            let icon = Portrait::new(look, px(38) as u32);
            let col = (i % 9) as i32;
            let row = (i / 9) as i32;
            let x = 24 + 47 * col + 6 * (col / 3);
            let y = 85 + 49 * row;
            let button = control(
                FIRST_PET + i,
                "BUTTON",
                (BS_ICON | BS_RADIOBUTTON | BS_PUSHLIKE) as u32,
                [x, y, 44, 44],
            );
            SetWindowTextW(button, wide(&item.label).as_ptr());
            SendMessageW(
                button,
                BM_SETIMAGE,
                IMAGE_ICON as usize,
                icon.as_ref().map_or(0, |p| p.0 as LPARAM),
            );
            SendMessageW(button, BM_SETCHECK, usize::from(item.checked), 0);
            ShowWindow(button, if icon.is_some() { SW_SHOW } else { SW_HIDE });
            icons.push(icon);
        }
        self.portraits = icons;
        for (i, row) in form.rows.iter().enumerate() {
            let y = 54 + 34 * i as i32 + if i == 0 { 0 } else { GALLERY };
            label(20 + i, [24, y + 3, 174, 23], &row.label);
            if let Some(value) = row.slider_value() {
                let slider = control(
                    SIZE_SLIDER,
                    "msctls_trackbar32",
                    WS_TABSTOP | TBS_NOTICKS,
                    [204, y, 184, 26],
                );
                SetWindowTextW(slider, wide(&row.label).as_ptr());
                SendMessageW(slider, TBM_SETRANGEMIN, 0, MIN_SLIDER_SIZE as LPARAM);
                SendMessageW(slider, TBM_SETRANGEMAX, 0, MAX_SLIDER_SIZE as LPARAM);
                SendMessageW(slider, TBM_SETLINESIZE, 0, 1);
                SendMessageW(slider, TBM_SETPAGESIZE, 0, 8);
                SendMessageW(slider, TBM_SETPOS, 1, value as LPARAM);
                label(SIZE_READOUT, [397, y + 3, 61, 23], &format!("{value} px"));
                continue;
            }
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
        let footer_y = 62 + 34 * form.rows.len() as i32 + GALLERY;
        label(11, [24, footer_y, 432, 30], &form.shortcuts);
        label(12, [24, footer_y + 31, 432, 46], &form.notice);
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
