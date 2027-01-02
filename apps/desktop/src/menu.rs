use pet_core::{ActivityRange, Liveliness, PlatformConvention};

use pet_render::PetLook;

use crate::backend::{HidePreset, MenuAction};
use crate::i18n::{text, Message};
use crate::store::{
    AppSettings, Locale, DEFAULT_PET_SIZE, HIDE_UNTIL_SUMMONED, MAX_SLIDER_SIZE, MIN_SLIDER_SIZE,
};

const SIZES: [u32; 6] = [
    MIN_SLIDER_SIZE,
    96,
    128,
    DEFAULT_PET_SIZE,
    240,
    MAX_SLIDER_SIZE,
];

#[derive(Clone, Debug, PartialEq)]
pub struct MenuItem {
    pub label: String,
    pub action: Option<MenuAction>,
    pub checked: bool,
    pub enabled: bool,
    pub return_at_unix_ms: Option<u64>,
    pub children: Vec<MenuItem>,
}

impl MenuItem {
    fn action(label: impl Into<String>, action: MenuAction) -> Self {
        Self {
            label: label.into(),
            action: Some(action),
            checked: false,
            enabled: true,
            return_at_unix_ms: None,
            children: Vec::new(),
        }
    }

    pub(crate) fn choice(label: impl Into<String>, action: MenuAction, checked: bool) -> Self {
        Self {
            checked,
            ..Self::action(label, action)
        }
    }

    fn submenu(label: impl Into<String>, children: Vec<MenuItem>) -> Self {
        Self {
            label: label.into(),
            action: None,
            checked: false,
            enabled: true,
            return_at_unix_ms: None,
            children,
        }
    }
}

fn hide_menu(locale: Locale) -> MenuItem {
    let presets = [
        (Message::Hide30Minutes, HidePreset::Minutes30),
        (Message::Hide1Hour, HidePreset::Hour1),
        (Message::Hide2Hours, HidePreset::Hours2),
        (Message::HideUntilSummoned, HidePreset::UntilSummoned),
    ];
    MenuItem::submenu(
        text(locale, Message::TimedHide),
        presets
            .into_iter()
            .map(|(label, preset)| {
                MenuItem::action(text(locale, label), MenuAction::TimedHide(preset))
            })
            .collect(),
    )
}

pub(crate) fn look_name(locale: Locale, look: PetLook) -> &'static str {
    let name = match look {
        PetLook::Ink => Message::PetInk,
        PetLook::Ginger => Message::PetGinger,
        PetLook::Calico => Message::PetCalico,
        PetLook::Beagle => Message::PetBeagle,
        PetLook::Corgi => Message::PetCorgi,
        PetLook::Dachshund => Message::PetDachshund,
        PetLook::Snow => Message::PetSnow,
        PetLook::Lop => Message::PetLop,
        PetLook::Dutch => Message::PetDutch,
        PetLook::RedFox => Message::PetRedFox,
        PetLook::Fennec => Message::PetFennec,
        PetLook::RedPanda => Message::PetRedPanda,
        PetLook::Panda => Message::PetPanda,
        PetLook::Teddy => Message::PetTeddy,
        PetLook::Polar => Message::PetPolar,
        PetLook::Golden => Message::PetGolden,
        PetLook::Pearl => Message::PetPearl,
        PetLook::Capybara => Message::PetCapybara,
    };
    text(locale, name)
}

fn pet_menu(settings: &AppSettings) -> MenuItem {
    let selected = PetLook::resolve(settings.pet.species, settings.look);
    let choices = PetLook::ALL
        .into_iter()
        .map(|look| {
            MenuItem::choice(
                look_name(settings.locale, look),
                MenuAction::SetLook(look),
                look == selected,
            )
        })
        .collect();
    MenuItem::submenu(text(settings.locale, Message::ChoosePet), choices)
}

pub(crate) fn friend_menu(settings: &AppSettings, friends: &[PetLook]) -> Vec<MenuItem> {
    use pet_core::{Together, MAX_PETS};
    let count = friends.len() + 1;
    let label = |key| text(settings.locale, key);
    let primary = PetLook::resolve(settings.pet.species, settings.look);
    let mut items = Vec::new();
    if count < MAX_PETS {
        let mut add = pet_menu(settings);
        add.label = format!("{} ({count}/{MAX_PETS})", label(Message::AddFriend));
        for (item, look) in add.children.iter_mut().zip(PetLook::ALL) {
            let copies =
                usize::from(primary == look) + friends.iter().filter(|&&f| f == look).count();
            if copies > 0 {
                item.label = format!("{} ×{copies}", item.label);
            }
            item.action = Some(MenuAction::AddFriend(look));
            item.checked = false;
        }
        items.push(add);
    }
    if !friends.is_empty() {
        for (name, kind) in [
            (Message::TogetherSit, Together::Sit),
            (Message::TogetherLook, Together::Look),
            (Message::TogetherSleep, Together::Sleep),
            (Message::TogetherFollow, Together::FollowTrain),
        ] {
            items.push(MenuItem::action(label(name), MenuAction::Together(kind)));
        }
        let dismiss_items = friends
            .iter()
            .enumerate()
            .map(|(idx, &look)| {
                MenuItem::action(
                    format!("#{} {}", idx + 2, look_name(settings.locale, look)),
                    MenuAction::RemoveFriendAt(idx),
                )
            })
            .collect();
        items.push(MenuItem::submenu(
            format!("{} ({count}/{MAX_PETS})", label(Message::ManageFriends)),
            dismiss_items,
        ));
        items.push(MenuItem::action(
            label(Message::RemoveFriend),
            MenuAction::RemoveFriend,
        ));
    }
    items
}

fn size_menu(settings: &AppSettings) -> MenuItem {
    let selected = settings.pet.size_px.round() as u32;
    let mut sizes = SIZES.to_vec();
    if let Err(index) = sizes.binary_search(&selected) {
        sizes.insert(index, selected);
    }
    MenuItem::submenu(
        text(settings.locale, Message::Size),
        sizes
            .into_iter()
            .map(|size| {
                MenuItem::choice(
                    format!("{size} px"),
                    MenuAction::SetSize(size),
                    selected == size,
                )
            })
            .collect(),
    )
}

fn language_menu(current: Locale) -> MenuItem {
    let languages = [
        (Message::LanguageKorean, Locale::Ko),
        (Message::LanguageEnglish, Locale::En),
    ];
    MenuItem::submenu(
        text(current, Message::Language),
        languages
            .into_iter()
            .map(|(name, locale)| {
                MenuItem::choice(
                    text(current, name),
                    MenuAction::Locale(locale),
                    current == locale,
                )
            })
            .collect(),
    )
}

fn hidden_status(
    settings: &AppSettings,
    now_unix_ms: u64,
    hide_remaining_ms: Option<u64>,
) -> Option<MenuItem> {
    let locale = settings.locale;
    let (label, return_at) = if settings.timed_hide_until_unix_ms == Some(HIDE_UNTIL_SUMMONED) {
        (text(locale, Message::HiddenUntilSummoned).to_string(), None)
    } else {
        let remaining = hide_remaining_ms?;
        let total = remaining.div_ceil(60_000);
        let (hours, minutes) = (total / 60, total % 60);
        let template = if hours == 0 {
            Message::HiddenMinutes
        } else {
            Message::HiddenHours
        };
        let label = text(locale, template)
            .replace("{hours}", &hours.to_string())
            .replace("{minutes}", &minutes.to_string());
        (label, Some(now_unix_ms.saturating_add(remaining)))
    };
    Some(MenuItem {
        label,
        action: None,
        checked: false,
        enabled: false,
        return_at_unix_ms: return_at,
        children: Vec::new(),
    })
}

pub(crate) fn monitor_label(locale: Locale, number: usize) -> String {
    text(locale, Message::MonitorNumber).replace("{number}", &number.to_string())
}

fn focus_menu(locale: Locale, status: Option<pet_core::FocusStatus>) -> MenuItem {
    let label = |key| text(locale, key);
    let mut children = Vec::new();
    if let Some(status) = status {
        let minutes = status.remaining_ms.div_ceil(60_000).max(1);
        let template = if status.paused {
            Message::FocusPaused
        } else {
            Message::FocusRemaining
        };
        children.push(MenuItem {
            label: label(template).replace("{minutes}", &minutes.to_string()),
            action: None,
            checked: false,
            enabled: false,
            return_at_unix_ms: None,
            children: Vec::new(),
        });
        children.push(MenuItem::action(
            label(Message::FocusCancel),
            MenuAction::CancelFocus,
        ));
    } else {
        children.push(MenuItem::action(
            label(Message::Focus25Minutes),
            MenuAction::StartFocus(pet_core::FOCUS_25_MIN_MS),
        ));
        children.push(MenuItem::action(
            label(Message::Focus50Minutes),
            MenuAction::StartFocus(pet_core::FOCUS_50_MIN_MS),
        ));
    }
    MenuItem::submenu(label(Message::FocusTimer), children)
}

pub(crate) fn insert_focus_menu(
    items: &mut Vec<MenuItem>,
    locale: Locale,
    status: Option<pet_core::FocusStatus>,
) {
    let index = items
        .iter()
        .position(|item| item.action == Some(MenuAction::Sleep))
        .unwrap_or(items.len());
    items.insert(index, focus_menu(locale, status));
}

pub(crate) fn insert_sprite_pack_menu(
    items: &mut Vec<MenuItem>,
    locale: Locale,
    active_frames: Option<usize>,
) {
    let label = |key| text(locale, key);
    let mut children = Vec::new();
    if let Some(count) = active_frames {
        children.push(MenuItem {
            label: label(Message::SpritePackLoaded).replace("{count}", &count.to_string()),
            action: None,
            checked: false,
            enabled: false,
            return_at_unix_ms: None,
            children: Vec::new(),
        });
        children.push(MenuItem::action(
            label(Message::ClearSpritePack),
            MenuAction::ClearSpritePack,
        ));
    }
    children.push(MenuItem::action(
        label(Message::ChooseSpritePack),
        MenuAction::ChooseSpritePack,
    ));
    let index = items
        .iter()
        .position(|item| {
            item.children
                .iter()
                .any(|c| matches!(c.action, Some(MenuAction::SetLook(_))))
        })
        .map_or(items.len(), |i| i + 1);
    items.insert(
        index,
        MenuItem::submenu(label(Message::SpritePack), children),
    );
}

pub fn build_tray_menu(
    settings: &AppSettings,
    now_unix_ms: u64,
    platform: PlatformConvention,
    is_hidden: bool,
    hide_remaining_ms: Option<u64>,
) -> Vec<MenuItem> {
    let locale = settings.locale;
    let label = |message| text(locale, message);
    let pet = &settings.pet;

    let ranges = [
        (Message::RangeQuiet, ActivityRange::Quiet),
        (Message::RangeNormal, ActivityRange::Normal),
        (Message::RangeFree, ActivityRange::Free),
    ];
    let lively = [
        (Message::LivelinessQuiet, Liveliness::Quiet),
        (Message::LivelinessNormal, Liveliness::Normal),
        (Message::LivelinessActive, Liveliness::Active),
    ];
    let all_monitors = MenuItem::choice(
        label(Message::AllMonitors),
        MenuAction::PinDisplay(None),
        pet.pinned_display_id.is_none(),
    );
    let mut items = Vec::new();
    if is_hidden {
        items.extend(hidden_status(settings, now_unix_ms, hide_remaining_ms));
    }
    items.extend([
        MenuItem::action(label(Message::SummonPet), MenuAction::SummonPet),
        MenuItem::action(label(Message::TossToy), MenuAction::TossToy),
        hide_menu(locale),
        MenuItem::action(label(Message::PutToSleep), MenuAction::Sleep),
        pet_menu(settings),
        size_menu(settings),
        MenuItem::submenu(
            label(Message::ActivityRange),
            ranges
                .into_iter()
                .map(|(name, range)| {
                    MenuItem::choice(
                        label(name),
                        MenuAction::SetActivityRange(range),
                        pet.activity_range == range,
                    )
                })
                .collect(),
        ),
        MenuItem::submenu(
            label(Message::Liveliness),
            lively
                .into_iter()
                .map(|(name, level)| {
                    MenuItem::choice(
                        label(name),
                        MenuAction::SetLiveliness(level),
                        pet.liveliness == level,
                    )
                })
                .collect(),
        ),
        MenuItem::submenu(label(Message::Monitor), vec![all_monitors]),
        MenuItem::choice(
            label(Message::Sound),
            MenuAction::ToggleSound,
            pet.sound_enabled,
        ),
    ]);
    if platform == PlatformConvention::Windows {
        items.push(MenuItem::choice(
            label(Message::ExcludeFromCapture),
            MenuAction::ToggleCaptureExclusion,
            settings.exclude_from_capture,
        ));
    }
    items.extend([
        language_menu(locale),
        MenuItem::action(label(Message::Settings), MenuAction::OpenSettings),
        MenuItem::action(label(Message::Quit), MenuAction::Quit),
    ]);
    items
}

pub fn build_pet_context_menu(settings: &AppSettings, perched_app: Option<&str>) -> Vec<MenuItem> {
    let locale = settings.locale;
    let item = |message, action| MenuItem::action(text(locale, message), action);
    let mut items = vec![
        item(Message::ComeHere, MenuAction::ComeHere),
        item(Message::TossToy, MenuAction::TossToy),
        item(Message::Sit, MenuAction::Sit),
        item(Message::Sleep, MenuAction::Sleep),
        pet_menu(settings),
        size_menu(settings),
        hide_menu(locale),
    ];
    if let Some(app) = perched_app {
        items.push(item(
            Message::DontSitOnApp,
            MenuAction::ExcludeApp(app.to_string()),
        ));
    }
    items.push(item(Message::Settings, MenuAction::OpenSettings));
    items
}
