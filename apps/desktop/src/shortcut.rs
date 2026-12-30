#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Letter(u8),
    Digit(u8),
    Function(u8),
    Space,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub modifiers: Modifiers,
    pub key: Key,
}

const MAC_LETTERS: [u32; 26] = [
    0, 11, 8, 2, 14, 3, 5, 4, 34, 38, 40, 37, 46, 45, 31, 35, 12, 15, 1, 17, 32, 9, 13, 7, 16, 6,
];
const MAC_DIGITS: [u32; 10] = [29, 18, 19, 20, 21, 23, 22, 26, 28, 25];
const MAC_FUNCTIONS: [u32; 12] = [122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111];

fn parse_key(token: &str) -> Option<Key> {
    if token == "space" {
        return Some(Key::Space);
    }
    match token.as_bytes() {
        [letter @ b'a'..=b'z'] => Some(Key::Letter(letter.to_ascii_uppercase())),
        [digit @ b'0'..=b'9'] => Some(Key::Digit(digit - b'0')),
        [b'f', number @ ..] if number.first().is_some_and(|&first| first != b'0') => {
            let number: u8 = std::str::from_utf8(number).ok()?.parse().ok()?;
            (1..=12).contains(&number).then_some(Key::Function(number))
        }
        _ => None,
    }
}

pub fn parse_shortcut(text: &str) -> Option<Shortcut> {
    let mut modifiers = Modifiers::default();
    let mut tokens = text
        .split('+')
        .map(|token| token.trim().to_ascii_lowercase());
    let mut current = tokens.next()?;
    for next in tokens {
        let flag = match current.as_str() {
            "ctrl" | "control" => &mut modifiers.ctrl,
            "alt" | "option" => &mut modifiers.alt,
            "shift" => &mut modifiers.shift,
            "cmd" | "command" | "win" | "meta" => &mut modifiers.meta,
            _ => return None,
        };
        if std::mem::replace(flag, true) {
            return None;
        }
        current = next;
    }
    let key = parse_key(&current)?;
    (modifiers.ctrl || modifiers.alt || modifiers.meta).then_some(Shortcut { modifiers, key })
}

impl Shortcut {
    pub fn mac_key_code(&self) -> u32 {
        match self.key {
            Key::Letter(letter) => MAC_LETTERS[usize::from(letter - b'A')],
            Key::Digit(digit) => MAC_DIGITS[usize::from(digit)],
            Key::Function(number) => MAC_FUNCTIONS[usize::from(number - 1)],
            Key::Space => 49,
        }
    }

    pub fn carbon_modifiers(&self) -> u32 {
        let Modifiers {
            ctrl,
            alt,
            shift,
            meta,
        } = self.modifiers;
        [(meta, 0x100), (shift, 0x200), (alt, 0x800), (ctrl, 0x1000)]
            .into_iter()
            .filter(|&(held, _)| held)
            .fold(0, |mask, (_, bit)| mask | bit)
    }

    pub fn windows_key_code(&self) -> u32 {
        match self.key {
            Key::Letter(letter) => u32::from(letter),
            Key::Digit(digit) => u32::from(b'0' + digit),
            Key::Function(number) => 0x6F + u32::from(number),
            Key::Space => 0x20,
        }
    }

    pub fn windows_modifiers(&self) -> u32 {
        let Modifiers {
            ctrl,
            alt,
            shift,
            meta,
        } = self.modifiers;
        [(alt, 0x1), (ctrl, 0x2), (shift, 0x4), (meta, 0x8)]
            .into_iter()
            .filter(|&(held, _)| held)
            .fold(0, |mask, (_, bit)| mask | bit)
    }
}
