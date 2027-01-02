use crate::store::Locale;

macro_rules! messages {
    ($($name:ident => ($ko:expr, $en:expr),)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Message {
            $($name,)+
        }

        impl Message {
            pub const ALL: &'static [Message] = &[$(Message::$name,)+];

            pub fn key(self) -> &'static str {
                match self {
                    $(Self::$name => stringify!($name),)+
                }
            }
        }

        pub fn text(locale: Locale, message: Message) -> &'static str {
            match message {
                $(Message::$name => match locale {
                    Locale::Ko => $ko,
                    Locale::En => $en,
                },)+
            }
        }
    };
}

messages! {
    SummonPet => ("펫 부르기", "Call the pet"),
    ComeHere => ("이리 와", "Come here"),
    Sit => ("앉아", "Sit"),
    Sleep => ("자", "Sleep"),
    PutToSleep => ("재우기", "Put to sleep"),
    TimedHide => ("시간 정해 숨기기", "Hide for a while"),
    Hide30Minutes => ("30분", "30 minutes"),
    Hide1Hour => ("1시간", "1 hour"),
    Hide2Hours => ("2시간", "2 hours"),
    HideUntilSummoned => ("부를 때까지", "Until I call"),
    HiddenMinutes => ("숨김 · {minutes}분 남음", "Hidden · {minutes} min left"),
    HiddenHours => ("숨김 · {hours}시간 {minutes}분 남음", "Hidden · {hours} h {minutes} min left"),
    ReturnsAt => ("{time}에 돌아옴", "returns at {time}"),
    HiddenUntilSummoned => ("숨김 · 부를 때까지", "Hidden until you call"),
    DontSitOnApp => ("이 앱에는 앉지 마", "Don't sit on this app"),
    ChoosePet => ("펫 선택", "Choose a pet"),
    SpritePack => ("그림 묶음", "Sprite pack"),
    ChooseSpritePack => ("그림 묶음 불러오기…", "Import sprite pack…"),
    ClearSpritePack => ("기본 펫으로 돌아가기", "Use built-in pet"),
    SpritePackLoaded => ("그림 묶음 적용됨 ({count}장)", "Sprite pack active ({count} frames)"),
    SpritePackRightsNotice => (
        "불러온 그림 묶음은 이 PC 안에서만 쓰입니다. 원작자의 이용 조건을 확인해 주세요.",
        "Imported sprite packs stay on this PC only. Please check the creator's terms."
    ),
    SpritePackFailed => (
        "그림 묶음을 불러오지 못했어요: {reason}",
        "Could not load sprite pack: {reason}"
    ),
    AddFriend => ("친구 추가", "Add a friend"),
    RemoveFriend => ("마지막 친구 보내기", "Remove last friend"),
    ManageFriends => ("나와 있는 친구", "Active friends"),
    NoFriends => ("없음 (혼자)", "None (solo)"),
    TogetherSit => ("나란히 앉기", "Sit side by side"),
    TogetherLook => ("서로 바라보기", "Look at each other"),
    TogetherSleep => ("붙어서 자기", "Nap together"),
    TogetherFollow => ("기차놀이 줄서기", "Follow in a train"),
    TossToy => ("장난감 굴리기", "Toss a toy"),
    FocusTimer => ("집중 타이머", "Focus timer"),
    Focus25Minutes => ("25분 집중", "25 minutes"),
    Focus50Minutes => ("50분 집중", "50 minutes"),
    FocusRemaining => ("집중 · {minutes}분 남음", "Focus · {minutes} min left"),
    FocusPaused => ("집중 · 일시정지 ({minutes}분 남음)", "Focus · paused ({minutes} min left)"),
    FocusCancel => ("집중 타이머 끄기", "Cancel focus timer"),
    PetInk => ("검은 고양이", "Black cat"),
    PetGinger => ("치즈태비", "Ginger tabby"),
    PetCalico => ("삼색 고양이", "Calico cat"),
    PetBeagle => ("비글", "Beagle"),
    PetCorgi => ("웰시코기", "Corgi"),
    PetDachshund => ("닥스훈트", "Dachshund"),
    PetSnow => ("흰 토끼", "White rabbit"),
    PetLop => ("롭이어 토끼", "Lop rabbit"),
    PetDutch => ("더치 토끼", "Dutch rabbit"),
    PetRedFox => ("붉은 여우", "Red fox"),
    PetFennec => ("사막 여우", "Fennec fox"),
    PetRedPanda => ("레서판다", "Red panda"),
    PetPanda => ("판다", "Giant panda"),
    PetTeddy => ("아기 곰", "Teddy bear"),
    PetPolar => ("북극곰", "Polar bear"),
    PetGolden => ("골든 햄스터", "Golden hamster"),
    PetPearl => ("펄 햄스터", "Pearl hamster"),
    PetCapybara => ("카피바라", "Capybara"),
    ActivityRange => ("활동 범위", "Activity range"),
    RangeQuiet => ("얌전히", "Quiet"),
    RangeNormal => ("보통", "Normal"),
    RangeFree => ("자유롭게", "Free"),
    Liveliness => ("활발함", "Liveliness"),
    LivelinessQuiet => ("조용히", "Calm"),
    LivelinessNormal => ("보통", "Normal"),
    LivelinessActive => ("활발", "Lively"),
    Monitor => ("모니터", "Monitor"),
    AllMonitors => ("모든 모니터", "All monitors"),
    MonitorNumber => ("모니터 {number}", "Monitor {number}"),
    Size => ("크기", "Size"),
    Sound => ("소리", "Sound"),
    ExcludeFromCapture => ("공유 화면에서 빼기", "Hide from screen sharing"),
    Settings => ("설정", "Settings"),
    Quit => ("종료", "Quit"),
    SummonShortcutConflict => (
        "부르기 단축키 {shortcut}는 다른 앱이 쓰고 있어 비워 뒀어요.",
        "Another app is using the call shortcut {shortcut}, so it was left empty."
    ),
    HideShortcutConflict => (
        "숨기기 단축키 {shortcut}는 다른 앱이 쓰고 있어 비워 뒀어요.",
        "Another app is using the hide shortcut {shortcut}, so it was left empty."
    ),
    CrashLoopStopped => (
        "10분 안에 3번 비정상 종료되어 자동으로 다시 켜기를 멈췄어요.",
        "The app closed unexpectedly 3 times in 10 minutes, so automatic restart was stopped."
    ),
    SaveFailed => (
        "설정을 저장하지 못했어요. 저장 공간과 폴더 권한을 확인해 주세요.",
        "Settings could not be saved. Check disk space and folder permissions."
    ),
    OnboardingLure => ("커서를 좌우로 흔들어 펫을 불러 보세요.", "Wiggle the cursor to lure your pet."),
    OnboardingLift => ("펫 위에 잠깐 머문 뒤 끌어 올려 보세요.", "Hover briefly, then drag to lift your pet."),
    OnboardingHide => ("트레이 메뉴에서 숨겼다가 다시 불러 보세요.", "Hide and call your pet from the tray menu."),
    OnboardingSkip => ("안내 건너뛰기", "Skip introduction"),
    OnboardingLaunchAtLogin => ("컴퓨터를 켤 때 함께 시작할까요?", "Start when your computer starts?"),
    SettingsHint => ("창 안을 Shift로 짚으면 펫이 앉아요.", "Hold Shift to point out a seat."),
    Disconnected => ("연결이 끊긴 모니터", "Disconnected display"),
    ClickThrough => ("항상 클릭 통과", "Always click through"),
    DirectGrab => ("바로 들기", "Pick up immediately"),
    SessionOnly => ("이번 실행 중 켜기", "On until quit"),
    ShiftTouch => ("Shift로 만지고 짚기", "Touch or point with Shift"),
    ReduceMotion => ("동작 줄이기", "Reduce motion"),
    NoExclusions => ("없음", "None"),
    RestoreApp => ("다시 앉을 앱 선택…", "Allow an app again…"),
    On => ("켜기", "On"),
    Off => ("끄기", "Off"),
    SettingsTitle => ("desk2pet 설정", "desk2pet Settings"),
    Language => ("언어", "Language"),
    LanguageKorean => ("한국어", "한국어"),
    LanguageEnglish => ("English", "English"),
    LaunchAtLogin => ("로그인할 때 시작", "Start at login"),
    LaunchAtLoginDisabledBySystem => ("시스템 설정에서 꺼짐", "Disabled in system settings"),
    LaunchAtLoginUnavailable => (
        "설치된 앱에서만 로그인할 때 시작을 켤 수 있어요.",
        "Start at login can only be enabled from an installed app."
    ),
    SummonShortcut => ("부르기 단축키", "Call shortcut"),
    HideShortcut => ("숨기기 단축키", "Hide shortcut"),
    UncappedHighRefresh => ("최고로 부드럽게", "Maximum smoothness"),
    ReplayOnboarding => ("첫 안내 다시 보기", "Replay the introduction"),
    ExcludedApps => ("앉지 않을 앱", "Apps the pet won't sit on"),
}

pub fn catalog(locale: Locale) -> Vec<(&'static str, &'static str)> {
    Message::ALL
        .iter()
        .map(|&message| (message.key(), text(locale, message)))
        .collect()
}
