# dacctl 아키텍처

## 목표

1. **웹 우선.** 모든 장비의 1차 목표는 PC(Windows, macOS, Linux)의 Chrome에서 동작하는 웹앱입니다.
2. **프로토콜은 한 곳에.** 장비 프로토콜은 Rust 크레이트 `dacctl-core` 하나에만 구현하고, 모든 플랫폼이 이를 가져다 씁니다.
3. **네이티브 앱은 필요할 때.** 데스크톱(Windows/macOS/Linux)이나 모바일(Android/iOS) 앱이 필요해지면,
   코어는 그대로 두고 플랫폼 층만 새로 만듭니다.

## 계층 구조

```
┌──────────────────────┬──────────────────────┬──────────────────────┐
│ Web (Chrome)         │ Desktop              │ Mobile               │  UI
│ TypeScript UI        │ Tauri 등             │ Kotlin / Swift UI    │
├──────────────────────┼──────────────────────┼──────────────────────┤
│ dacctl-wasm          │ dacctl-native        │ dacctl-ffi (UniFFI)  │  바인딩 + I/O 러너
│ + WebHID / Web BT    │ hidapi / btleplug    │ + OS USB / BLE API   │
├──────────────────────┴──────────────────────┴──────────────────────┤
│ dacctl-core: 장비 모델, 설정 정의, 프레임 생성·해석, 상태          │  프로토콜 코어
│ (sans-IO: I/O, async, 타이머, 플랫폼 의존성 없음)                   │
└────────────────────────────────────────────────────────────────────┘
```

### 프로토콜 코어: `dacctl-core` (sans-IO)

코어는 **바이트를 만들고 바이트를 해석할 뿐, 직접 보내거나 받지 않습니다.**
WebHID는 비동기 JS, hidapi는 블로킹 C API, Android는 `UsbManager`, iOS는 CoreBluetooth입니다. 이렇게 I/O 모델이 다 다르기 때문에,
I/O를 코어 밖으로 빼야 같은 코드를 모든 곳에서 쓸 수 있습니다.

코어가 제공하는 것:

| API | 역할 |
| --- | --- |
| `models()`, `identify(info)` | 지원 장비 목록, 연결된 장비 식별 (VID/PID → product string 순. product string은 같은 VID의 모델이나 `DeviceModel.name_filters`가 받아들이는 장치에서만. 문자열 전체가 같은 모델이 없으면 제조사의 규칙(`registry.rs`의 `NAME_RULES`: TOPPING처럼 공식 앱이 정규화한 이름의 일부로 모델을 고르는 경우). 펌웨어 부트로더·복구 장치는 식별하지 않음) |
| `hid_filters()` | WebHID `requestDevice` 등 장치 선택 창의 필터 (모델의 VID 전체, 그리고 `name_filters`. 여러 브랜드가 같이 쓰는 VID(`SHARED_VENDORS`: Thesycon `0x152A`, `0x152B`)는 VID 전체가 아니라 모델의 PID만) |
| `unsupported()`, `identify_unsupported(info)` | 지원하지 않는 모델 목록(`UnsupportedModel`: 이름, 영어로 짧게 쓴 이유(한두 문장)와 목록에 쓰는 몇 단어짜리 요약. 드라이버도 USB id도 없고 필터에 들어가지 않음), 식별되지 않은 장치가 그중 하나인지 product string으로 찾기 (UI가 이유를 알려 주는 데만 씀) |
| `DeviceModel.settings` | 장비가 가진 설정과 값 범위·선택지·기본 라벨·단위 (UI 자동 생성용). 범위 값은 정수이고, 소수가 필요한 설정은 `Unit.decimals`로 표시 배율을 정함 (예: 마이크 게인 0.1 dB 단위) |
| `Driver::init_requests()` | 연결 직후 보낼 조회 목록 |
| `Driver::set(id, value)` | 설정 변경에 필요한 요청 목록 |
| `Driver::handle_input(report_id, bytes)` | 입력 리포트를 해석해 상태 갱신 목록(`Update`: 설정 값, 펌웨어, EQ, 사용자에게 보일 경고)을 돌려줌. 번호 없는 리포트의 `report_id`는 0 |
| `Driver::take_requests()` | 방금 알게 된 것 때문에 필요한 요청 (밴드 수를 읽은 뒤의 밴드 읽기 등). 러너가 요청마다 부름 |
| `DeviceModel.eq`, `Driver::eq()`, `Driver::set_eq(eq)` | 파라메트릭 EQ가 있는 장비의 범위, 현재 값, 적용 요청. 밴드 계산과 응답 곡선은 `eq` 모듈 |
| `Request` | 보낼 바이트, 응답 판별 규칙(입력 리포트, 또는 보낸 뒤 읽는 기능 리포트), 타임아웃, 재시도 횟수, 다음 요청까지 기다릴 시간(`settle_ms`) |
| `Driver::keepalive()` | 연결해 있는 동안 주기적으로 보낼 요청과 주기(`Keepalive`). 공식 앱이 하트비트를 보내는 장비(TOPPING)만. 코어는 타이머가 없으므로 러너가 보냄 |
| `SettingKind::Mask`, `SettingKind::Status` | 여러 항목을 고르는 설정(값 = 비트 마스크, `min_set`개 이상 남김. 예: TOPPING DX1 II 전환 항목)과 읽기만 하는 값(`Status::SampleRate`, 코드표 `Status::Choices`). 웹앱은 체크 버튼 묶음과 표시 칸으로 그림 |
| `Driver::actions()`, `Driver::act(id, value)` | 설정이 아닌 한 번짜리 동작(`ActionSpec`: 씬 불러오기·저장 등, 값마다 버튼, 확인 문구 `Confirm`, 뒤에 할 일 `AfterAction`) |
| `Driver::sections()` | 공식 앱의 화면 묶음과 순서(`Section`: 제목, 안내 문구, 설정·동작). 비어 있으면 한 묶음 |
| `Driver::confirmation(id, value)`, `Driver::action_confirmation(id, value)` | 위험한 변경 전에 물을 문구 (공식 앱의 경고 문구, 예: 고정 0 dB). 웹앱은 `confirm()`으로 묻고, 볼륨을 한 번에 10 dB 넘게 올릴 때도 따로 묻습니다 (안전 추가) |
| `Driver::unavailable(id)`, `Driver::choice_unavailable(id, value)`, `Driver::action_unavailable(id)` | 지금 바꿀 수 없는 설정·선택지·동작과 그 이유 (공식 앱의 잠금: 대기, 장치 메뉴, 고정 0 dB, HP 꺼짐 등). `set`도 같은 이유로 거절. 웹앱은 업데이트·변경마다 다시 물어 회색으로 표시 |
| `Driver::log_key(report_id, report)` | Protocol log가 반복되는 교환을 셀 때 비교할 리포트 모양: 스스로 바뀌는 부분(순번과 그 CRC)을 지운 것. 기본은 `None`(리포트 그대로) |
| `Driver::reconnect_after(id, value)`, `AfterAction::Reconnect` | 이 변경(동작) 뒤 장치가 USB에서 빠졌다가 다시 나타남(`Reconnect`: 끊김을 기다릴 시간 `watch_ms`, 돌아오기를 기다릴 시간 `timeout_ms`). 예: TOPPING DX1 II를 대기에서 깨우면 다시 열거됨. 그 요청은 응답을 기다리지 않음. `set` 전에 물음 |
| `Driver::step(id, value, up)` | 장치의 −/+ 단계가 고르지 않은 설정(DX1 II 볼륨: −10 dB까지 1 dB, 그 위 0.5 dB)의 다음 값. 있으면 웹앱이 −/+ 버튼을 그림 |
| `Driver::eq_preset_name`, `rename_eq_preset`, `create_eq_preset` (+ `eq_preset_name_max`, `creates_eq_presets`, `create_eq_preset_unavailable`) | 장치가 저장하는 EQ 프리셋의 이름(EQ 패널 선택지에 "EQ1: 이름"), 이름 바꾸기, 새 프리셋 만들기 |
| `Driver::eq_editing()` (`EqEditing`) | EQ 편집기가 `EqSpec` 밖에서 하는 일: 좌우 채널 따로(`channels`), 밴드마다 켬/끔(`band_switches`), 편집하는 대로 쓰기와 그 시간(`live`: `LiveEq`), 0 dB를 넘으면 경고(`clipping_warning`), EQ가 꺼져 있을 때 프리셋을 고르면 켜짐(`preset_turns_on`: 패널이 꺼져 있어도 프리셋 선택을 막지 않음). 기본은 모두 없음(한 채널, "Apply") |
| `Driver::stereo_eq()` (`StereoEq`), `set_eq_separate(separate)`, `set_stereo_eq(eq)` | 좌우 채널과 밴드 스위치가 있는 EQ(`left`, `right`, `left_on`, `right_on`, `separate`). 기본 구현은 `eq()`를 양쪽에 둔 것. L+R ↔ L/R 전환(다른 채널을 하나로 합치면 왼쪽을 오른쪽에 복사해 저장), 두 채널 EQ 전체 저장(초기화) |
| `Driver::live_eq(edits)` (`EqEdit`), `live_eq_refresh()`, `save_eq(select)` | 편집하는 대로 쓰는 EQ: 편집 하나하나의 프레임(밴드 값·스위치·프리앰프, 채널 `EqChannel`), 쓴 뒤 잠시 뒤의 읽기, 프리셋 전체 저장(선택 먼저 또는 아님, 바뀐 것이 없으면 빈 목록). 타이머는 웹앱이 둠 (`apps/web/src/eq.ts`의 `LiveEqWriter`) |
| `Driver::eq_unavailable()` | 지금 EQ를 쓸 수 없는 이유 (공식 잠금, PEQ 꺼짐, 공식 편집기가 쓰지 않는 샘플레이트 등) |
| `Driver::deletes_eq_presets()`, `delete_eq_preset_unavailable(preset)`, `delete_eq_preset(preset)` | 장치 프리셋 지우기. 웹앱은 지울 수 있는 장비에만 버튼을 두고 먼저 묻습니다 |

설정은 제조사와 상관없이 같은 `SettingId`(예: `volume`, `digital_filter`, `balance`)로 표현합니다.
그래서 UI 컴포넌트와 프리셋을 장비 사이에서 공유할 수 있습니다.

### 플랫폼 러너

각 플랫폼은 아래 일만 하는 작은 러너를 구현합니다 (수십 줄 수준).

1. 장치를 열고 입력 리포트 수신을 시작한다. **모든 입력**을 리포트 ID와 함께 `handle_input`에 넘긴다.
2. `Request`를 **하나씩** 보낸다. `reply`가 있으면 `is_reply`를 만족하는 입력을 `timeout_ms`만큼 기다리고,
   오지 않으면 `retries`만큼 다시 보낸다. 그다음 `settle_ms`만큼 기다리고, `take_requests()`가 돌려준 요청을 남은 요청보다 먼저 보낸다
   (초기 조회, 설정 변경, EQ 적용 모두). `Packet::HidOutputPadded`는 장치 설명자의 출력 리포트 길이까지 0으로 채워 보낸다.
   응답이 기능 리포트로 오는 요청(`ReplyMatch::Feature`, `Request::feature_report_id`, Fosi Audio)은 보낸 뒤 그 기능 리포트를 읽고(WebHID `receiveFeatureReport`),
   읽은 데이터에서 리포트 ID를 뗀 것(`Request::feature_data`)을 입력 리포트처럼 `handle_input`에 넘긴다. `is_reply`를 만족할 때까지 `timeout_ms` 안에서 다시 읽는다.
3. 돌아온 `Update`를 UI 상태에 반영한다.
4. 초기 조회가 끝나면 `keepalive()`를 묻고, 돌려주면 그 주기(`interval_ms`)로 요청을 보낸다. 보낼 때마다 다시 묻고, 돌려주지 않으면 멈춘다.
   하트비트 요청도 다른 요청처럼 큐에서 차례를 기다리고, 그 뒤 `take_requests()`가 돌려준 요청을 보낸다
   (드라이버가 장치의 보고를 보고 쌓아 둔 요청, 예: TOPPING DX5 II가 대기에서 깨어난 뒤의 다시 읽기는 이때 나감).

WebHID 러너는 [`apps/web/src/session.ts`](../apps/web/src/session.ts)에 있습니다. 위 세 가지에 더해 다음 규칙을 따릅니다.

- **응답 대기는 보내기 전에 등록합니다.** 장치가 빨리 답해도 놓치지 않습니다.
- **초기 조회가 응답 없이 끝나도 다음 조회로 넘어갑니다.** 그 그룹의 설정은 값을 모르므로 UI에서 비활성으로 남고,
  코어가 쓰기를 거부합니다 (`NotReady`).
- **쓰기는 초기 조회 뒤에 줄을 섭니다.** 같은 설정의 쓰기가 아직 시작되지 않았으면 마지막 값 하나로 합칩니다.
  프레임은 차례가 왔을 때 만들므로, 그룹 쓰기는 그 시점의 최신 상태를 씁니다.
- **슬라이더는 드래그 중 100ms에 한 번만 쓰고**, 놓을 때 마지막 값을 씁니다 ([`controls.ts`](../apps/web/src/controls.ts)).
- **하트비트(`keepalive`)는 초기 조회가 끝난 뒤 시작합니다.** 같은 큐로 보내므로 다른 요청과 섞이지 않고, 앞 하트비트가 아직 차례를 기다리면 새로 쌓지 않습니다.
  Protocol log에도 남습니다. 연결을 닫으면 멈춥니다. 연결을 끊을 때 장치에 보내는 명령은 없습니다 (TOPPING의 `1111`은 보내지 않음, [TOPPING HID](protocols/topping/hid.md#세션-연결-하트비트-연결-끊기)).
- **기능 리포트 응답은 20ms마다 다시 읽습니다.** 요청에 `featureReportId`가 있으면 응답 대기를 등록하지 않고, 보낸 뒤 `HidLink.receiveFeatureReport`로 읽어
  `featureData`로 리포트 ID를 뗀 데이터를 `handleInput`과 로그(`01: 77 … (feature report)`)에 넘깁니다. 응답이면 끝, 아니면 `timeoutMs`까지 다시 읽고, 그래도 없으면 `retries`만큼 다시 보냅니다.
  `receiveFeatureReport`는 `HidLink`의 선택 메서드로, `WebHidLink`와 그런 장비의 시뮬레이터만 구현합니다 (없는데 필요하면 오류).
- **되풀이되는 일상 통신은 로그에 적지 않고 셉니다.** 드라이버에는 모든 리포트를 넘기고, 로그만 줄입니다.
  - **0 리포트:** 모든 바이트가 0인 입력 리포트가 같은 리포트 ID·길이로 연달아 오면 첫 것만 적고 나머지는 셉니다.
  - **하트비트(keepalive):** 한 번의 keepalive(`tick`)를 한 교환으로 봅니다: 그때 보낸 요청들의 TX와, 다음 keepalive·다른 TX·keepalive 간격까지 온 0이 아닌 리포트들.
    첫 교환은 그대로 적습니다. 그 뒤로는 TX가 모두 같고 리포트가 앞서 적은 교환의 것과 차례대로 같으면 붙잡아 두었다가, 앞 교환의 리포트가 다 오면 모두 셉니다(그 뒤에 오는 리포트는 그대로 적음).
    리포트는 드라이버가 스스로 바뀌는 부분을 지운 모양(`Driver::log_key`, 기본은 리포트 그대로)으로 비교합니다. 예: DX1 II 마이크 상태의 순번 워드와 그 CRC.
    keepalive 간격 안에 0이 아닌 리포트가 오지 않으면 "응답 없음"으로 보고, 앞서도 그랬으면 셉니다. 셀 때는 0 리포트의 연속이 끊기지 않습니다.
  - **다르면 모두 적습니다:** 리포트 하나라도 다르거나 모자라면(`no reply to the keepalive within N ms`), keepalive가 아닌 TX, 교환 밖의 0이 아닌 리포트.
    붙잡아 두었던 TX와 리포트는 그 시각으로 적고, 그 교환의 나머지도 오는 대로 적으며, 그 교환이 다음 비교의 기준이 됩니다. 볼륨·음소거·게인 준비·OPT 막힘처럼 실제로 바뀐 것은 이렇게 다 보입니다.
  - **센 것은 한 줄로:** 다른 줄을 적기 전, 연결을 닫을 때, 아무것도 적지 않은 채 30초(`QUIET_SUMMARY_MS`)가 지날 때 `(N keepalives with the same reply, M more all-zero reports)` 한 줄을 적습니다.
  - 이유: TOPPING DX1 II는 보낼 것이 없을 때 16 ms마다 0 리포트를 보내고 하트비트마다 되풀이를, 마이크 상태 읽기마다 4프레임을 보내서, 그대로 적으면 1초에 몇 줄씩 쌓여 로그(1000줄)에서 연결 기록이 몇 분 만에 밀려납니다. 줄이면 쉬는 동안 1분에 두 줄입니다.
  - 연결을 닫을 때 아직 keepalive 간격이 지나지 않은 교환은 "응답 없음"이라고 적지 않습니다.
- **예상된 다시 연결 ([`reconnect.ts`](../apps/web/src/reconnect.ts), `main.ts`의 `expectReconnect`).** 바꾸기 전에 `reconnectAfter`(동작은 `after: "reconnect"`)를 묻고, 있으면 그 장치를 지켜봅니다.
  `watchMs` 안에 같은 장치가 빠지면 끊김·"응답 없음"으로 알리지 않고 세션만 닫은 채 페이지를 잠그고 "다시 연결하는 중" 알림을 띄웁니다.
  같은 장치(WebHID: VID, PID, product string. 다시 열거되면 새 `HIDDevice`이고 일련번호는 보이지 않음)의 `connect` 이벤트가 오면 300, 1000, 2500, 5000 ms에 열어 보고(공식 TOPPING 웹앱의 간격), 열리면 처음 연결처럼 페이지를 다시 그리고 초기 조회를 합니다.
  `timeoutMs` 안에 돌아오지 않으면 닫고 다시 연결하라고 알립니다. `watchMs`가 지난 뒤의 끊김은 보통 끊김입니다.
  시뮬레이터는 `HidLink.onPresence`(선택 메서드)로 빠짐과 돌아옴을 알립니다.

## 크레이트와 앱 구성 (계획)

| 경로 | 역할 | 상태 |
| --- | --- | --- |
| `crates/dacctl-core` | 프로토콜 코어 | **구현됨** (제조사별 `devices/<brand>/`, 여러 제조사가 쓰는 프로토콜은 `devices/<protocol>.rs`) |
| `crates/dacctl-wasm` | `wasm-bindgen` 바인딩. JS에 코어 API 노출 | **구현됨** |
| `apps/web` | Chrome 웹앱 (WebHID 러너 + UI, PEQ 편집기) | **구현됨** |
| `crates/dacctl-native` | 데스크톱 러너 (hidapi, btleplug) + 테스트용 CLI | 필요 시 |
| `crates/dacctl-ffi` | UniFFI 바인딩 (Kotlin/Swift) | 필요 시 |
| `apps/desktop` | 데스크톱 앱 (Tauri 등) | 필요 시 |
| `apps/android`, `apps/ios` | 모바일 앱 | 필요 시 |

지원 장비와 모델별 단계는 [장비 목록](protocols/README.md#장비-목록)에만 적습니다.

### 코어의 제조사별 구성

`crates/dacctl-core/src/devices/` 아래에 제조사마다 폴더가 하나 있고, 그 `mod.rs`가 제조사의 모델 목록(`MODELS`)을 내보냅니다.
`registry.rs`는 제조사 목록을 이어 붙이기만 하므로, 모델을 추가할 때는 그 제조사 폴더만 고칩니다 (제조사를 추가할 때만 `registry.rs`와 `devices/mod.rs`를 고침).
`hid_filters()`도 등록된 모델에서 만들어지므로 새 VID나 `name_filters`가 있는 모델은 자동으로 장치 선택 창의 필터에 들어갑니다.

```
devices/
  walkplay.rs          여러 제조사가 쓰는 프로토콜 (드라이버)
  ibasso/  mod.rs      MODELS, UNSUPPORTED, VENDOR_ID (HID8), VENDOR_ID_HID64
           hid8.rs     iBasso HID8 프로토콜과 그 모델 (DC-Tonfa, DC-Elite, DC07 Pro, DC07 Ultra, DC-Nunchaku)
           hid64.rs    iBasso 리포트 0x4B 프로토콜과 그 모델 (DC04 Ultra, Macchiato, D18)
  nicehck/ mod.rs      MODELS, UNSUPPORTED, VENDOR_ID
           octave.rs   모델 정의 (WalkPlay `Profile`)
  fiio/    mod.rs      MODELS, UNSUPPORTED, VENDOR_ID, APP_FILTERS (공식 웹앱의 장치 필터), NEVER_OPEN (부트로더·복구 장치)
           hid.rs      FiiO 전용 프로토콜 (드라이버 `FiioDriver`, 모델별 `Profile`)
           btr25.rs    모델 정의 (FiiO `Profile`)
           testing.rs  모델 테스트용 도우미 (테스트 빌드에만)
  topping/ mod.rs      MODELS, UNSUPPORTED, VENDOR_ID, PRODUCT_ID, APP_FILTER, identify_by_name (product string 규칙)
           hid.rs      TOPPING 16바이트 프레임, CRC-16, 여러 프레임 값, 공통 명령 (모델별 명령 표는 모델 파일에)
           peq.rs      PEQ 설정 형식, 프리앰프 값 표(음수·양수), 업로드 수집, DX5 II 저장 순서, 공식 편집기의 프레임(한 값, 설정 전체, L/R 마스크)
           dx5_ii.rs   모델 정의와 드라이버
           testing.rs  모델 테스트용 도우미 (테스트 빌드에만)
  jcally/  mod.rs      MODELS (비어 있음), UNSUPPORTED (지원하는 모델 없이 지원하지 않는 모델만)
  tanchjim/ mod.rs     MODELS, UNSUPPORTED, VENDOR_ID (TTGK 장비), VENDOR_ID_KTMICRO (DSP 이어폰)
           ttgk.rs     TANCHJIM TTGK 프로토콜 (드라이버 `TtgkDriver`, 모델별 `Profile`. WalkPlay 계열이지만 따로 둠)
           stargate_ii.rs 모델 정의 (TTGK `Profile`)
           space.rs    모델 정의 (TTGK `Profile`, SPACE II·SPACE PRO·SPACE PRO AT)
           ttgk_wired.rs 모델 정의 (TTGK `Profile`, OLA II DSP·BUNNY G·DSP M)
           ktmicro.rs  TANCHJIM KT Micro 레지스터 프로토콜 (드라이버 `KtMicroDriver`, 모델별 `Profile`)
           dsp_earphones.rs 모델 정의 (KT Micro `Profile`, DSP 이어폰 11개)
  moondrop/ mod.rs     MODELS, UNSUPPORTED, VENDOR_ID
            hid.rs     MOONDROP HID 프로토콜 (드라이버 `MoondropDriver`, 모델별 `Profile`)
            dha15.rs   모델 정의 (MOONDROP `Profile`)
            ktmicro.rs MOONDROP KTMicro 레지스터 프로토콜 (드라이버 `KtmicroDriver`, 모델별 `Profile`. CHU II DSP, OLD FASHIONED)
  fosi/    mod.rs      MODELS, UNSUPPORTED, VENDOR_ID, PRODUCT_ID_SHARED (DS3 UAC 2.0과 ZH3가 같이 쓰는 PID)
           hid.rs      Fosi Audio XMOS HID 프로토콜 (드라이버 `FosiDriver`, 모델별 `Profile`, 응답은 기능 리포트)
           ds3.rs      모델 정의 (Fosi `Profile`)
  shanling/ mod.rs     MODELS, UNSUPPORTED, VENDOR_ID (XMOS의 VID라서 hid_ids에 넣지 않고 PID별 name_filters로 찾음)
           aa55.rs     SHANLING "AA 55" 프로토콜 (드라이버 `Aa55Driver`, 모델별 `Profile`)
           c7a3.rs     SHANLING "C7 A3" 프로토콜 (드라이버 `C7a3Driver`, 모델별 `Profile`)
           ua6.rs      모델 정의 (UA6, UA6 II). ua7.rs, ua1_ii.rs, h7.rs (H7, H5, H2), h0.rs, eh3.rs도 같음
           eh50.rs     모델 정의와 AA 55 드라이버를 감싼 `Eh50Driver`
```

모델마다 `DeviceModel.verified`가 있습니다. 실기기 검증(L3)을 마친 모델만 `true`입니다 ([장비 지원 단계](#장비-지원-단계)).

## 웹앱 (`apps/web`)

Vite + TypeScript, UI 프레임워크 없음. 패키지 관리자는 pnpm입니다.

```sh
cd apps/web
pnpm install
pnpm dev     # wasm 빌드 후 개발 서버 (http://localhost:5173)
pnpm test    # wasm 빌드 후 러너 테스트 (실제 wasm + 시뮬레이터)
pnpm build   # wasm 빌드, 타입 검사, dist/ 생성, 페이지 미리 그리기 (scripts/prerender.ts)
```

- **wasm 빌드:** `pnpm wasm`이 `dacctl-wasm`을 `wasm32-unknown-unknown`으로 빌드하고 `wasm-bindgen --target web`으로
  `apps/web/wasm/`에 JS 바인딩을 만듭니다 (커밋하지 않음). `wasm-bindgen` CLI 버전은 `crates/dacctl-wasm/Cargo.toml`의
  `wasm-bindgen` 버전과 정확히 같아야 합니다: `cargo install wasm-bindgen-cli --version <버전> --locked`.
- **JS API:** `models()`, `unsupportedModels()`, `hidFilters()`, `identify(vid, pid, name)`, `identifyUnsupported(vid, pid, name)`, `new Driver(modelId)`.
  설정은 `SettingId::key()` 문자열(`"gain"` 등)로 다룹니다. 타입은 생성된 `wasm/dacctl_wasm.d.ts`에 있습니다.
- **화면 구성:** 왼쪽 사이드바 맨 위에 로고와 접기 버튼, 그 아래 지원 장비 목록(제조사 이름별, 제품 사진), 맨 아래에 "Connect device"와 언어 버튼, 테마 버튼이 있고,
  오른쪽에 연결한 장치의 설정과 EQ(열린 장치가 없으면 시작 화면), 본문 맨 아래에 Protocol log를 여닫는 줄이 있습니다. 장비 목록은 사이드바 안에서 따로 스크롤되므로 로고 줄과 아래 버튼은 늘 보입니다. 열린 장비는 목록 맨 위 "Connected" 묶음으로 올라가고 상태("Reading settings…",
  "Connected", "Simulated")를 보여 주며, 나머지는 제조사별로 흐리게 보입니다.
  나머지 중 Verified 모델은 "Supported", Unverified 모델은 "Unverified" 묶음에 있습니다 (빈 묶음은 숨김).
  지원 모델의 줄은 그 모델 페이지로 가는 링크(`<a href>`)입니다. 열린 장치가 없으면 링크대로 모델 페이지로 가고, 장치(시뮬레이터 포함)가 열려 있으면 링크를 따르지 않고
  예전처럼 그 모델로 바꿉니다(아래 "장치 선택"). 그래서 연결이 말없이 끊기지 않습니다.
  Verified 모델은 사이드바와 장치 헤더의 이름 오른쪽에 확인 표시가 있고, 마우스를 올리거나 키보드로 초점을 주면 "Verified" 풍선 도움말이 나옵니다.
  Unverified 모델을 열면 장치 헤더 아래에 아직 실기기로 확인하지 않았다는 안내와 GitHub 장비 보고 링크(`.github/ISSUE_TEMPLATE/device-report.yml`, 모델 id가 채워짐)가 나옵니다.
  둘 다 동작은 같습니다 (장치 선택 창 필터, 사이드바에서 열기, 모든 설정).
  "Unverified" 제목 오른쪽의 물음표 버튼은 Unverified의 뜻과 Verified가 되는 방법(GitHub 보고)을 작은 팝오버로 보여 주고, 모델이 채워지지 않은 장비 보고 링크를 둡니다.
  팝오버는 `popover` 속성으로 최상위 층에 뜨므로 스크롤되는 목록에 잘리지 않고, `src/devices.ts`가 버튼 아래(자리가 없으면 위)에 화면 안으로 놓습니다.
  바깥 클릭, Escape, Tab으로 밖에 나가기, 버튼이 화면에서 사라지기(목록 스크롤, 사이드바 접기)로 닫힙니다.
  맨 아래 "Unsupported" 묶음은 조사 결과 지금은 지원할 수 없는 모델을 제조사별로 보여 줍니다 (코어 `unsupported()`, 각 제조사 `mod.rs`의 `UNSUPPORTED`).
  모델마다 한 줄이고, 위의 장비 줄과 같은 자리에 사진(`src/assets/devices/`, 없으면 중립적인 상자 그림)과 이름을 두며, 장비의 상태 자리에 짧은 이유(`UnsupportedModel.summary`, 예: "Web Serial, not USB HID")를 씁니다.
  연결할 수 없으므로 늘 흐리게(대기 중인 장비처럼) 두고, 마우스를 올려도 배경이 바뀌지 않습니다.
  긴 이유(`reason`)는 두 길로 봅니다. 각 줄은 펼침 버튼(`aria-expanded`, `aria-controls`)이라 누르면(클릭, Enter, Space) 줄 아래에 이름과 같은 x로 긴 이유가 나오고 다시 누르면 숨습니다.
  키보드, 터치, 화면 낭독기 사용자는 이 길을 씁니다. 마우스를 올리면 사이드바 오른쪽(좁은 화면에서는 줄 아래나 위)에 레일의 장비 카드와 같은 모양의 카드(제조사, 이름, 긴 이유)가 뜹니다.
  카드는 `popover`(manual)로 최상위 층에 떠서 스크롤되는 목록에 잘리지 않고, 포인터를 받지 않으며, 줄을 벗어나거나 Escape, 스크롤로 사라집니다. 같은 내용을 펼침으로 볼 수 있으므로 보조 기술에서는 숨기고(`aria-hidden`), 이미 펼친 줄에는 뜨지 않습니다.
  고른 장치를 코어가 식별하지 못하지만 product string이 이 목록의 모델이면(`identify_unsupported`), "not supported yet" 대신 그 이유를 알림에 보여 줍니다.
- **시작 화면:** 홈(`/`, `/ko/`)의 페이지입니다. 열린 장치가 없을 때(`?demo` 없이 열 때, Disconnect 뒤, 장치가 빠졌을 때) 본문에 [`src/start.ts`](../apps/web/src/start.ts)의 시작 화면이 나옵니다.
  다른 페이지처럼 문자열로 그리고(`renderStartScreen`, 빌드가 미리 그린 것을 그대로 씀) `hydrateStartScreen`이 버튼과 거르기를 붙입니다. 위에서부터:
  - 소개: 지원 제조사(모델 목록에서 뽑음), 제목, 모델 수(`models().length`)가 들어간 한 문단, "Connect device"(사이드바의 Connect와 같음)와 "Try the BTR25 simulator"(`/fiio/btr25/?demo=btr25`),
    체크 표시가 붙은 세 문장(먼저 읽고 바꾼 것만 씀, 대부분의 설정은 바로 바뀌고 EQ 밴드 편집만 "Apply to device"를 눌러야 씀, 모든 모델에 시뮬레이터가 있음).
    오른쪽은 BTR25 EQ 패널을 본뜬 정지 화면입니다. `eq.ts`와 같은 클래스로 만들어 모양이 같고, `inert`라서 초점도 클릭도 받지 않습니다.
    장치의 곡선은 점선, 아직 적용하지 않은 편집은 실선이고, 실제 패널처럼 코어의 `eqResponse`로 그립니다(전체 게인 −3 dB 포함). 보조 기술에는 요약 문장 하나(`role="img"`와 `aria-label`)로만 보입니다.
  - "Settings you can change": 설정 종류마다 작은 정지 컨트롤 모양이 붙은 칩(장식이라 보조 기술에는 이름 목록만)과 "모델마다 다름" 한 줄.
  - "Devices": Verified 모델은 큰 사진 카드(제조사, 이름과 확인 표시, 모델의 설정과 EQ로 만든 짧은 요약 `controlSummary()`(예: "10-band PEQ · Presets · Global gain"), "Connect"와 "Try simulator"),
    Unverified 모델은 작은 타일(사진, 이름, 제조사, "Unverified" 꼬리표)입니다. 카드의 사진과 이름, 타일 전체가 모델 페이지로 가는 링크이고, 타일 오른쪽 끝의 ▸는 링크 밖의 시뮬레이터 링크입니다.
    Connect는 그 모델로 연결합니다(`openModel`: 허용한 장치가 있으면 바로 열고, 없으면 그 모델의 필터로 선택 창).
    "Try simulator"는 모델 페이지의 `?demo=<줄임 이름 또는 모델 id>`로 갑니다(`/fiio/btr25/?demo=btr25`). 시뮬레이터가 없는 모델은 이 링크를 숨기지만, 지금은 모든 모델에 있습니다(`test/start.test.ts`가 확인).
  - 거르기: 제조사 칩("All brands"와 제조사별 모델 수, `aria-pressed`)과 "Find your model" 검색칸이 카드와 타일을 함께 거릅니다.
    검색은 대소문자, 공백, 문장부호를 무시하고 입력한 낱말이 모두 제조사와 이름에 들어 있으면 맞습니다("btr 25", "fiio btr25", "dc-tonfa").
    묶음 제목의 수("Verified · 4")는 보이는 모델 수이고, 빈 묶음은 숨깁니다. 하나도 맞지 않으면 "No model matches."와 "Reset filters"(검색칸으로 초점)가 나옵니다.
    보이는 모델 수는 화면 낭독기용 상태 줄(`role="status"`)로 잠시 뒤 알립니다. 거르기 상태는 저장하지 않습니다.
  - 맨 아래 각주: `unsupportedModels()`의 수와 "Unsupported" 버튼. 누르면 사이드바를 펴고(레일이면), Unsupported 묶음을 열어(접힘 상태와 같이 저장) 보이게 스크롤하고 그 제목 버튼에 초점을 옮깁니다(`DeviceList.revealSection`, `Shell.expandSidebar`).
  - "Brand pages": 모든 제조사 페이지로 가는 링크(지원 모델 수). 지원 모델이 없는 제조사(JCally)도 있습니다.
  - 배치는 시작 화면 자신의 너비를 따릅니다(container query, 사이드바를 접고 펴도 바뀜): 860px 미만이면 한 단에 Verified 카드 2×2, 560px 미만이면 EQ 정지 화면에서 밴드 열과 축 글자를 빼고 타일을 두 줄로 놓습니다.
    사진은 가운데가 밝은 판(`--plate`, `--plate-hi`) 위에 놓여 어두운 테마에서도 검은 장비가 보이고, 늦게 읽습니다(`loading="lazy"`). 장치를 열거나 닫으면 본문을 맨 위로 스크롤합니다.
- **접히는 묶음:** "Unverified"와 "Unsupported" 제목은 펼치고 접는 버튼(`aria-expanded`, 제목 왼쪽의 꺾쇠)입니다. 접으면 제목 아래에 제조사별 모델 수("iBasso 6 · FiiO 23")가 한 줄로 나오고, 그 줄을 눌러도 펼쳐집니다.
  모델 수는 지금 그 묶음에 있는 모델만 셉니다 (연결되어 "Connected"로 올라간 모델은 빠짐).
  상태는 localStorage `dacctl.unverifiedOpen`, `dacctl.unsupportedOpen`("1"/"0")에 저장하고, 처음에는 Unverified는 펼쳐져 있고 Unsupported는 접혀 있습니다.
  목록은 wasm을 읽은 뒤 만들어지므로, 저장된 상태를 화면에 넣기 전에 적용합니다 (키와 기본값은 `src/prefs.ts`). "Connected"와 "Supported"는 접히지 않습니다.
- **사이드바 접기:** 로고 오른쪽 버튼("Collapse sidebar"/"Expand sidebar")으로 사이드바를 56px 너비의 레일로 접고 폅니다. 레일에는 접기 버튼, 연결된 장비의 사진
  (마우스를 올리거나 키보드로 초점을 주면 오른쪽에 제조사, 이름과 Verified 표시 또는 "Unverified" 꼬리표, 상태, 읽은 펌웨어 버전을 담은 작은 카드가 나오고 Escape로 닫힘.
  같은 내용이 버튼의 접근 가능한 이름이 됨, 예: "BTR25, FiiO, Verified, Simulated"), 아이콘으로 바뀐 "Connect device"와 그 아래 언어 버튼, 테마 버튼만 남고, Supported·Unverified·Unsupported 목록과 다시 읽기·연결 끊기 아이콘은 숨깁니다.
  좁은 화면(760px 이하, 사이드바가 본문 위에 놓임)에서 접으면 같은 버튼들이 한 줄짜리 머리줄이 되고, 풍선 도움말과 장비 카드는 아래로 열립니다.
  접힘 여부는 브라우저 localStorage `dacctl.sidebarCollapsed`("1"/"0")에 저장하고, 처음에는 펼쳐져 있습니다. 여닫을 때 너비가 짧게 바뀌는 효과는 `prefers-reduced-motion`이면 끕니다.
- **테마:** 사이드바 아래 테마 버튼으로 밝은 테마와 어두운 테마를 오갑니다. 아이콘은 바꿀 테마를 보여 줍니다(밝을 때 달, 어두울 때 해).
  고른 적이 없으면 시스템 설정을 따르고, 고르면 localStorage `dacctl.theme`("light"/"dark")에 저장합니다.
  색은 `style.css` 맨 위의 팔레트 하나에서 옵니다: 색마다 `light-dark(밝은 색, 어두운 색)`이고, 고른 테마는 `<html data-theme>`로 `color-scheme`을 고정하므로
  Chrome 기본 컨트롤(select, 슬라이더, 스크롤바)도 같이 바뀝니다. 빌드(lightningcss)는 `light-dark()`를 오래된 Chrome용 변수 조합으로 바꿔 내보내지만 동작은 같습니다.
  세 설정(`data-sidebar`, `data-theme`, `lang`)은 `index.html` `<head>`의 첫 번째 인라인 스크립트가 첫 그리기 전에 적용하므로 새로고침해도 기본값이 잠깐 보이지 않습니다.
  그 뒤는 [`src/shell.ts`](../apps/web/src/shell.ts)가 맡고, 키와 값, 기본 언어를 고르는 규칙은 [`src/prefs.ts`](../apps/web/src/prefs.ts)와 같아야 합니다 (`test/prefs.test.ts`가 인라인 스크립트를 실행해 확인).
- **언어:** 영어와 한국어. **주소가 언어를 정합니다:** `/ko/` 아래는 한국어, 나머지는 영어입니다(`langOfPath`, 아래 "페이지와 주소").
  사이드바 아래 테마 버튼 왼쪽의 언어 링크(`<a hreflang>`) 하나로 같은 페이지의 다른 언어 주소로 갑니다(`/fiio/btr25/` ↔ `/ko/fiio/btr25/`, `?demo=`와 `#`은 그대로). 링크는 바꿀 언어의 국기(영어일 때 태극기, 한국어일 때 미국 국기)를 보여 주고,
  풍선 도움말과 접근 가능한 이름도 바꿀 언어로 씁니다("한국어로 보기"/"View in English", 버튼에 그 언어의 `lang`).
  국기는 이모지가 아니라 `shell.ts`의 인라인 SVG입니다(Windows Chrome은 국기 이모지를 글자 두 개로 보여 줌). 태극기는 국기법 시행령의 비율대로 그립니다:
  태극 지름은 세로의 1/2, 4괘는 대각선 위에서 태극과 지름의 1/4 떨어져 건(왼쪽 위)·곤(오른쪽 아래)·감(오른쪽 위)·리(왼쪽 아래). 미국 국기는 13줄과 왼쪽 위 파란 칸(별은 점으로 줄임)입니다.
  둘 다 3:2이고 밝은 테마에서 흰 부분이 보이도록 옅은 테두리가 있습니다.
  링크를 누르면 고른 언어를 localStorage `dacctl.lang`("en"/"ko")에 저장합니다. **영어 홈(`/`)만** 저장한 언어를 따릅니다: 저장한 언어가, 없으면 브라우저 언어(`navigator.languages`, 없으면 `navigator.language`를 앞에서부터 보고
  처음 나오는 한국어(`ko`, `ko-*`)나 영어, 둘 다 없으면 영어, `preferredLang`)가 한국어이면 `index.html`의 인라인 스크립트가 첫 그리기 전에 `location.replace("/ko/" + 쿼리 + #)`로 보냅니다.
  다른 주소는 어떤 경우에도 보내지 않고, 저장한 것도 한국어 브라우저도 아닌 방문자(검색엔진)는 영어 홈에 그대로 있습니다. 미리 그린 파일의 `<html lang>`이 이미 그 언어이고, 인라인 스크립트도 주소로 같은 값을 넣으며
  (개발 서버와 404.html용), [`src/i18n.ts`](../apps/web/src/i18n.ts)가 시작할 때 `<html lang>`을 한 번 읽어 그 언어로 화면을 만듭니다.
  **바꾸면 다른 언어의 페이지를 새로 불러옵니다.** 모든 화면 조각을 그 자리에서 다시 그리지 않아도 되고, 새로 불러와도 잃는 것이 거의 없기 때문입니다:
  허용한 WebHID 장치는 자동으로 다시 연결해 설정을 읽기만 하고(쓰기 없음), `?demo=`는 시뮬레이터를 그대로 열고, Protocol log는 `sessionStorage`에 남습니다.
  열린 장치의 EQ 패널에 아직 적용하지 않은 편집("Edited, not applied", `EqPanel.hasUnappliedEdits()`)이 있을 때만 지금 언어로 `confirm()`을 띄우고, 취소하면 링크를 따르지 않습니다.
  - **문구:** 화면의 모든 문구는 `i18n.ts`의 메시지 목록 `en`과 `ko`에서 옵니다. `t(key, params)`는 `{name}` 자리를 채우고, 수가 들어가는 문구는 복수형(`one`/`other`, `Intl.PluralRules`)을 고릅니다.
    문장 안에 굵은 글자나 버튼이 있는 문구는 `tNodes()`로 그 자리에 요소를 넣습니다. `ko`는 `en`과 키가 같아야 해서(타입 검사) 빠진 번역은 빌드가 막고,
    `test/i18n.test.ts`가 자리 표시자가 같은지, 한국어가 영어를 그대로 베끼지 않았는지 확인합니다. `index.html`의 고정 문구도 영어를 쓰지 않고 `data-i18n`(글자), `data-i18n-label`(`aria-label`),
    `data-i18n-tip`(풍선 도움말) 키만 두며 `shell.ts`가 시작할 때 채웁니다.
  - **한국어 문체:** 해요체입니다. 버튼과 이름표는 명사형("장치 연결", "장치에 적용", "되돌리기")이고, 용어는 문서와 같게 씁니다(장치, 연결, 적용, 시뮬레이터, 실기기).
  - **두 언어에서 같은 것:** 모델과 제조사 이름, 상태 이름 Verified·Unverified·Unsupported(묶음 제목, 꼬리표, 확인 표시의 풍선 도움말. 둘러싼 문장은 번역),
    Protocol log의 내용(GitHub 보고에 붙여 넣음. 로그를 여닫는 단추와 Copy·Clear는 번역), GitHub 장비 보고 양식. 브라우저가 돌려주는 오류 문구(WebHID의 `DOMException`)도 그대로 붙습니다.
    러너의 오류(`SessionError`: 연결 끊김, 응답 없음)는 로그에는 영어로, 알림에는 지금 언어로 씁니다.
  - **코어의 문구:** 코어는 설정 이름, 선택지 이름, 지원하지 않는 모델의 요약과 이유를 영어로만 줍니다. 코어 문자열은 바꾸지 않고
    웹의 [`src/core-text.ts`](../apps/web/src/core-text.ts)가 안정된 키로 옮깁니다: 설정은 `SettingSpec.key`(모델마다 영어 이름이 다른 키는 영어 이름별로),
    선택지는 `Choice.key`(한 설정에만 다른 말이 필요하면 `<설정 키>.<선택지 키>`), 지원하지 않는 모델은 같은 이유를 가진 모델끼리 같은 영어 `summary`별로,
    번역한 영어 `reason`을 함께 적어 코어의 이유가 바뀌면 다시 번역할 때까지 영어로 보입니다. 코어 경고(`Update::Warning`)는 알려진 문장만 옮깁니다. 번역이 없으면 코어의 영어를 그대로 씁니다.
    **이름은 옮기지 않습니다:** `NAMED_CHOICES`의 설정(디지털 필터, DSD 필터, DAC 모드, PCM 트림, EQ 프리셋)의 선택지는 제조사가 붙인 이름, 모드 부호, dB 값이라 두 언어에서 같고
    ("FAST-LL", "NOS", "Phase-compensated Fast (D1)", "USER1", "Rock"), 코어의 공식 EQ 프리셋 이름("Balanced")과 EQ 필터의 짧은 이름(PK, LS…)도 같습니다.
    낮음·높음, 켬·끔, 시간, 색, 언어 같은 보통 낱말과 EQ 필터 종류의 긴 이름(피킹, 로우 셸프…)은 옮깁니다.
    `test/core-text.test.ts`가 wasm의 `models()`와 `unsupportedModels()`에 있는 모든 설정, 선택지, 지원하지 않는 모델을 훑어 한국어가 없으면 실패합니다.
  - **조판:** 한국어(`:lang(ko)`)는 낱말 안에서 줄을 바꾸지 않고(`word-break: keep-all`), 대문자로 넓게 띄운 작은 이름표의 자간을 줄입니다.
    선택지를 단추로 둘지 메뉴로 둘지(`controls.ts`)는 설정이 두 언어에서 같은 모양이 되도록 코어의 영어 이름 길이로 정합니다.
- **파비콘:** `public/favicon.svg`(파란 타일 위 EQ 슬라이더 셋)와 이것을 헤드리스 Chrome으로 그린 `public/favicon-32.png`(SVG 파비콘을 쓰지 않는 Safari용), `public/apple-touch-icon.png`(180px, 모서리까지 채운 정사각형)입니다. SVG를 바꾸면 PNG도 다시 그립니다.
- **제품 사진:** `src/assets/devices/<brand>/<model>.webp`가 모델 id `<brand>.<model>`의 사진입니다. `src/devices.ts`가 `import.meta.glob`으로 모두 읽으므로 사진만 넣으면 됩니다.
  원본 주소는 제조사 폴더의 `README.md`에 적습니다.
- **장치 선택:** "Connect device"의 `requestDevice` 필터는 `hidFilters()`입니다: 모델들의 VID 전체(여러 브랜드가 같이 쓰는 VID는 모델의 PID만)와 `nameFilters`(FiiO는 공식 웹앱의 필터에서 부트로더·복구 장치를 뺀 것). 모델 페이지나 카드의 Connect, 그리고 장치가 열려 있을 때 사이드바에서 다른 모델을 누르면
  이미 허용한 그 모델의 장치를 바로 열고, 없으면 그 모델의 VID·PID와 `nameFilters`로 거른 선택 창을 띄웁니다 (열린 장치는 다른 장치를 고른 뒤에 닫음).
  고른 장치들 중 코어가 식별하는 첫 장치를 열되, 출력 리포트가 있는 인터페이스를 우선합니다.
  한 번 허용한 장치는 페이지를 다시 열거나 다시 꽂으면 자동으로 연결합니다.
- **연결할 수 없는 환경:** [`src/support.ts`](../apps/web/src/support.ts)의 `hidBlocker()`가 WebHID를 쓸 수 없는 이유를 이 순서로 정합니다.
  `insecure`(보안 컨텍스트가 아님, 곧 HTTPS도 `localhost`도 아님. Chrome은 이때 `navigator.hid`도 숨기므로 맨 먼저 봄),
  `unsupported`(`navigator.hid`가 없음: Firefox, Safari, iPhone·iPad의 브라우저),
  `unsupportedAndroid`(Android에서 `navigator.hid`가 없음. 문구만 달라서, Android에서는 Android 17 이상의 Chrome 158 이상이 필요하다고 말함. 아래 "전송 방식별 플랫폼 지원"),
  `blocked`(권한 정책이 `hid`를 막음: `allow="hid"` 없이 다른 출처의 iframe에 들어간 경우. `document.permissionsPolicy`, 없으면 `document.featurePolicy`로 확인).
  지원 여부는 기능 검사로만 정합니다. 플랫폼 정보([`src/platform.ts`](../apps/web/src/platform.ts): `navigator.userAgentData`의 브랜드, 플랫폼, `mobile`과
  `getHighEntropyValues(["platformVersion", "fullVersionList"])`, 없으면 `navigator.userAgent`)는 문구를 고르고 Protocol log에 적는 데만 씁니다.
  버전 번호를 보고 막거나 시도를 건너뛰지 않으며, 사용 통계(`track()`)로 보내지 않습니다. 문구는 같은 파일의 `hidBlockerText(reason)`이 `i18n.ts`의 메시지(`blocker.*`)로 만듭니다.
  이때 "Connect device"는 `disabled`가 아니라 `aria-disabled="true"`로 흐리게 보이지만 눌립니다. Connect를 누르거나 목록에서 장비를 누를 때마다
  본문 맨 위 알림(`#notice`, `role="alert"`)에 이유와 시뮬레이터 안내를 보여 줍니다. 같은 알림이 이미 떠 있으면 알림이 화면에 다 보이게 스크롤한 뒤 잠깐 강조하고
  (`prefers-reduced-motion`이면 강조와 부드러운 스크롤 없음), 화면 낭독기가 다시 읽도록 문구 끝에 줄바꿈 없는 공백(U+00A0)을 번갈아 붙였다 뗍니다.
  Connect의 접근 가능한 이름과 레일의 풍선 도움말에도 이유가 붙습니다(예: "Connect device: not available in this browser").
  처음 화면에서는 경고를 띄우지 않습니다. 시작 화면의 소개 문단을 이유를 설명하는 한 문장(`hidBlockerText(…).intro`)으로 바꾸고,
  소개와 Verified 카드의 Connect도 `aria-disabled="true"`로 흐리게 보이며(그 문장이 `aria-describedby`) 누르면 같은 알림을 띄웁니다.
  Unverified 타일은 사이드바 목록처럼 그대로 보이고, 누르면 알림을 띄웁니다.
  시뮬레이터(`?demo=`, 시작 화면의 "Try simulator", 시뮬레이터 중 목록에서 다른 시뮬레이터로 바꾸기)는 그대로 됩니다.
  WebHID가 있는 브라우저에서 `requestDevice`나 `getDevices`가 `SecurityError`로 거부되면(위 검사가 놓친 권한 정책) 오류 문구 대신 `blocked` 안내를 보여 줍니다.
  그 밖의 오류는 브라우저의 오류 문구를 붙여 알립니다: `requestDevice`는 "Could not open the device picker: …", `getDevices`와 예상하지 못한 오류는 "Could not connect: …".
- **연결 시도가 말없이 끝나지 않게:** 사용자가 시작한 연결 시도(사이드바의 "Connect device", 시작 화면과 모델 페이지·카드의 Connect, 장치가 열려 있을 때 사이드바의 다른 모델)는
  장치가 열리거나, 알림이 뜨거나, 적어도 Protocol log에 줄이 남습니다. 모든 거부를 잡으므로 처리되지 않은 rejection이 없습니다.
  그 알림은 WebHID가 없을 때의 알림처럼 화면에 다 보이게 스크롤하고 같은 알림이면 다시 강조합니다(`answerAttempt`). 좁은 화면에서는 알림이 사이드바 아래에 있어 누른 버튼에서 안 보일 수 있기 때문입니다.
  선택 창이 돌려준 장치가 지원 모델이 아닐 때와, 고른 장치를 열지 못했을 때의 알림도 같습니다.
  - **Protocol log:** 페이지를 연 뒤 첫 시도 앞에 환경 한 줄(`environment: Google Chrome 158.0.7400.50 on Android 16.0.0 (mobile)`. Client Hints가 없으면 `environment: userAgent "…"`),
    그리고 단계마다 한 줄을 영어로 적습니다: 시도(`connect FiiO BTR25`, `connect any supported device`, WebHID를 쓸 수 없으면 그 이유), `getDevices: 1 granted device`,
    `requestDevice: picker with 3 filters`, 선택 창의 결과와 걸린 시간(`requestDevice: no device chosen (after 1043 ms)`,
    `requestDevice: 1 device chosen (after 3120 ms): "FIIO BTR25" (VID 0x2972, PID 0x0095)`, 선택 창이 열리지 않았으면 `requestDevice: no device chosen (after 2 ms): no picker opened`),
    오류는 `DOMException` 이름과 함께(`getDevices failed: NotSupportedError: …`, `requestDevice failed (after 2 ms): …`), 열지 못한 장치(`could not open …`). 이 줄들은 이 브라우저 안에만 있고 어디로도 보내지 않습니다.
  - **장치 없이 돌아온 선택 창:** `requestDevice()`에 걸린 시간을 재서 둘을 가릅니다. 기준은 `PICKER_MIN_MS`(250 ms) 하나입니다.
    - **250 ms보다 빨리 빈 목록:** 선택 창이 열리지 않은 것입니다. 사람이 그보다 빨리 창을 열고 닫을 수는 없습니다(Galaxy Z Fold7에서 2~3 ms, 아래 "전송 방식별 플랫폼 지원").
      어느 플랫폼에서나 브라우저가 장치 선택 창을 열지 않았다고 분명히 알립니다. 컴퓨터에서는 사이트 설정의 "HID 기기"(HID devices)나 브라우저 정책이 막고 있을 수 있다고 덧붙이고,
      Android(`Platform.android`)에서는 "Android에서 WebHID는 Android 17 이상의 Chrome 158 이상이 필요하고, 아직 모든 휴대폰에서 되지는 않을 수 있다"와 알 수 있으면 이 휴대폰의 버전("이 휴대폰: Android 17, Chrome 158")을 붙입니다.
    - **250 ms 이상 걸린 빈 목록:** 사용자가 창을 닫은 것이므로 Android를 포함해 어디서나 알림 없이 로그 한 줄만 남깁니다.
    - Android에서 `getDevices`나 `requestDevice`가 거부될 때(`SecurityError` 말고)는 브라우저의 오류 문구 뒤에 같은 Android 안내를 붙입니다.
      버전이 조건을 넘어도 문구는 같고, 시도는 늘 그대로 합니다.
    문구는 [`src/connect-text.ts`](../apps/web/src/connect-text.ts)(`PICKER_MIN_MS`, `noDeviceNotice`, `connectErrorNotice`, 로그 줄)에 있고 `test/connect-text.test.ts`가 확인합니다.
  - **페이지를 열 때 다시 연결:** 이미 허용한 장치가 있을 때만 로그에 남기고(`reconnect: …`), `getDevices`가 거부되면 로그에만 적습니다. 처음 화면에서는 알림을 띄우지 않고, 사용자가 연결을 시도할 때 설명합니다.
- **시뮬레이터:** `?demo=<모델 id>`(예: `?demo=ibasso.dc-tonfa`)로 열면 장치 없이 UI를 볼 수 있습니다. 앱의 링크는 모델 페이지에 붙여 씁니다(`/ibasso/dc-tonfa/?demo=tonfa`). 어느 주소에 붙여도 되고, 예전 링크(`/?demo=tonfa`)와 줄임 이름
  `?demo=tonfa`, `?demo=elite`, `?demo=octave`, `?demo=btr25`도 됩니다. 시뮬레이터 중에 사이드바에서 다른 모델을 누르면 그 모델의 시뮬레이터 주소로 갑니다.
  `?demo=` 주소는 `noindex`이고 canonical이 그 모델의 페이지라 검색 결과에 따로 올라가지 않습니다 (`router.ts`. 링크에는 `rel="nofollow"`).
  시뮬레이터는 [`src/mocks/`](../apps/web/src/mocks/)에 있습니다: 제조사마다 모듈 하나(`ibasso.ts`, `nicehck.ts`, `fiio.ts`, `topping.ts`, `tanchjim.ts`, `moondrop.ts`, `fosi.ts`, `shanling.ts`)가 모델 id별로 등록하고
  (iBasso의 리포트 `0x4B` 모델은 `ibasso-hid64.ts`에 두고 `ibasso.ts`가 합침),
  여러 제조사가 쓰는 프로토콜의 시뮬레이터는 따로 둡니다(`walkplay.ts`. TANCHJIM TTGK 장비는 `tanchjim-ttgk.ts`). `index.ts`는 모으기만 합니다. 시작 화면은 모든 모델에 시뮬레이터 링크를 둡니다.
  시뮬레이터는 프로토콜 문서에 적힌 응답(실기기에서 잡은 응답 바이트 포함)대로만 답하므로, 실기기 동작의 근거가 되지 않습니다.
- **EQ 편집기:** 응답 곡선, 세로 슬라이더(게인과 Q, Q는 로그 눈금) 또는 표 보기, 전체 게인(Global Gain).
  밴드와 전체 게인의 편집은 "Apply to device"를 누를 때만 장치에 씁니다 (EQ 적용은 장치 플래시에 저장되기 때문). 공식 편집기가 편집하는 대로 쓰는 장비(TOPPING)는 아래와 같이 다릅니다. EQ 밖의 설정은 바꾸는 즉시 씁니다.
  공식 프리셋은 코어(`EqSpec.presets`)에서 오고, 사용자 프리셋은 브라우저 localStorage(`dacctl.eqPresets.<model id>`)에 저장하며 JSON 파일로 내보내고 가져올 수 있습니다.
  장치에 저장된 프리셋 번호(`Eq.preset`)로 지금 어떤 프리셋인지 판단합니다. 사용자 프리셋은 공식 도구처럼 32부터 번호를 받습니다.
- **장치가 프리셋을 갖는 EQ (FiiO, iBasso HID64, MOONDROP FREEDSP):** `EqSpec.devicePresets`가 있으면 EQ 패널 머리에 EQ 스위치(`eq_enabled`, 그 설정이 있는 모델만)와 장치 프리셋 선택(`eq_preset`)이 오고,
  브라우저 프리셋 목록은 없습니다. 스위치와 프리셋 선택은 다른 설정처럼 바꾸는 즉시 장치에 씁니다(`setSetting`). 편집은 EQ가 켜져 있고 `devicePresets.editable`의 프리셋(USER1~10 등)일 때만 되고,
  "Apply to device"는 선택된 프리셋에 씁니다 (BTR25는 이것만으로 장치에 남아 별도 저장 버튼이 없고, 저장 명령이 필요한 모델은 드라이버가 Apply의 마지막에 보냄). 밴드마다 필터 종류(`EqSpec.filterTypes`)를 고를 수 있습니다.
  프리셋을 고른 뒤에는 드라이버의 `eq()`를 다시 보여 줍니다. 고른 뒤 다시 읽지 않는 장비(TOPPING: 연결할 때 받은 설정 목록에서 바로 보여 줌)도 패널이 새 프리셋의 값을 보이게 하려는 것입니다.
  스위치가 없는 모델은 EQ를 켜진 것으로 보고, 드라이버가 `eq_enabled` 0을 보고하면 "The EQ is off on the device."를 보여 주며 편집을 막습니다.
  Apply 뒤 장치에서 다시 읽은 값이 보낸 값(장치 해상도로 반올림)과 다르면 패널이 알립니다. 드라이버의 경고(`Update::Warning`, 예: 밴드 수가 모델과 다름)는 알림과 로그로 보여 줍니다.
  내장 프리셋의 값을 읽을 수 없는 장비(iBasso HID64)는 그 프리셋이 선택됐거나 EQ가 꺼져 있으면 드라이버의 `eq()`가 비어 있고, 바뀔 때마다 `Update::Eq`로 알립니다.
  그때 패널은 "Reading…" 대신 "On the device: <프리셋>"(꺼져 있으면 "EQ off")과 읽기 전용 안내를 보여 줍니다.
  안내에 나오는 편집할 수 있는 프리셋 이름("USER1–USER10")은 `editable` 선택지의 라벨에서 만듭니다.
- **편집하는 대로 쓰는 EQ (TOPPING 공식 PEQ 편집기, `Driver::eq_editing().live`):** "Apply"와 "Revert"가 없고, 밴드와 전체 게인을 바꾸는 대로 장치에 씁니다.
  패널은 드라이버의 두 채널 EQ(`stereo_eq`)를 사본으로 들고 편집을 바로 반영하고, 쓰기는 `LiveEqWriter`가 공식 편집기의 시간으로 냅니다:
  슬라이더를 끄는 동안은 최신 값 하나를 앞 흐름이 시작하고 `drag_ms` 뒤에, 바꾼 값은 채널·밴드별로 모아(값을 바꾸면 그 밴드를 켬) 마지막 변경 `settle_ms` 뒤에 한꺼번에,
  마지막으로 쓴 값 `refresh_ms` 뒤에 드라이버의 읽기, 마지막 변경 `save_ms` 뒤에 프리셋 전체 저장(`save_eq(false)`, 플래시)을 보냅니다. 프리셋을 바꾸거나 장치를 닫을 때는 남은 것을 보내고 선택을 앞에 둔 저장(`save_eq(true)`)을 합니다(`EqPanel.flush()`).
  전체 게인은 바꾸는 즉시 보내되, 앞 쓰기가 끝나지 않았으면 마지막 값 하나만 남깁니다. 모든 쓰기는 세션의 큐로 나갑니다(`Session.perform`).
  `channels`이면 "L+R / L / R" 전환이 나오고(서로 다른 채널을 하나로 합칠 때는 공식 문구로 묻고 왼쪽을 오른쪽에 복사), `band_switches`면 밴드마다 켬/끔 상자가 나오며(꺼진 밴드는 곡선에서 평평),
  `clipping_warning`이면 보이는 채널의 곡선이 0 dB를 넘을 때 공식 경고를 띄웁니다. "Flat"은 공식 초기화("Reset", 묻고 저장)가 됩니다. `eq_unavailable()`의 이유가 있으면 편집을 막고 안내에 보입니다.
  지울 수 있는 장비(`deletes_eq_presets`)는 툴바에 "Delete config"가 나오고 먼저 묻습니다. 프로토콜은 [TOPPING HID](protocols/topping/hid.md#peq-편집기).
- **프로토콜 로그:** 본문 왼쪽 아래 "Protocol log (줄 수)"를 누르면 보내고 받은 모든 프레임이 위로 펼쳐집니다. Copy·Clear는 펼쳤을 때만 보입니다.
  실기기 검증(L3) 기록에 씁니다. 연결 과정의 단계와 첫 시도 앞의 환경 줄(브라우저와 플랫폼, 버전)도 적습니다(위 "연결 시도가 말없이 끝나지 않게").
  로그는 탭의 `sessionStorage`에 저장되므로 새로고침하거나 다시 연결해도 남습니다 (최근 1000줄).
- **다시 읽기와 연결 끊기:** 사이드바의 연결된 장비 오른쪽에 아이콘으로 있습니다. 새로고침 아이콘("Re-read settings")은 연결을 유지한 채 초기 조회를 다시 보냅니다. 쓰기 뒤 장치 값을 확인할 때 씁니다.
- **페이지와 주소 (검색엔진):** 홈, 제조사, 지원 모델마다 주소가 있고, 빌드가 각 주소의 HTML 파일을 미리 그려 둡니다. "FiiO BTR25 web control", "FiiO 웹 드라이버" 같은 검색에 맞는 페이지가 있게 하려는 것입니다.
  - **주소** ([`src/routes.ts`](../apps/web/src/routes.ts)): 영어 `/`, `/<brand>/`, `/<brand>/<model>/`, 한국어는 같은 것을 `/ko/` 아래에. `<brand>`와 `<model>`은 모델 id의 두 반쪽(`fiio.btr25` → `/fiio/btr25/`)이라
    id만큼 안정됩니다. 모든 페이지는 코어의 `models()`와 `unsupportedModels()`에서 만들어지므로 모델이나 제조사를 더하면 페이지도 생깁니다(목록을 손으로 쓰지 않음).
    지원하지 않는 모델은 따로 페이지가 없고 제조사 페이지에 이유와 함께 나옵니다. 지원 모델이 없는 제조사(JCally)도 이유를 적은 제조사 페이지가 있습니다.
  - **보이는 내용** ([`src/pages.ts`](../apps/web/src/pages.ts), 홈은 `start.ts`): 모델 페이지는 이동 경로, 사진(alt "FiiO BTR25"), "FiiO BTR25 web control"("… 웹 컨트롤") 제목과 Verified/Unverified,
    한 문단 소개(PC·Mac의 Chrome·Edge, 별도 드라이버나 앱 설치 없음), Connect와 시뮬레이터, 바꿀 수 있는 것 전부(코어의 설정 정의와 EqSpec으로 만든 표: PEQ 밴드·범위·필터 종류, 전체 게인, 설정마다 값),
    검증 상태(Unverified는 공식 앱 프로토콜로 만들었고 실기기로 확인하지 않았다는 말과 보고 링크), 필요한 것, 질문(드라이버가 아니라는 것, 휴대폰·Safari·Firefox, 공식 앱인지), 같은 제조사의 다른 모델,
    "비공식, 제휴 없음" 문장입니다. 이름이 그렇게 생긴 모델은 다른 표기도 적습니다("DC-Tonfa" → "DC Tonfa", "DX5 II" → "DX5II").
    제조사 페이지는 홈과 같은 카드·타일, 지원하지 않는 모델과 이유, 질문, 다른 제조사 링크입니다. 숨긴 글자나 검색엔진에만 보이는 글은 쓰지 않습니다(스팸 신호).
    한국어 페이지는 제조사를 국내에서 쓰는 표기와 같이 씁니다("FiiO(피오)", "MOONDROP(수월우)"): [`src/brands.ts`](../apps/web/src/brands.ts)의 `BRAND_INFO`(제조사 id별 한국어 표기와 출처, 공식 앱 이름). 없는 제조사는 라틴 이름만.
    "드라이버"는 정직하게 씁니다: 이 장비들은 OS에 들어 있는 USB 오디오 드라이버로 소리를 내고, DACctl은 드라이버가 아니라 설정을 바꾸는 웹 앱이라고 적습니다.
  - **미리 그리기:** `pnpm build`의 마지막 단계 [`scripts/prerender.ts`](../apps/web/scripts/prerender.ts)가 네트워크와 브라우저 없이(CI의 Node 24) 앱 모듈을 Vite로 불러
    [`src/static-site.ts`](../apps/web/src/static-site.ts)의 `generateSite()`로 빌드된 `dist/index.html`을 틀 삼아 모든 페이지를 씁니다: `dist/<brand>/<model>/index.html` 등 두 언어 전부,
    `404.html`(GitHub Pages가 없는 주소에 보여 줌, `noindex`), `sitemap.xml`, `robots.txt`. 페이지마다 `<html lang>`, 제목, 셸의 고정 문구(`data-i18n`), 로고와 언어 링크, 본문 `#page`의 화면이 들어가므로
    JavaScript 없이도 읽힙니다. 제품 사진 주소는 Vite 매니페스트에서 읽고(`build.manifest`, 읽은 뒤 지움), 사진은 og:image로 쓰도록 작아도 인라인하지 않습니다(`assetsInlineLimit`).
    사이트맵의 `lastmod`는 마지막 커밋 날짜입니다. 자산 주소는 루트 기준(`base: "/"`)이라 어느 깊이의 페이지와 404.html에서도 맞습니다.
  - **브라우저에서** ([`src/router.ts`](../apps/web/src/router.ts)): `#page`의 `data-route`가 지금 주소와 같으면 미리 그린 화면을 그대로 두고 버튼만 붙입니다(`hydratePage`, 깜빡임 없음).
    다르면(개발 서버, 다른 언어의 404) 같은 함수로 그립니다. 같은 언어의 페이지 링크는 새로 불러오지 않고 그 자리에서 그리고 주소(`pushState`), 제목, 메타데이터, 언어 링크를 바꾸며 새 제목(h1)에 초점을 줍니다.
    다른 언어, `?demo=`, 바깥 링크, 보조 키를 누른 클릭은 보통대로 엽니다. 장치가 열려 있으면 본문은 장치 화면이고 제목은 "FiiO BTR25 · DACctl"입니다.
  - **메타데이터** ([`src/seo.ts`](../apps/web/src/seo.ts)): 페이지마다 다른 제목과 설명(두 언어), canonical(절대 주소), `hreflang` en/ko/x-default, Open Graph와 Twitter 카드(모델 페이지는 제품 사진, 홈은 앱 아이콘),
    JSON-LD(홈은 `WebSite`와 `WebApplication`: 무료, WebHID가 필요한 브라우저, OS 목록. 제조사·모델 페이지는 `BreadcrumbList`). `meta keywords`는 쓰지 않습니다.
    검색엔진 소유 확인 토큰(Google Search Console, 네이버 서치어드바이저, Bing)은 [`src/site-config.ts`](../apps/web/src/site-config.ts)의 `SITE_VERIFICATION`에 넣으면 모든 페이지에 들어가고, 비어 있으면 빠집니다.
  - `test/site.test.ts`가 주소의 안정성과 중복, 페이지마다 언어·제목·설명·canonical·hreflang, 사이트맵이 페이지와 같은지, JavaScript 없이 모델 페이지에 제목과 설정 목록이 있는지 확인합니다.
- **배포:** `main`에 푸시하면 `.github/workflows/pages.yml`이 `cargo test`, 웹 테스트, 빌드를 거쳐 `dist/`를 GitHub Pages에 올립니다.
  주소는 https://dac.leejaeyoung.org 입니다 (저장소 Pages 설정의 사용자 도메인, DNS는 Cloudflare의 CNAME `dac` → `jeyraof.github.io`).
  WebHID는 HTTPS에서만 동작하므로 Pages의 "Enforce HTTPS"를 켜 둡니다. 워크플로의 `wasm-bindgen` CLI 버전은 `Cargo.lock`에서 읽습니다.
  방문 통계: `index.html` `<head>`의 두 번째 인라인 스크립트가 `location.hostname`이 `dac.leejaeyoung.org`일 때만 Google Tag Manager(`GTM-WXPJJ742`)를 불러옵니다. 개발 서버, `vite preview`, 테스트에서는 아무것도 하지 않습니다 (`test/gtm.test.ts`).
  사용 통계: [`src/analytics.ts`](../apps/web/src/analytics.ts)의 `track()`이 장비 연결, 미지원 장비 선택, 시뮬레이터 시작을 `dataLayer`에 넣습니다 (`dataLayer`가 없는 주소에서는 아무것도 하지 않음). 이벤트와 GTM·GA4 설정은 [`docs/analytics.md`](analytics.md).

## 전송 방식별 플랫폼 지원

장비가 쓰는 전송 방식에 따라 어느 플랫폼에서 무엇을 만들 수 있는지가 정해집니다.

| 전송 | Chrome (PC) | Chrome (Android) | 데스크톱 네이티브 | Android 앱 | iOS 앱 |
| --- | --- | --- | --- | --- | --- |
| USB HID | ✅ WebHID | ⚠️ WebHID: Chrome 158 이상, Android 17 이상. Galaxy Z Fold7(Android 17, Chrome 158)에서는 선택 창이 열리지 않음 (실기기 확인, 아래 참고) | ✅ hidapi | ✅ `UsbManager` | ❌ (아래 참고) |
| BLE GATT | ✅ Web Bluetooth (OS별 차이 확인 필요) | ✅ Web Bluetooth | ✅ btleplug | ✅ | ✅ CoreBluetooth |
| USB 벤더 전송 (control/bulk) | ✅ WebUSB | ✅ WebUSB | ✅ rusb | ✅ `UsbManager` | ❌ |

알아 둘 제약:

- **iOS에서는 일반 앱이 USB HID 장치(DC-Tonfa, DC-Elite 같은 USB 동글)에 직접 접근할 수 없습니다.**
  External Accessory는 MFi 인증 장비 전용이고, DriverKit은 M 시리즈 iPad에서 Apple의 별도 entitlement가 있어야 합니다.
  그래서 iOS 앱은 BLE 장비에서만 현실적인 선택지입니다. 공식 iBasso 앱이 iOS판이 없는 것도 같은 이유로 보입니다.
- **Android Chrome의 WebHID는 Chrome 158 이상, Android 17(API 레벨 37) 이상에서만 있습니다.**
  출처: Chrome 158 릴리스 노트(chromestatus.com/release-notes/158, 2026-11). 데스크톱과 같은 API를 그대로 열고, Android 17의 새 OS 기능에 기대며,
  USB와 Bluetooth HID를 모두 다루고, WebView는 지원하지 않는다고 적혀 있습니다.
  그보다 낮은 Android나 Chrome에서 `navigator.hid`가 아예 없는지, 있지만 `getDevices()`·`requestDevice()`가 거부하거나 빈 목록을 돌려주는지는 출처가 없습니다.
  웹앱은 어느 쪽이든 기능 검사대로 시도하고, 실패하면 이 조건을 알립니다(위 "연결 시도가 말없이 끝나지 않게").
  - **실기기 확인 (2026-12-07): 이 휴대폰에서는 WebHID가 동작하지 않습니다.** 조건을 맞춘 휴대폰에서도 선택 창이 열리지 않았습니다.
    - 휴대폰: Samsung Galaxy Z Fold7 (SM-F966N), Android 17.0.0, Chrome 158.0.8127.107. 장비: FiiO BTR25를 USB로 연결.
    - `chrome://flags`의 "WebHID on Android": Default로 한 번, Enabled로 바꾸고 Chrome을 다시 시작해 한 번. 결과는 같았습니다.
    - Chrome 사이트 설정: "HID 기기"와 USB 모두 "우선 확인"(막지 않음).
    - `"hid" in navigator`는 `true`, 권한 정책도 `hid`를 허용합니다. `getDevices()`는 `[]`.
    - `requestDevice()`는 선택 창 없이 2~3 ms 만에 `[]`를 돌려줍니다. 필터가 `[]`, `[{vendorId: 0x2972}]`, `[{vendorId: 0x2972, productId: 0x0095}]`일 때 모두 같습니다.
      웹앱의 Protocol log(BTR25 페이지)에도 `getDevices: 0 granted devices`, `requestDevice: picker with 1 filter`, `requestDevice: no device chosen`이 같은 밀리초에 찍혔습니다.
    - `chrome://device-log`에는 `USBUser: USB device added: vendor=10610 "FIIO", product=149 "FIIO BTR25"` 한 줄뿐이고 HID 항목은 없습니다.
    - WebUSB 선택 창(`navigator.usb.requestDevice({filters: []})`)은 열리고 "FIIO BTR25"(VID 0x2972, PID 0x0095)가 보입니다.
      인터페이스 0은 클래스 0x03(HID), 인터페이스 1과 2는 클래스 0x01(오디오, 서브클래스 1과 2, 프로토콜 0x20)입니다. Chrome의 WebUSB는 HID와 오디오 인터페이스를 페이지가 쓰지 못하게 막으므로 이 길로도 쓸 수 없습니다.
    - 결론: 이 휴대폰에서 Chrome의 USB 층은 BTR25를 보지만 WebHID 층은 장치를 내놓지 않고, 선택 창도 열지 않습니다. 웹앱이 고칠 수 있는 문제가 아닙니다.
      웹앱은 이 경우(빈 목록이 `PICKER_MIN_MS`보다 빨리 옴)를 알아보고 선택 창이 열리지 않았다고 알립니다.
  - 검증 상태: 실기기 확인 (위 휴대폰 한 대, 동작하지 않음). Android에서 WebHID로 장비를 연결해 본 적은 아직 없습니다.
- **WebUSB는 여전히 HID 인터페이스에 접근할 수 없게 막혀 있습니다.** 그래서 Android 17이나 Chrome 158보다 낮은 Android에서 USB HID 장비를 쓰려면 네이티브 앱이 필요합니다.
- WebHID와 Web Bluetooth는 HTTPS(또는 `localhost`)에서만 동작하고, 장치 선택 창은 사용자 동작(클릭)으로만 열 수 있습니다.

## 장비 지원 단계

| 단계 | 의미 |
| --- | --- |
| L0 조사 | 공식 앱/웹앱, 커뮤니티 자료 수집 중 |
| L1 문서화 | `docs/protocols/<vendor>/`에 프로토콜 문서 작성 |
| L2 구현 | `dacctl-core`에 드라이버 구현, 공식 앱 프레임 기준 테스트 통과. 웹앱에서 **Unverified** (`verified: false`) |
| L3 실기기 검증 | dacctl 구현으로 실제 장비를 읽고 쓰는 것까지 확인. 웹앱에서 **Verified** (`verified: true`) |

L2에서 L3로 올리는 절차는 [새 장비 추가 안내서](adding-a-device.md#verified와-unverified)에 있습니다.

## 새 장비 추가 절차

[새 장비 추가 안내서](adding-a-device.md)를 따릅니다. 요약하면 이렇습니다.

1. **조사 (L0).** 공식 웹앱의 JS가 가장 좋은 자료입니다 (제조사 구현). 없으면 Android APK, 커뮤니티 구현은 교차 확인용입니다.
   전송 방식과 장치 식별 정보부터 확정합니다. 분석용 사본은 저장소 밖에 둡니다.
2. **문서화 (L1).** 공통 프로토콜과 모델 문서로 나눠 쓰고, 모든 사실에 출처와 검증 상태를 적습니다.
3. **구현 (L2).** 제조사 폴더(`devices/<brand>/`)에 모델을 추가하고 그 `mod.rs`의 `MODELS`에 등록합니다 (`verified: false`).
   테스트 기대값은 공식 앱 프레임과 실기기 바이트를 그대로 씁니다. 웹에는 제조사 시뮬레이터 모듈(`src/mocks/<brand>.ts`)에 시뮬레이터(`?demo=<모델 id>`)를 추가합니다.
4. **검증 (L3).** 사용자와 한 단계씩 진행합니다: 조회 → 되돌리기 쉬운 쓰기 → 저장 확인 → 효과 확인 → 공식 앱과 교차 확인. 확인되면 `verified: true`로 바꿉니다.

## 다음 대상

지금 예정된 장비는 없습니다. 새 장비는 [새 장비 추가 안내서](adding-a-device.md)를 따라 L0 조사부터 시작합니다.
