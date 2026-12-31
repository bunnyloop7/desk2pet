use super::*;
use crate::settings::{native, SettingsForm};

const WIDTH: f64 = 460.0;
const HEIGHT: f64 = 494.0;

fn rect(x: f64, top: f64, width: f64, height: f64) -> CgRect {
    CgRect {
        origin: CgPoint {
            x,
            y: HEIGHT - top - height,
        },
        size: CgSize { width, height },
    }
}

pub(super) unsafe extern "C" fn changed(_: Id, _: Sel, sender: Id) {
    let row = msg!(sender, c"tag"; isize);
    let index = msg!(sender, c"indexOfSelectedItem"; isize);
    if let Some(action) = native::choice(row as usize, index as usize) {
        push(PlatformEvent::MenuAction(action));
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
            let focus = if msg!(previous, c"isKindOfClass:", class(c"NSPopUpButton") => Id; bool) {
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
            let mut responder = null_mut();
            for (i, row) in form.rows.iter().enumerate() {
                let top = 78.0 + i as f64 * 37.0;
                label(view, rect(26.0, top + 4.0, 171.0, 22.0), &row.label, false);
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
            label(view, rect(26.0, 420.0, 410.0, 22.0), &form.shortcuts, false);
            label(view, rect(26.0, 446.0, 410.0, 42.0), &form.notice, false);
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
