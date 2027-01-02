use crate::backend::MenuAction;
use crate::i18n::{text, Message};
use crate::menu::MenuItem;
use crate::store::AppSettings;

#[derive(Debug)]
pub struct Row {
    pub label: String,
    pub choices: Vec<MenuItem>,
    pub selected: usize,
}

impl Row {
    pub fn slider_value(&self) -> Option<u32> {
        match self.choices.get(self.selected)?.action {
            Some(MenuAction::SetSize(px)) => Some(px),
            _ => None,
        }
    }

    fn new(label: &str, mut choices: Vec<MenuItem>, fallback: &str) -> Self {
        let selected = choices
            .iter()
            .position(|item| item.checked)
            .unwrap_or_else(|| {
                choices.insert(
                    0,
                    MenuItem {
                        label: fallback.into(),
                        action: None,
                        checked: false,
                        enabled: false,
                        return_at_unix_ms: None,
                        children: Vec::new(),
                    },
                );
                0
            });
        Self {
            label: label.into(),
            choices,
            selected,
        }
    }
}

#[derive(Debug)]
pub struct SettingsForm {
    pub title: String,
    pub hint: String,
    pub guide_label: &'static str,
    pub guide_action: MenuAction,
    pub rows: Vec<Row>,
    pub shortcuts: String,
    pub notice: String,
}

impl SettingsForm {
    pub fn action(&self, row: usize, choice: usize) -> Option<MenuAction> {
        self.rows.get(row)?.choices.get(choice)?.action.clone()
    }

    pub(crate) fn new(
        settings: &AppSettings,
        friends: &[pet_render::PetLook],
        launch_at_login: crate::launch_login::LaunchAtLoginState,
        tray: Vec<MenuItem>,
        shortcuts: (Option<&str>, Option<&str>),
        showing_guide: bool,
        notice: String,
    ) -> Self {
        let label = |key| text(settings.locale, key);
        let mut rows = Vec::new();
        let locked = tray.iter().any(|item| {
            matches!(item.action, Some(MenuAction::SetClickThrough(_))) && item.checked
        });
        for group in tray {
            let Some(first) = group.children.first().and_then(|item| item.action.as_ref()) else {
                continue;
            };
            let fallback = match first {
                MenuAction::SetSize(_) => format!("{} px", settings.pet.size_px),
                MenuAction::PinDisplay(_) => label(Message::Disconnected).into(),
                MenuAction::SetLook(_)
                | MenuAction::SetActivityRange(_)
                | MenuAction::SetLiveliness(_)
                | MenuAction::Locale(_) => String::new(),
                _ => continue,
            };
            rows.push(Row::new(&group.label, group.children, &fallback));
        }
        let toggle = |key, on, action: fn(bool) -> MenuAction| {
            let choices = [(Message::Off, false), (Message::On, true)]
                .into_iter()
                .map(|(key, value)| MenuItem::choice(label(key), action(value), value == on))
                .collect();
            Row::new(label(key), choices, "")
        };
        rows.push(toggle(
            Message::ShiftTouch,
            settings.pet.modifier_override_enabled,
            MenuAction::SetModifier,
        ));
        rows.push(toggle(
            Message::ReduceMotion,
            settings.pet.reduced_motion,
            MenuAction::SetReducedMotion,
        ));
        rows.push(Row::new(
            label(Message::ClickThrough),
            vec![
                MenuItem::choice(
                    label(Message::Off),
                    MenuAction::SetClickThrough(false),
                    !locked,
                ),
                MenuItem::choice(
                    label(Message::SessionOnly),
                    MenuAction::SetClickThrough(true),
                    locked,
                ),
            ],
            "",
        ));
        rows.push(toggle(
            Message::DirectGrab,
            settings.pet.direct_grab,
            MenuAction::SetDirectGrab,
        ));
        rows.push(toggle(
            Message::UncappedHighRefresh,
            settings.uncapped_high_refresh,
            MenuAction::SetHighRefresh,
        ));
        let login_choices = match launch_at_login {
            crate::launch_login::LaunchAtLoginState::DisabledBySystem => vec![
                MenuItem::choice(
                    label(Message::Off),
                    MenuAction::SetLaunchAtLogin(false),
                    false,
                ),
                MenuItem::choice(
                    label(Message::On),
                    MenuAction::SetLaunchAtLogin(true),
                    false,
                ),
            ],
            _ => vec![
                MenuItem::choice(
                    label(Message::Off),
                    MenuAction::SetLaunchAtLogin(false),
                    !launch_at_login.is_enabled(),
                ),
                MenuItem::choice(
                    label(Message::On),
                    MenuAction::SetLaunchAtLogin(true),
                    launch_at_login.is_enabled(),
                ),
            ],
        };
        let login_fallback = match launch_at_login {
            crate::launch_login::LaunchAtLoginState::DisabledBySystem => {
                label(Message::LaunchAtLoginDisabledBySystem)
            }
            _ => "",
        };
        rows.push(Row::new(
            label(Message::LaunchAtLogin),
            login_choices,
            login_fallback,
        ));
        let count = friends.len() + 1;
        let primary = pet_render::PetLook::resolve(settings.pet.species, settings.look);
        let add_choices: Vec<MenuItem> = if count < pet_core::MAX_PETS {
            pet_render::PetLook::ALL
                .into_iter()
                .map(|look| {
                    let copies = usize::from(primary == look)
                        + friends.iter().filter(|&&f| f == look).count();
                    let name = crate::menu::look_name(settings.locale, look);
                    let item_label = if copies > 0 {
                        format!("{name} ×{copies}")
                    } else {
                        name.to_string()
                    };
                    MenuItem::choice(item_label, MenuAction::AddFriend(look), false)
                })
                .collect()
        } else {
            Vec::new()
        };
        let add_prompt = format!("{count}/{}", pet_core::MAX_PETS);
        rows.push(Row::new(
            label(Message::AddFriend),
            add_choices,
            &add_prompt,
        ));
        let friend_choices: Vec<MenuItem> = friends
            .iter()
            .enumerate()
            .map(|(idx, &look)| {
                MenuItem::choice(
                    format!(
                        "#{} {} ×",
                        idx + 2,
                        crate::menu::look_name(settings.locale, look)
                    ),
                    MenuAction::RemoveFriendAt(idx),
                    false,
                )
            })
            .collect();
        let friend_prompt = if friends.is_empty() {
            label(Message::NoFriends).to_string()
        } else {
            format!("{count}/{}", pet_core::MAX_PETS)
        };
        rows.push(Row::new(
            label(Message::ManageFriends),
            friend_choices,
            &friend_prompt,
        ));
        let excluded = &settings.pet.excluded_apps;
        let prompt = if excluded.is_empty() {
            Message::NoExclusions
        } else {
            Message::RestoreApp
        };
        rows.push(Row::new(
            label(Message::ExcludedApps),
            excluded
                .iter()
                .map(|app| {
                    MenuItem::choice(
                        app.replace('\0', "�"),
                        MenuAction::AllowApp(app.clone()),
                        false,
                    )
                })
                .collect(),
            label(prompt),
        ));
        let shortcut =
            |key, chord: Option<&str>| format!("{}  {}", label(key), chord.unwrap_or("—"));
        Self {
            title: label(Message::SettingsTitle).into(),
            guide_label: label(if showing_guide {
                Message::OnboardingSkip
            } else {
                Message::ReplayOnboarding
            }),
            guide_action: if showing_guide {
                MenuAction::SkipGuide
            } else {
                MenuAction::ReplayGuide
            },
            hint: label(Message::SettingsHint).into(),
            rows,
            shortcuts: format!(
                "{}     {}",
                shortcut(Message::SummonPet, shortcuts.0),
                shortcut(Message::TimedHide, shortcuts.1)
            ),
            notice,
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) mod native {
    use super::*;
    use std::cell::RefCell;

    thread_local! {
        static FORM: RefCell<Option<SettingsForm>> = const { RefCell::new(None) };
    }

    #[cfg(target_os = "windows")]
    pub fn with_form(f: impl FnOnce(&SettingsForm)) {
        FORM.with(|value| {
            if let Some(form) = value.borrow().as_ref() {
                f(form);
            }
        });
    }

    pub fn portraits(
        form: &SettingsForm,
    ) -> impl Iterator<Item = (pet_render::PetLook, &MenuItem)> {
        form.rows
            .iter()
            .flat_map(|row| &row.choices)
            .filter_map(|item| match item.action {
                Some(MenuAction::SetLook(look)) => Some((look, item)),
                _ => None,
            })
    }

    pub fn portrait_action(index: usize) -> Option<MenuAction> {
        FORM.with(|value| {
            let form = value.borrow();
            let (look, _) = portraits(form.as_ref()?).nth(index)?;
            Some(MenuAction::SetLook(look))
        })
    }

    pub fn portrait(look: pet_render::PetLook) -> pet_render::PetVisualFrame {
        use pet_core::{PetConfig, PetEngine, PetInput, Point};
        use pet_render::{build_frame_with_look, PetAppearance};
        let config = PetConfig {
            species: look.species(),
            size_px: 160.0,
            reduced_motion: true,
            ..PetConfig::default()
        };
        let mut sample = PetEngine::new(7, config, Vec::new());
        let step = sample.step(&PetInput {
            now_ms: 1000,
            local_hour: 12,
            cursor: Point::new(-1000.0, -1000.0),
            ..PetInput::default()
        });
        build_frame_with_look(
            &step,
            sample.config(),
            &PetAppearance::default(),
            Some(look),
        )
    }

    pub fn install(form: Option<SettingsForm>) {
        FORM.with(|value| *value.borrow_mut() = form);
    }

    pub fn guide_action() -> Option<MenuAction> {
        FORM.with(|value| Some(value.borrow().as_ref()?.guide_action.clone()))
    }

    pub fn choice(row: usize, index: usize) -> Option<MenuAction> {
        FORM.with(|value| value.borrow().as_ref()?.action(row, index))
    }
}
