use super::*;
use crate::settings::{native, SettingsForm};
use crate::store::{MAX_SLIDER_SIZE, MIN_SLIDER_SIZE};

const WIDTH: f64 = 460.0;
const FIRST_PET: isize = 500;
const GALLERY: f64 = 104.0;
const HEIGHT: f64 = 630.0 + GALLERY;

fn rect(x: f64, top: f64, width: f64, height: f64) -> CgRect {
    CgRect {
        origin: CgPoint {
            x,
            y: HEIGHT - top - height,
        },
        size: CgSize { width, height },
    }
}

const SIZE_READOUT: isize = 701;
const SIZE_SLIDER: isize = 702;

unsafe extern "C" fn scroll_size(slider: Id, _: Sel, event: Id) {
    let vertical = msg!(event, c"scrollingDeltaY"; f64);
    let horizontal = msg!(event, c"scrollingDeltaX"; f64);
    let delta = if vertical.abs() >= horizontal.abs() {
        vertical
    } else {
        -horizontal
    };
    if delta == 0.0 {
        return;
    }
    let step = if msg!(event, c"hasPreciseScrollingDeltas"; bool) {
        delta * 0.45
    } else {
        delta.signum() * 4.0
    };
    let value = msg!(slider, c"doubleValue"; f64) + step;
    msg!(slider, c"setDoubleValue:", value => f64; ());
    preview_size(slider);
}

pub(super) unsafe extern "C" fn size_changed(_: Id, _: Sel, slider: Id) {
    preview_size(slider);
}

unsafe fn preview_size(slider: Id) {
    let px = msg!(slider, c"doubleValue"; f64).round() as u32;
    let view = msg!(slider, c"superview"; Id);
    let field = msg!(view, c"viewWithTag:", SIZE_READOUT => isize; Id);
    if let Some(value) = string(&format!("{px} px")) {
        msg!(field, c"setStringValue:", value.0 => CfRef; ());
    }
    signal(|signals| {
        if let Some(PlatformEvent::SizePreview(previous)) = signals.events.last_mut() {
            *previous = px;
        } else {
            signals.events.push(PlatformEvent::SizePreview(px));
        }
    });
}

unsafe fn size_slider(view: Id, target: Id, name: &str, px: u32, top: f64) -> Id {
    let class = register_class(
        c"Desk2petSizeSlider",
        c"NSSlider",
        &[(c"scrollWheel:", scroll_size)],
        &[],
    );
    let slider = msg!(msg!(class, c"alloc"; Id), c"initWithFrame:", rect(197.0, top, 175.0, 26.0) => CgRect; Id);
    msg!(slider, c"setMinValue:", f64::from(MIN_SLIDER_SIZE) => f64; ());
    msg!(slider, c"setMaxValue:", f64::from(MAX_SLIDER_SIZE) => f64; ());
    msg!(slider, c"setDoubleValue:", f64::from(px) => f64; ());
    msg!(slider, c"setContinuous:", true => bool; ());
    msg!(slider, c"setTag:", SIZE_SLIDER => isize; ());
    msg!(slider, c"setTarget:", target => Id; ());
    msg!(slider, c"setAction:", sel_registerName(c"resizePet:".as_ptr()) => Sel; ());
    if let Some(label) = string(name) {
        msg!(slider, c"setAccessibilityLabel:", label.0 => CfRef; ());
    }
    msg!(view, c"addSubview:", slider => Id; ());
    msg!(slider, c"release"; ());
    if let Some(label) = string(&format!("{px} px")) {
        let field = msg!(super::class(c"NSTextField"), c"labelWithString:", label.0 => CfRef; Id);
        msg!(field, c"setFrame:", rect(375.0, top + 4.0, 61.0, 22.0) => CgRect; ());
        msg!(field, c"setAlignment:", 2 => isize; ());
        msg!(field, c"setTag:", SIZE_READOUT => isize; ());
        msg!(view, c"addSubview:", field => Id; ());
    }
    slider
}

pub(super) unsafe extern "C" fn changed(_: Id, _: Sel, sender: Id) {
    let row = msg!(sender, c"tag"; isize);
    let index = msg!(sender, c"indexOfSelectedItem"; isize);
    if let Some(action) = native::choice(row as usize, index as usize) {
        push(PlatformEvent::MenuAction(action));
    }
}

pub(super) unsafe extern "C" fn select_pet(_: Id, _: Sel, sender: Id) {
    let index = msg!(sender, c"tag"; isize);
    if let Some(action) = native::portrait_action(index.wrapping_sub(FIRST_PET) as usize) {
        push(PlatformEvent::MenuAction(action));
    }
}

unsafe fn gallery(view: Id, target: Id, form: &SettingsForm) {
    for (i, (look, item)) in native::portraits(form).enumerate() {
        let Some(cg) = image(&native::portrait(look), 70, [0.0; 2]) else {
            continue;
        };
        let size = CgSize {
            width: 35.0,
            height: 35.0,
        };
        let icon = msg!(msg!(class(c"NSImage"), c"alloc"; Id),
            c"initWithCGImage:size:", cg.0 => CfRef, size => CgSize; Id);
        if icon.is_null() {
            continue;
        }
        let button = msg!(class(c"NSButton"), c"buttonWithImage:target:action:", icon => Id,
            target => Id, sel_registerName(c"selectPet:".as_ptr()) => Sel; Id);
        msg!(icon, c"release"; ());
        let col = i % 9;
        let row = i / 9;
        let x = 26.0 + col as f64 * 45.0 + (col / 3) as f64 * 4.0;
        let y = 109.0 + row as f64 * 49.0;
        msg!(button, c"setFrame:", rect(x, y, 40.0, 44.0) => CgRect; ());
        msg!(button, c"setBordered:", false => bool; ());
        msg!(button, c"setWantsLayer:", true => bool; ());
        let layer = msg!(button, c"layer"; Id);
        let color = if item.checked {
            let accent = msg!(class(c"NSColor"), c"controlAccentColor"; Id);
            msg!(layer, c"setBorderColor:", msg!(accent, c"CGColor"; Id) => Id; ());
            msg!(layer, c"setBorderWidth:", 1.5 => f64; ());
            msg!(accent, c"colorWithAlphaComponent:", 0.16 => f64; Id)
        } else {
            let label = msg!(class(c"NSColor"), c"labelColor"; Id);
            msg!(label, c"colorWithAlphaComponent:", 0.055 => f64; Id)
        };
        msg!(layer, c"setCornerRadius:", 9.0 => f64; ());
        msg!(layer, c"setBackgroundColor:", msg!(color, c"CGColor"; Id) => Id; ());
        msg!(button, c"setAccessibilitySelected:", item.checked => bool; ());
        msg!(button, c"setTag:", FIRST_PET + i as isize => isize; ());
        if let Some(label) = string(&item.label) {
            msg!(button, c"setAccessibilityLabel:", label.0 => CfRef; ());
            msg!(button, c"setToolTip:", label.0 => CfRef; ());
        }
        msg!(view, c"addSubview:", button => Id; ());
    }
}

pub(super) unsafe extern "C" fn toggle_guide(_: Id, _: Sel, _: Id) {
    if let Some(action) = native::guide_action() {
        push(PlatformEvent::MenuAction(action));
    }
}

unsafe fn label(view: Id, frame: CgRect, value: &str, heading: bool) {
    let Some(value) = string(value) else { return };
    let field = msg!(class(c"NSTextField"), c"labelWithString:", value.0 => CfRef; Id);
    msg!(field, c"setFrame:", frame => CgRect; ());
    if heading {
        let font = msg!(class(c"NSFont"), c"boldSystemFontOfSize:", 19.0 => f64; Id);
        msg!(field, c"setFont:", font => Id; ());
    }
    msg!(view, c"addSubview:", field => Id; ());
}

#[derive(Default)]
pub(super) struct Preferences {
    pub requested: bool,
    window: Option<Id>,
}

impl Preferences {
    pub fn set_size_slider(&self, px: u32) -> bool {
        let Some(window) = self.window else {
            return false;
        };
        let _pool = Pool::new();
        unsafe {
            let view = msg!(window, c"contentView"; Id);
            let slider = msg!(view, c"viewWithTag:", SIZE_SLIDER => isize; Id);
            if slider.is_null() {
                return false;
            }
            msg!(slider, c"setDoubleValue:", f64::from(px) => f64; ());
            let action = msg!(slider, c"action"; Sel);
            let target = msg!(slider, c"target"; Id);
            msg!(slider, c"sendAction:to:", action => Sel, target => Id; bool)
        }
    }

    pub fn activate_pet_button(&self, index: usize) -> bool {
        let Some(window) = self.window else {
            return false;
        };
        let _pool = Pool::new();
        unsafe {
            let view = msg!(window, c"contentView"; Id);
            let button = msg!(view, c"viewWithTag:", FIRST_PET + index as isize => isize; Id);
            if button.is_null() || !msg!(button, c"isKindOfClass:", class(c"NSButton") => Id; bool)
            {
                return false;
            }
            msg!(button, c"performClick:", null_mut() => Id; ());
        }
        true
    }

    pub fn active(&self) -> bool {
        self.requested || self.window.is_some()
    }

    pub fn collect_closed(&mut self) {
        let _pool = Pool::new();
        if self
            .window
            .is_some_and(|window| unsafe { !msg!(window, c"isVisible"; bool) })
        {
            self.release();
        }
    }

    fn release(&mut self) {
        if let Some(window) = self.window.take() {
            native::install(None);
            unsafe {
                msg!(window, c"orderOut:", null_mut() => Id; ());
                msg!(window, c"release"; ());
            }
        }
    }

    pub fn sync(&mut self, form: SettingsForm, target: Id) -> bool {
        let _pool = Pool::new();
        let requested = std::mem::take(&mut self.requested);
        let frame = rect(0.0, 0.0, WIDTH, HEIGHT);
        unsafe {
            let window = *self.window.get_or_insert_with(|| {
                let window = msg!(msg!(class(c"NSWindow"), c"alloc"; Id),
                    c"initWithContentRect:styleMask:backing:defer:", frame => CgRect,
                    3 => usize, BACKING_BUFFERED => usize, false => bool; Id);
                msg!(window, c"setReleasedWhenClosed:", false => bool; ());
                msg!(window, c"center"; ());
                window
            });
            if window.is_null() {
                self.window = None;
                return false;
            }
            if let Some(title) = string(&form.title) {
                msg!(window, c"setTitle:", title.0 => CfRef; ());
            }
            let previous = msg!(window, c"firstResponder"; Id);
            let focus = if msg!(previous, c"isKindOfClass:", class(c"NSPopUpButton") => Id; bool)
                || msg!(previous, c"isKindOfClass:", class(c"NSSlider") => Id; bool)
            {
                msg!(previous, c"tag"; isize)
            } else {
                0
            };
            let view =
                msg!(msg!(class(c"NSView"), c"alloc"; Id), c"initWithFrame:", frame => CgRect; Id);
            label(view, rect(26.0, 18.0, 406.0, 27.0), &form.title, true);
            label(view, rect(26.0, 47.0, 410.0, 22.0), &form.hint, false);
            if let Some(title) = string(form.guide_label) {
                let button = msg!(class(c"NSButton"), c"buttonWithTitle:target:action:", title.0 => CfRef, target => Id,
                    sel_registerName(c"toggleGuide:".as_ptr()) => Sel; Id);
                msg!(button, c"setFrame:", rect(259.0, 14.0, 181.0, 32.0) => CgRect; ());
                msg!(view, c"addSubview:", button => Id; ());
            }
            gallery(view, target, &form);
            let mut responder = null_mut();
            for (i, row) in form.rows.iter().enumerate() {
                let top = 78.0 + i as f64 * 33.5 + if i == 0 { 0.0 } else { GALLERY };
                label(view, rect(26.0, top + 4.0, 171.0, 22.0), &row.label, false);
                if let Some(value) = row.slider_value() {
                    let slider = size_slider(view, target, &row.label, value, top);
                    if focus == SIZE_SLIDER {
                        responder = slider;
                    }
                    continue;
                }
                let popup = msg!(msg!(class(c"NSPopUpButton"), c"alloc"; Id),
                    c"initWithFrame:pullsDown:", rect(197.0, top, 239.0, 26.0) => CgRect, false => bool; Id);
                let menu = msg!(popup, c"menu"; Id);
                msg!(menu, c"setAutoenablesItems:", false => bool; ());
                for item in &row.choices {
                    NativeMenus::append(menu, NativeMenus::entry(item, null_mut()));
                }
                msg!(popup, c"selectItemAtIndex:", row.selected as isize => isize; ());
                msg!(popup, c"setTag:", i as isize => isize; ());
                msg!(popup, c"setEnabled:", row.choices.len() > 1 => bool; ());
                if let Some(name) = string(&row.label) {
                    msg!(popup, c"setAccessibilityLabel:", name.0 => CfRef; ());
                }
                msg!(popup, c"setTarget:", target => Id; ());
                msg!(popup, c"setAction:", sel_registerName(c"changePreference:".as_ptr()) => Sel; ());
                msg!(view, c"addSubview:", popup => Id; ());
                if focus == i as isize {
                    responder = popup;
                }
                msg!(popup, c"release"; ());
            }
            let footer_y = 84.0 + form.rows.len() as f64 * 33.5 + GALLERY;
            label(
                view,
                rect(26.0, footer_y, 410.0, 22.0),
                &form.shortcuts,
                false,
            );
            label(
                view,
                rect(26.0, footer_y + 26.0, 410.0, 42.0),
                &form.notice,
                false,
            );
            msg!(window, c"setContentView:", view => Id; ());
            msg!(view, c"release"; ());
            msg!(window, c"recalculateKeyViewLoop"; ());
            msg!(window, c"makeFirstResponder:", responder => Id; bool);
            native::install(Some(form));
            if requested {
                msg!(application(), c"activateIgnoringOtherApps:", true => bool; ());
                msg!(window, c"makeKeyAndOrderFront:", null_mut() => Id; ());
            }
            msg!(window, c"displayIfNeeded"; ());
            requested && msg!(window, c"isVisible"; bool)
        }
    }
}

impl Drop for Preferences {
    fn drop(&mut self) {
        let _pool = Pool::new();
        self.release();
    }
}
