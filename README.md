# desk2pet

[한국어](#한국어) · [English](#english)

> [!NOTE]
> **개발 진행 중(`work/v0.1.0`)입니다. 웹 놀이터와 데스크톱 코어는 로컬 빌드로 실행할 수 있으며, 배포용 설치 파일은 아직 없습니다.**
> **Work in progress (`work/v0.1.0`). The web playground and desktop core can be built and run locally; packaged installers are not published yet.**

## 한국어

바탕화면에서 혼자 사는 펫입니다. 평소에는 제 할 일을 하다가 가끔 커서를 쳐다보고, 커서를 흔들어 유인하면 따라옵니다.

### 만들려는 것

- 창과 작업표시줄에 걸터앉고, 매달리고, 기어오릅니다. 창은 앉을 곳이 필요할 때만 찾습니다.
- 목덜미, 겨드랑이, 배, 엉덩이 중 어디를 잡느냐에 따라 들리는 자세가 다릅니다. 고양이는 길게 늘어집니다.
- 일하는 동안에는 클릭이 펫을 통과하고, 전체화면에서는 숨습니다.
- 계정, 광고, 사용 통계가 없습니다.

### 가장 중요한 기준

낮은 점유율과 부드러운 움직임입니다. 움직일 때는 60fps 이상, 쉴 때는 그리지 않습니다. 데스크톱 목표는 1시간 평균으로 코어 1개의 5% 이하이고, 앱과 화면 합성기가 쓰는 양을 합친 값입니다. 아직 완성된 앱으로 잰 결과는 없습니다.

### 플랫폼

| | 계획 |
| --- | --- |
| Windows, macOS | 화면 위에 사는 펫. 가장 먼저 만듭니다. |
| Android | 다른 앱 위에 떠 있는 펫. 다른 앱의 창에는 앉지 못합니다. |
| iOS | 앱 안의 놀이방과 위젯. iOS에서는 다른 앱 위에 펫을 띄울 수 없습니다. |

### 진행 상황

- [x] 설계
- [ ] M0: Windows와 macOS에서 창 붙이기, 사용량, 부드러움 검증 (macOS 실측·크로스OS M0 하네스 구현 완료, Windows 실기기 측정 남음)
- [x] M1: 웹 놀이터 (`crates/pet-core`, `crates/pet-render`, `crates/pet-ffi` WASM, `apps/web` 구현 및 자동 검증 완료; 체감 승인 대기)
- [ ] M2: 데스크톱 v0.1 (`apps/desktop` 크로스OS 런타임·네이티브 macOS/Windows 오버레이·트레이·포인터 구현 완료; 설정 창 UI·패키징·Windows 실기기·72시간 계측 남음)

### 로컬 실행

```bash
# Rust 전체 테스트 (pet-core, pet-render, pet-ffi, pet-platform-probe, pet-desktop)
cargo test --workspace

# M1 웹 놀이터 (WASM 빌드 포함)
cd apps/web && npm install && npm run dev

# macOS 네이티브 스모크 테스트 (임시 데이터 폴더, 1초 후 자동 종료)
cargo run -p pet-desktop -- --smoke-native 1
```

자세한 내용은 [설계 문서](docs/DESIGN.md)에 있습니다.

## English

A pet that lives on your desktop. It minds its own business, glances at your cursor now and then, and follows only when you wiggle the cursor to lure it.

### What we plan to build

- It sits on, hangs from and climbs windows and the taskbar. It looks for windows only when it needs a place to sit.
- How it is held depends on where you grab it: scruff, armpits, belly or bottom. The cat stretches.
- Clicks pass through the pet while you work, and it hides in fullscreen.
- No accounts, ads or telemetry.

### What matters most

Low CPU use and smooth motion: 60 fps or more while moving, no drawing at rest. The desktop target is a one-hour average of 5% of one CPU core or less, counting both the app and the system compositor. No finished app has been measured yet.

### Platforms

| | Plan |
| --- | --- |
| Windows, macOS | A pet on top of your screen. These come first. |
| Android | A floating pet. It cannot sit on other apps' windows. |
| iOS | A playroom inside the app, plus widgets. iOS does not let an app draw a pet over other apps. |

### Progress

- [x] Design
- [ ] M0: verify window attachment, CPU use and smoothness on Windows and macOS (macOS measurements and cross-OS probe harness implemented; Windows hardware measurements pending)
- [x] M1: web playground (`crates/pet-core`, `crates/pet-render`, `crates/pet-ffi` WASM, and `apps/web` implemented and verified; feel sign-off pending)
- [ ] M2: desktop v0.1 (`apps/desktop` cross-OS runtime, native macOS/Windows overlay, tray, and pointer handling implemented; settings UI, packaging, Windows runtime checks, and 72h soak pending)

### Local development

```bash
# Run all Rust workspace tests
cargo test --workspace

# Run the M1 WASM web playground
cd apps/web && npm install && npm run dev

# Run the isolated native desktop smoke check (temp data dir, exits after 1s)
cargo run -p pet-desktop -- --smoke-native 1
```

See the [design document](docs/DESIGN.md) (Korean) for details.

## License

[MIT](LICENSE). Character artwork, when added, will state its own terms.
