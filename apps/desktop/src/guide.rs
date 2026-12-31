use pet_core::{Point, Rect};

use crate::i18n::{text, Message};
use crate::store::Locale;

#[derive(Clone, Debug, PartialEq)]
pub struct Hint {
    pub text: &'static str,
    pub rect: Rect,
}

#[derive(Default)]
pub(crate) struct Guide {
    elapsed: u64,
    last_visible: Option<u64>,
}

impl Guide {
    pub fn update(&mut self, now: u64, visible: bool) -> Option<(Message, u64)> {
        if let Some(last) = self.last_visible {
            self.elapsed = self.elapsed.saturating_add(now.saturating_sub(last));
        }
        self.last_visible = visible.then_some(now);
        let (message, end) = match self.elapsed {
            0..7_000 => (Message::OnboardingLure, 7_000),
            7_000..14_000 => (Message::OnboardingLift, 14_000),
            14_000..21_000 => (Message::OnboardingHide, 21_000),
            _ => return None,
        };
        Some((message, now.saturating_add(end - self.elapsed)))
    }
}

impl Hint {
    pub fn at(message: Message, locale: Locale, pet: Point, size: f32, area: Rect) -> Self {
        let w = 366.0_f32.min(area.width);
        let h = 38.0_f32.min(area.height);
        let above = pet.y - size - h - 6.0;
        let x = (pet.x - w / 2.0).max(area.x).min(area.right() - w);
        let y = if above >= area.y { above } else { pet.y + 14.0 };
        Self {
            text: text(locale, message),
            rect: Rect::new(x, y.min(area.bottom() - h).max(area.y), w, h),
        }
    }
}
