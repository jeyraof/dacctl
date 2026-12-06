# Fosi Audio XMOS HID 프로토콜

Fosi Audio의 공식 웹앱 Fosi Audio Control Center가 DS3, ZH3, ZH1, C1, C3를 제어하는 HID 프로토콜입니다.
프레임은 모두 `0x77`로 시작하는 63바이트 출력 리포트 `0x01`이고, 장치는 같은 모양의 **기능(feature) 리포트 `0x01`** 로 답합니다.
dacctl은 지금 DS3만 구현했습니다 ([DS3 문서](ds3.md)). 다른 모델은 같은 프레임을 쓰므로 나중에 코어의 `Profile`과 작은 모델 파일로 추가합니다.

코어: [`crates/dacctl-core/src/devices/fosi/hid.rs`](../../../crates/dacctl-core/src/devices/fosi/hid.rs) (`FosiDriver`, 모델별 `Profile`).

## 요약

| 항목 | 값 |
| --- | --- |
| 전송 | USB HID. 출력 리포트 `0x01`(63바이트)로 보내고, 기능 리포트 `0x01`을 읽어 응답을 받음. 같은 모양의 입력 리포트 `0x01`도 옴 |
| 프레임 | `77 <명령> <데이터…>`, 나머지는 `00`으로 채워 63바이트 |
| 응답 매칭 | 응답 `byte0` = `77`, `byte1` = 명령. EQ 모드·밴드는 모드·밴드 번호까지 |
| VID | DS3 `0x152A` (TOPPING과 같은 VID). C1·C3 일부는 `0x152B` |
| 식별 | 공식 웹앱은 product string을 먼저 보고, 맞는 이름이 없을 때만 PID로 모델을 정함 (DS3 UAC 2.0과 ZH3가 PID `0x889B`를 같이 씀) |
| 단계 | DS3 **L2 (Unverified)**. 나머지 모델은 L0 (이 문서에 명령 표만 정리) |

## 출처와 검증 상태

| 출처 | 내용 | 신뢰도 |
| --- | --- | --- |
| 공식 웹앱 [Fosi Audio Control Center](https://cc.fosiaudio.com/) (번들 `index-BFhAKBy3.js`, 지연 로드 화면 `C1View-*`, `CSeriesAgentView-*`, `DongleView-*`, `Zh3View-*`. `index.html` Last-Modified 2026-12-04, 2026-12-07 내려받음) | 장치 표와 식별 규칙, 명령 표 다섯 개(DS3·ZH3·ZH1·C1·C3), 프레임 생성(`buildPacket`)과 응답 파서(`parseInputReport`), DS3 화면의 연결 순서·컨트롤·범위 | 높음 (제조사 구현). 정적 분석만 함 |
| [devicePEQ](https://github.com/jeromeof/devicePEQ) `fosiAudioUsbHidHandler.js`, `usbDeviceConfig.js` (0BSD, 커밋 `f4630d2`, 2026-11-27) | 같은 프레임, 필터 종류 코드, 밴드 수 규칙에 대한 설명 | 중간 (커뮤니티). 공식 앱과 다른 점은 아래 "미해결 항목" |
| devicePEQ 캡처 `tests/captures/fosi_audio_ds3.json` (2026-05-03, product string "Fosi Audio DS3", PID `0x889B`) | 실제 DS3의 기능 리포트 응답 바이트 (Custom1의 밴드 0~9). 응답 앞에 리포트 ID `01`이 붙어 있음 | 중간 (커뮤니티 캡처. dacctl 로그 아님). dacctl 테스트에 그대로 씀 |
| dacctl 실기기 테스트 | 없음 | — |

## 장치 식별 (공식 웹앱)

공식 웹앱의 장치 표 (2026-12-07). 아래 다섯 모델과 관계없는 Q8, DA30, K9, "Fosi Audio Dongle DAC" 화면은 공개 제품 정보가 없거나 범위 밖이라 다루지 않습니다.

| 공식 웹앱 이름 | VID | PID | 화면 |
| --- | --- | --- | --- |
| DS3 (UAC 1.0) | `0x152A` | `0x80D5` | DS3 |
| DS3 (UAC 2.0) | `0x152A` | `0x889B` | DS3 |
| ZH3 (UAC 1.0·2.0) | `0x152A` | `0x889B` | ZH3 |
| ZH1 (UAC 1.0) | `0x152A` | `0x8988` | ZH1 |
| ZH1 (UAC 2.0) | `0x152A` | `0x8989` | ZH1 |
| C1 | `0x152A`, `0x152B` | `0x26C1`, `0x27C1` | C1 |
| C3 | `0x152A`, `0x152B` | `0x889C`, `0x26C3`, `0x20C1`, `0x21C1`, `0x8D77`, `0x27C3`, `0x8977` | C3 |

- **이름 먼저.** 모델마다 받아들이는 product string이 있습니다 (공백을 다듬고 대소문자 무시, 문자열 전체 비교).
  DS3 `ds3`, `fosi audio ds3`, `fosi ds3` / ZH3 `zh3`, `fosi audio zh3`, `fosi zh3` / ZH1 `zh1`, `fosi audio zh1`, `fosi zh1` /
  C1 `c1`, `fosi audio c1`, `fosi stepsense c1`, `fosi c1` / C3 `c3`, `fosi audio c3`, `fosi c3`.
- **이름이 맞지 않으면 PID.** 단, 다른 모델의 이름을 가진 장치는 PID가 맞아도 그 모델이 아닙니다.
  그래서 PID `0x889B`이고 이름이 DS3가 아닌 장치는 ZH3로, 이름 없는 `0x80D5`는 DS3로 봅니다.
- DS3 화면은 product string에 `DS3`가 들어 있을 때만 연결 조회를 시작합니다.
- **장치 선택 창 필터:** 벤더 정의 usage page `0xFF82`, `0xFF83` 전체, ZH1·ZH3의 VID/PID, C1·C3의 VID/PID (그리고 범위 밖 모델의 것).
  DS3는 usage page 필터(또는 ZH3와 같은 PID)로 선택 창에 나옵니다. 장치 컬렉션 중 출력 리포트 `0x01`과 기능(또는 입력) 리포트 `0x01`이 함께 있는 것을 고릅니다.

dacctl의 식별: DS3는 `hid_ids` = `152A:80D5`, PID `0x889B`는 `name_filters`와 `product_names`("Fosi Audio DS3", "Fosi DS3", "DS3")로만 찾습니다.
dacctl은 PID를 먼저 보므로 `0x889B`를 어느 모델의 `hid_ids`에도 넣지 않습니다 (ZH3를 DS3로 열지 않기 위해).
VID `0x152A`는 TOPPING도 쓰므로 정확한 PID와 이름만 차지합니다.

## 전송 계층

| 항목 | 값 | 출처 |
| --- | --- | --- |
| 보내기 | `HIDDevice.sendReport(1, data)`, `data`는 63바이트 | 공식 웹앱 (`sendCommand`) |
| 응답 | 보낸 직후 `HIDDevice.receiveFeatureReport(1)` 한 번. 기다리거나 다시 읽지 않음 | 공식 웹앱 (`receiveFeature`) |
| 응답 앞의 리포트 ID | 읽은 데이터의 `byte0`이 리포트 ID(`01`)이고 `byte1`이 `77`이면 `byte0`을 떼고 해석. Chrome은 번호 있는 기능 리포트 앞에 리포트 ID를 붙여 돌려줌 (캡처의 응답도 64바이트 `01 77 …`) | 공식 웹앱, 캡처 |
| 입력 리포트 | 리포트 `0x01` 입력 리포트도 같은 파서로 해석해 상태에 반영 (장치가 먼저 보내는 보고. 어떤 경우에 오는지는 미확인) | 공식 웹앱 (`handleInputReport`) |
| 빈 프레임 | `00 00`으로 시작하는 응답은 조용히 버림 (`empty_frame`) | 공식 웹앱 |
| 간격 | 연결 조회는 단계 사이에 쉬지 않음. 설정 변경의 단계 사이 20 ms (`runSequence`). 묶음(`runBlock`)은 차례로 실행 | 공식 웹앱 |

### dacctl 러너의 기능 리포트 응답

dacctl의 다른 장비는 응답이 입력 리포트로 오지만 Fosi 장비는 기능 리포트로 옵니다. 그래서 코어의 `ReplyMatch::Feature { report_id, bytes }`가 있습니다
(`crates/dacctl-core/src/transport.rs`, [아키텍처 문서](../../architecture.md#플랫폼-러너)의 "플랫폼 러너").

1. 러너는 요청을 보낸 뒤 기능 리포트 `report_id`를 읽습니다 (WebHID `receiveFeatureReport`, `HidLink.receiveFeatureReport`).
2. 읽은 데이터에서 리포트 ID를 뗍니다 (`Request::feature_data`): 첫 바이트가 리포트 ID이면 떼되, 붙인 채로만 응답 규칙에 맞으면 그대로 둡니다. 공식 앱처럼 붙은 경우와 안 붙은 경우를 모두 받습니다.
3. 읽은 것은 모두 입력 리포트처럼 `Driver::handle_input(report_id, data)`에 넘기고 Protocol log에 `01: 77 … (feature report)`로 남깁니다.
4. 응답 규칙(`byte0` = `77`, `byte1` = 명령, 필요하면 모드·밴드)에 맞으면 끝입니다. 아니면 20 ms마다 다시 읽고, `timeout_ms`(100 ms)가 지나면 요청을 다시 보내거나(읽기 1회) 포기합니다.
   공식 앱은 한 번만 읽습니다. 다시 읽기(GET_REPORT)는 장치 상태를 바꾸지 않는 읽기라 dacctl은 응답이 늦는 경우에 대비해 몇 번 더 읽습니다.

## 프레임 형식

| 바이트 | 값 | 비고 |
| --- | --- | --- |
| 0 | `77` | 동기 바이트 (공식 웹앱 `sync()`, 10진 119) |
| 1 | 명령 | 아래 [명령 표](#명령-표) |
| 2.. | 데이터 | 명령마다 다름. 여러 바이트 값은 리틀 엔디언 (`int32`, `uint32`, `float32`) |
| 나머지 | `00` | 63바이트까지 |

응답도 같은 배치입니다: `77 <명령> <데이터…>`. 쓰기 명령의 응답도 같은 명령 바이트로 옵니다.

## 명령 표

공식 웹앱의 명령 표 다섯 개(DS3 `Bt`, ZH3 `an`, ZH1 `Jt`, C1 `mt`, C3 `ut`, 2026-12-07)를 합친 것입니다. 이름은 공식 웹앱의 것.
**같은 번호가 모델마다 다른 명령일 수 있습니다** (`9A`·`9B`, `B9`·`BA`, `BF`·`C0`, `C1`·`C2`). 명령은 그 모델의 표로만 판단합니다.

"dacctl"은 DS3 드라이버가 그 명령을 쓰는지입니다. **금지**는 [안전 수칙](#안전-수칙)에 따라 보내지 않는 명령입니다.

| 명령 | 이름 | DS3 | ZH3 | ZH1 | C1 | C3 | 데이터 → 응답 (공식 웹앱의 해석) | dacctl (DS3) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `0F` | BOOT_STATUS | | ○ | ○ | | | 미확인 | — |
| `10` | PARAMETER | | | ○ | | | 미확인 | — |
| `11`, `12` | GET/SET_LED_MODE_PARAMETERS | | | ○ | | | 미확인 | — |
| `80` | SET_UPSAMPLE | ○ | | | | | `[on]` → `[on]` | 업샘플링 쓰기 |
| `81` | GET_UPSAMPLE | ○ | | | | | → `[on]` | 업샘플링 읽기 |
| `8A` | SET_EQ_MODE | ○ | ○ | ○ | ○ | ○ | `[mode]` → `[mode]` | EQ 모드 선택 |
| `8B` | GET_EQ_MODE | ○ | ○ | ○ | ○ | ○ | `[mode]` 또는 `[FF]`(선택된 모드) → `[mode, gain int32, name 16바이트]` | 모드 정보 읽기 |
| `8C` | SET_MODE_GAIN_AND_NAME | ○ | ○ | ○ | ○ | ○ | `[mode, gain int32, name 16바이트]` → 같은 배치 (응답이 23바이트보다 짧으면 `[status]`) | 커스텀 모드의 전체 게인 |
| `8D` | SET_EQ_PARAMS | ○ | ○ | ○ | ○ | ○ | `[mode, band, type, freq, Q, bandwidth, gain]` (float32 넷) → 같은 배치 | 밴드 쓰기 |
| `8E` | GET_EQ_PARAMS | ○ | ○ | ○ | ○ | ○ | `[mode, band]` → `[mode, band, type, freq, Q, bandwidth, gain]` | 밴드 읽기 |
| `8F` | GET_DEVICE_INFO | | ○ | ○ | | | 미확인 | — |
| `90` | RESET_EQ_PARAMS | ○ | ○ | ○ | ○ | ○ | `[mode]` → `[status]` | **보내지 않음** (공식 DS3 화면의 "리셋"은 이 명령이 아니라 `8D` 32번으로 기본값을 씀) |
| `91` | GET_EQ_MODE_COUNT | ○ | ○ | ○ | ○ | ○ | → `[total, predefined]` | 읽기 |
| `92` | SET_AND_SAVE_EQ_MODE | ○ | ○ | ○ | ○ | ○ | `[mode]` → `[status]` | 모드를 고를 때 (공식 앱처럼) |
| `93` | SET_VOLUME (C1: SET_OUTPUT_VOLUME) | ○ | ○ | ○ | ○ | ○ | `[volume]` → `[volume]` | 볼륨 쓰기 |
| `94` | GET_VOLUME (C1: GET_OUTPUT_VOLUME) | ○ | ○ | ○ | ○ | ○ | → `[volume]` | 볼륨 읽기 |
| `95` | GET_LED_INFO | ○ | | | ○ | ○ | `[led]` → `[led, name 16바이트]` | — (공식 DS3 화면이 부르지 않음) |
| `96` | SET_LED_SWITCH | ○ | | | ○ | ○ | `[led, on]` → (공식 앱은 명령 바이트만 확인) | LED 쓰기 |
| `97` | GET_LED_SWITCH | ○ | | | ○ | ○ | `[led]` → `[led, on]` | LED 읽기 |
| `98` | GET_LED_STATUS | ○ | | | ○ | ○ | `[led]` → `[led, R, G, B, status]` (status 2 느린 깜빡임, 3 빠른 깜빡임, 4 숨쉬기) | 읽기만 (값은 쓰지 않음) |
| `99` | GET_LED_COUNT | | | | ○ | | 미확인 | — |
| `9A` | GET_UAC_MODE_INFO (C1: SET_MIC_VOLUME) | ○ | | | ○ | ○ | DS3: → `[count, name 8바이트, name 8바이트]` | — (공식 DS3 화면이 부르지 않음) |
| `9B` | SET_UAC_MODE (C1: GET_MIC_VOLUME) | ○ | | | ○ | ○ | DS3: `[mode]`. 장치가 다시 연결되고 공식 앱은 400 ms 뒤 페이지를 다시 불러옴 | **금지** (재열거) |
| `9C` | GET_CURRENT_UAC_MODE | ○ | | | | ○ | → `[mode, name 8바이트]`. DS3: `0` UAC 2.0, `1` UAC 1.0 | 읽기 (필터·업샘플링을 보일지 정함) |
| `9D` | SET_EQ_ENABLE | ○ | ○ | ○ | ○ | ○ | `[on]` → `[status, on, mode]` | EQ 스위치 쓰기 |
| `9E` | GET_EQ_ENABLE | ○ | ○ | ○ | ○ | ○ | → `[on, mode]` | EQ 스위치 읽기 |
| `9F` | GET_SAMPLE_FORMAT | ○ | ○ | ○ | | ○ | → `[rate uint32, dsd]` (dsd `0` PCM, `1` DoP, `2` DSD) | 읽기만 (값은 쓰지 않음) |
| `A0` | SET_GAIN_MODE | ○ | | | ○ | ○ | `[mode]` → `[mode]` | 게인 쓰기 |
| `A1` | GET_GAIN_MODE | ○ | | | ○ | ○ | → `[mode]` | 게인 읽기 |
| `A2` | SET_FILTER_MODE | ○ | ○ | ○ | | ○ | `[filter]` → `[filter]` | 디지털 필터 쓰기 |
| `A3` | GET_FILTER_MODE | ○ | ○ | ○ | | ○ | → `[filter]` | 디지털 필터 읽기 |
| `A4` | SET_GAME_MODE | ○ | | | ○ | ○ | DS3: `[0 NONE, 1 FPS, 2 7.1]`. FPS·7.1로 바꿀 때 공식 앱이 "장치를 다시 연결해야 함"을 확인받음 | **금지** (재연결) |
| `A5` | GET_GAME_MODE | ○ | | | ○ | ○ | → `[mode]` | 읽기만 (공식 연결 순서. 값은 쓰지 않음) |
| `A6` | GET_FIRMWARE_VERSION | ○ | ○ | ○ | ○ | ○ | → `[a, b, c]` | 읽기 |
| `A7`, `A8` | SET/GET_FPS_XMOS_GAME_SELECT | | | | | ○ | 미확인 | — |
| `B0` | SET_INPUT_SOURCE | | | ○ | | ○ | 입력 전환 (ZH1은 연결이 끊긴다고 확인받음) | — |
| `B1`, `B2` | SET/GET_MUTE_SWITCH | | | ○ | ○ | ○ | 미확인 | — |
| `B3`, `B4` | SET/GET_LISTEN_SWITCH | | | ○ | ○ | ○ | 미확인 | — |
| `B5`..`BE` | FPS 모듈·EQ·이름·DRC (SET/GET 짝) | | | | ○ | ○ | C1·C3 게이밍 기능 | — |
| `BF`, `C0` | SET/GET_FPS_XMOS_GAME_SELECT | | | | ○ | | 미확인 | — |
| `C1`..`C4` | 소음 제거 모듈·음성 모드 (SET/GET 짝) | | | | ○ | ○ | C1·C3 마이크 기능 | — |
| `C6`, `C7` | SET/GET_FPS_PRE_GAIN | | | | ○ | ○ | 미확인 | — |
| `C8`, `C9` | SET/GET_GAME_CONFIG | | | | ○ | ○ | 게임 설정 슬롯 | — |

### 펌웨어 버전 (`A6`)

응답 `byte2..4`의 세 바이트가 `a.b.c`입니다. 바이트의 두 니블이 모두 0~9이면 두 자리 10진수로 읽습니다 (`15` → 15). 아니면 그 값 그대로입니다 (`1A` → 26). 공식 웹앱.

### EQ 모드 정보 (`8B`, `8C`)

| 바이트 | 값 |
| --- | --- |
| 2 | 모드 번호. `8B FF`의 응답에서는 선택된 모드 |
| 3..6 | 게인, `int32` LE, dB. 공식 웹앱은 "Pre Gain"으로 표시 |
| 7..22 | 이름, UTF-8 16바이트, 뒤는 `00` |

공식 웹앱은 이름을 지역화 표(Preset, Jazz, Pop, Rock, Classic/"Clasic", R&B, 3A Game, FPS, Custom1~3)로 바꿔 보여 줍니다. DS3의 모드 7~9는 장치가 보낸 이름과 상관없이 Custom1~3입니다.

### EQ 밴드 (`8D`, `8E`)

| 바이트 | 값 |
| --- | --- |
| 2 | 모드 |
| 3 | 밴드 (0부터) |
| 4 | 필터 종류 (아래 표) |
| 5..8 | 주파수 Hz, `float32` LE |
| 9..12 | Q, `float32` LE |
| 13..16 | 대역폭(bandwidth), `float32` LE. 공식 앱은 읽은 값을 그대로 다시 씀 (기본값 1) |
| 17..20 | 게인 dB, `float32` LE |

캡처 예 (Custom1 밴드 0, 응답 앞 `01`은 리포트 ID): `01 77 8E 07 00 02 00 00 A0 41 00 00 80 3F 00 00 00 00 33 33 1B 41` = 피킹, 20 Hz, Q 1, 대역폭 0, 9.7 dB.
캡처의 밴드 8과 9는 모드·밴드 번호 뒤가 모두 `00`이었습니다.

필터 종류 (공식 DS3 화면의 목록, 값 = 코드):

| 코드 | 이름 (약어) | dacctl |
| --- | --- | --- |
| `0` | Bypass (BP) | 꺼진 밴드. 평평한 피킹으로 보여 주고, 사용자가 바꾸지 않으면 다시 쓰지 않음 |
| `1` | All Pass (AP) | 올패스 |
| `2` | Peaking (PK) | 피킹 |
| `3` | Low Pass (LPF) | 로우 패스 |
| `4` | High Pass (HPF) | 하이 패스 |
| `5` | Band Pass (BPF) | 밴드 패스 |
| `6` | Band Stop (BS) | 표현할 수 없음 |
| `7` | Notch (NT) | 표현할 수 없음 |
| `8` | Constant Q (CQ) | 표현할 수 없음 |
| `9` | Low Shelf (LS) | 로우 셸프 |
| `10` | High Shelf (HS) | 하이 셸프 |

공식 웹앱은 값을 소수 셋째 자리로 반올림(JS `Math.round`)하고 범위로 자른 뒤 `float32`로 씁니다: 주파수 20~20000, Q 0.1~20, 게인 ±30.
DS3 화면은 밴드의 주파수를 이웃 밴드 사이(앞 밴드 +1 Hz ~ 뒤 밴드 −1 Hz)로 제한합니다. dacctl은 이 순서 제한을 두지 않습니다 (장치에는 필요 없는 화면 규칙으로 봄, 추정).

### 모드 수와 밴드 수

- `91`의 응답 `[total, predefined]`: 모드 `0`..`predefined−1`이 내장, 그 뒤가 사용자 모드입니다.
- 공식 DS3 화면은 모드 7, 8, 9(Custom1~3)에서만 편집을 허락합니다. 모드를 고를 때 값은 0~9로 자릅니다.
- 밴드 수: 내장 모드는 늘 8. 사용자 모드는 펌웨어 1.4.15 이상이면 32, 아니면 8 (펌웨어를 모르면 8). 장치가 밴드 수를 알려 주지는 않습니다.
- 공식 화면은 `freq`·`type`·`gain`이 모두 0인 밴드를 숨깁니다.

## 연결 절차 (공식 웹앱, DS3)

[DS3 문서](ds3.md#연결-절차)에 있습니다. 다른 모델의 순서는 그 모델을 추가할 때 정리합니다.

## 쓰기 규칙

- 설정은 1바이트씩 따로 씁니다. 여러 필드를 한 프레임에 쓰는 명령은 `8C`(게인 + 이름)와 `8D`(밴드 하나)뿐입니다.
  - `8C`: 공식 앱은 커스텀 모드의 이름을 늘 `Custom<n>`으로 씁니다. dacctl도 같은 바이트를 씁니다. 게인은 −50~0의 정수만 보냅니다 (공식 앱 검사, 슬라이더는 −24~0).
  - `8D`: 대역폭은 그 밴드를 읽은 값 그대로 씁니다 (read-modify-write).
- 쓰기의 응답은 같은 명령 바이트로 오고, 공식 앱은 그 값을 상태에 반영합니다. 기능 리포트를 보낸 직후에 읽으므로 늦은 에코가 새 값을 되돌리는 문제는 없습니다 (입력 리포트 에코와 다름).
- 공식 앱은 아무것도 다시 보내지 않습니다. dacctl은 읽기만 1회 다시 보내고 쓰기는 다시 보내지 않습니다 (`92`는 플래시에 저장).

## 안전 수칙

다음은 보내지 않습니다.

- **펌웨어 업데이트:** 공식 웹앱에는 OTA·업그레이드 스토어가 여럿 있습니다 (번들의 `da`, `wo`, `rd`, `Wv` 등, ZH1의 `55 AA` 프레임, DA30의 DFU 장치). 이 프로토콜 밖이고 dacctl은 다루지 않습니다.
- **`9B` SET_UAC_MODE:** USB 오디오 모드를 바꾸면 장치가 다시 연결됩니다.
- **`A4` SET_GAME_MODE (DS3):** FPS·7.1 모드는 공식 앱이 다시 연결해야 한다고 확인받습니다.
- **`90` RESET_EQ_PARAMS:** 공식 앱의 DS3 화면도 쓰지 않습니다.
- **`B0` SET_INPUT_SOURCE**, 게이밍·마이크·소음 제거 명령(`B5`~`C9`), 용도를 모르는 명령(`0F`, `10`, `11`, `12`, `8F`, `99`).
- 다른 모델의 표에만 있거나 번호의 뜻이 모델마다 다른 명령 (`9A`, `9B` 등)을 그 모델이 아닌 장치에 보내지 않습니다.
- 제조사 서버 API(펌웨어 서버, 커뮤니티, AI 에이전트, 통계)는 쓰지 않습니다.

## 미해결 항목

- 기능 리포트를 언제 비우는지: 공식 앱은 보낸 직후 한 번 읽고, 빈 프레임(`00 00`)은 버립니다. 장치가 아직 답하지 않았을 때 빈 프레임을 주는지, 앞 응답을 그대로 주는지는 미확인입니다.
  앞 응답을 그대로 준다면 같은 명령의 연속 읽기(예: `8B 09` 다음의 `8B FF`)를 구별할 수 없습니다. 공식 앱도 같습니다.
- 입력 리포트 `0x01`이 언제 오는지 (노브로 볼륨을 바꿀 때 등) 미확인.
- `9E` 응답의 둘째 값과 `9D` 응답의 셋째 값(`mode`)의 뜻. 공식 앱은 저장만 하고 쓰지 않습니다.
- 밴드 쓰기(`8D`)와 게인 쓰기(`8C`)가 전원을 꺼도 남는지. 공식 앱은 저장 명령을 따로 보내지 않습니다 (미확인).
- devicePEQ와 다른 점: devicePEQ는 쓰기를 `sendFeatureReport`로 보내고 응답을 읽지 않으며, `8E`를 "커밋"으로 부르고 대역폭을 0으로 씁니다.
  공식 앱은 쓰기도 출력 리포트로 보내고, `8E`는 읽기이며, 대역폭은 읽은 값을 씁니다. dacctl은 공식 앱을 따릅니다.
