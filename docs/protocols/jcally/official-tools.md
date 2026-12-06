# JCally 공식 제어 소프트웨어 (L0 조사)

JCally(JCALLY)의 USB DAC·앰프를 조사한 기록입니다 (2026-12-07).
**결론: 지금은 지원하는 JCally 모델이 없습니다.** 공식 제어 소프트웨어가 있는 모델은 모두 USB ID, 기능, 설정 범위, EQ 범위를 제조사 서버(JCally 또는 WalkPlay)에서 받아 옵니다.
dacctl은 제조사 서버를 쓰지 않으므로, 이 모델들은 코어 `devices/jcally/mod.rs`의 `UNSUPPORTED`에만 있고 웹앱 사이드바의 "Unsupported" 묶음에 나옵니다.
목록과 이유는 [장비 목록](../README.md#jcally)의 JCally 표에 있습니다.

**dacctl은 이 문서의 프레임을 하나도 구현하지 않습니다.** 아래 바이트 설명은 앞으로 지원을 검토할 때를 위한 사실 기록이고, 모두 공식 웹앱 정적 분석에서 나왔으며 실기기로 확인하지 않았습니다.

## 요약

| 항목 | 값 |
| --- | --- |
| 전송 | USB HID (공식 웹앱은 WebHID). 리포트 `0x4B` |
| 식별 정보 | 모름. 공식 웹앱은 장치를 VID·PID·product string으로 서버에 물어 모델을 정함 (번들에 VID·PID 목록 없음) |
| 프로토콜 | 서버가 모델마다 알려 주는 두 가지: SPACETOUCH(WalkPlay와 같은 `0x4B` 프레임 형식, 명령 표 두 벌), KTMicro(레지스터 읽기·쓰기) |
| 단계 | L0 조사. 지원하지 않음 (`UNSUPPORTED`) |

## 출처와 검증 상태

| 출처 | 내용 | 신뢰도 |
| --- | --- | --- |
| JCally PC 웹 도구 https://www.jcally.cn/ (`index.html` 2026-12-05 수정, 진입 번들 `main-DHTQ2oiN.js`, 장치 층 `device-_JoUOFiO.js`), 2026-12-07 정적 분석 | 장치 식별, 서버 의존, SPACETOUCH·KTMicro 프레임 | 공식 웹앱 정적 분석, 실기기 미확인 |
| WalkPlay 웹 도구 https://peq.szwalkplay.com/ (번들 `index-D-IhvX-e.js`, 난독화), 2026-12-07 정적 분석 | 제품 정보와 동작 방식(`SchemeNo`)을 서버에서 받음 | 공식 웹앱 정적 분석 (난독화되어 일부만 확인) |
| 공식 사이트 jcally.com (제품 분류 페이지, 펌웨어 페이지 `/gjgx`, `/JM98MAXGJ`, `/GALAXYSONATAGJ`, `/JM12GJ`), 2026-12-07 | 제품군, 모델별 조율 지원 표기, 공식 앱·웹 도구 안내 | 공식 자료 |
| Pragmatic Audio 리뷰 "JCally JM20Pro USB-C Dongle" (2025-07-22) https://www.pragmaticaudio.com/reviews/2025/07/jcally-jm20pro-usb-c-dongle/ | JM20PRO: CS43131, "Walkplay application"으로 PEQ | 리뷰 |
| [devicePEQ](https://github.com/jeromeof/devicePEQ) (0BSD) | JM98MAX 캡처와 USB ID, WalkPlay 서버 목록 사본, KT02H20 항목 | 커뮤니티, 미확인 |

## 제품군

공식 사이트 jcally.com의 제품 분류 페이지 기준입니다 (2026-12-07).

- **Premium Amplifier:** JM98MAX2, Galaxy SONATA, JM98MAX, AP98, AP90, AP20.
  - JM98MAX2: CS43198 + SGM8262, LCD, 3.5 mm. 제품 설명에 "Tuning: Support APP & PC Web Tuning" (사이트에 있는 것은 Carly Ringtone 한정판 페이지).
  - Galaxy SONATA: CS43198 ×2 + SGM8262 ×2, 컬러 LCD, 3.5 mm SE + 4.4 mm BAL. "Tuning: APP & PC Web Supported".
  - JM98MAX: CS43198 + SGM8262, 3.5 mm. 제품 설명에는 조율 표기가 없고, 펌웨어 페이지에 앱과 PC 웹 도구 안내가 있음 (아래).
- **Mid-range Amplifier:** AP6 (Crinacle 협업판), JM7MAX, SP30, SP7, JM60, JM45L 등. 조율 표기 없음.
- **Entry level Amplifier:** JM6PRO 2, JM6, JM6T, JM6-2/JM6-4, JM7, JA31 등. JM6PRO 2·JM6 등 CX31993 동글이 많고, 조율 표기 없음.
- **사이트에 없지만 판매·리뷰되는 모델:** JM20PRO (CS43131, WalkPlay 앱으로 PEQ, 위 리뷰), JM20, JM20MAX (같은 리뷰가 관련 모델로 언급), JM12 (KT02H20, 펌웨어 페이지에만 있음).
- 펌웨어 페이지 `/gjgx`는 JM98MAX 2, Galaxy SONATA, JM98MAX, JM12(KT02H20)의 펌웨어와 "Conexant CX31993 DAC Chip Query Tool", "Synaptics Test Tool"을 둡니다. 펌웨어와 시험 도구는 dacctl의 범위가 아닙니다.

## 공식 제어 소프트웨어

### JCally PC 웹 도구 (www.jcally.cn)

- WebHID 웹앱 (Vue + Vite). 서버는 `api.jcally.cn` (번들의 환경 설정).
- USB 층이 Android USB 플러그인의 장치 객체(인터페이스 번호, 입·출력 엔드포인트, 패킷 크기)를 흉내 냅니다. JCally 앱과 같은 코드에서 나온 것으로 추정합니다.
- 장비 펌웨어 페이지 `/JM98MAXGJ`(JM98MAX)와 `/GALAXYSONATAGJ`(Galaxy SONATA)가 "Scan Code Download APP"(QR 그림)과 "PC Web Tune www.jcally.cn"을 안내합니다. JM98MAX 2의 펌웨어 페이지(`/gjxz`)는 받아 두지 못했고, 제품 설명의 "APP & PC Web Tuning" 표기로 같은 도구라고 봅니다 (추정).

### JCally 앱

- jcally.com 펌웨어 페이지의 QR 코드로 받습니다. 웹 도구의 내려받기 창도 링크를 서버에서 받습니다. 공개 앱 스토어 항목은 찾지 못했고 분석하지 않았습니다 (미확인).

### WalkPlay 앱과 웹 도구 (peq.szwalkplay.com)

- DSP 칩 솔루션 업체 WalkPlay의 도구입니다. dacctl의 [WalkPlay HID](../walkplay/hid.md)와 같은 계열입니다.
- 리뷰가 JM20PRO의 PEQ를 "Walkplay application"으로 한다고 적었습니다 (위 리뷰). 다른 리뷰는 JM98MAX에 "WalkPlayer"를 언급했습니다 (브랜드 조사 기록, 직접 확인 안 함).
- 웹 도구는 장치를 고른 뒤 제품 정보(`productInfo`, `SchemeNo` 등)를 `walkplay-api.szwalkplay.com`에서 받고, `SchemeNo`에 따라 동작(CB 계열, KT02H20, KT0231H 등)을 고릅니다. 장치 선택 창에는 번들에 고정된 VID 목록 11개(`0x3302`, `0x0661` 등)를 쓰는 경로가 있습니다 (공식 웹앱 정적 분석, 난독화되어 일부만 확인).

### 모델별 공식 소프트웨어

| 모델 | JCally 웹 도구 | JCally 앱 | WalkPlay 앱·웹 도구 | dacctl |
| --- | --- | --- | --- | --- |
| JM98MAX2 | 예 (제품 설명 "APP & PC Web Tuning") | 예 | 모름 | 지원하지 않음 (`jcally.jm98max2`) |
| Galaxy SONATA | 예 (펌웨어 페이지, 제품 설명) | 예 | 모름 | 지원하지 않음 (`jcally.galaxy-sonata`) |
| JM98MAX | 예 (펌웨어 페이지) | 예 | WalkPlay 서버 목록에 같은 USB ID가 있음 (커뮤니티, 아래) | 지원하지 않음 (`jcally.jm98max`) |
| JM20PRO | 모름 | 모름 | 예 (리뷰) | 지원하지 않음 (`jcally.jm20pro`) |
| JM12 (KT02H20) | 모름 | 펌웨어 페이지에 "under construction" | 모름 | 목록에 넣지 않음 (확인된 공식 제어 소프트웨어 없음) |
| CX31993·CS43131 동글 (JM6, JM7, JM20, JM20MAX, AP 계열 등) | — | — | — | 목록에 넣지 않음 (제어 소프트웨어 없음) |

## 서버에 의존하는 이유

모두 JCally 웹 도구 정적 분석입니다 (2026-12-07). 번들에는 장치나 범위를 정하는 표가 없고, 서버가 답하지 않으면 웹 도구도 장치를 다루지 않습니다.

1. **장치 선택 창에 VID 목록이 없습니다.** 제조사를 정하지 않으면 필터 없이(`filters: []`) 모든 HID 장치를 보여 줍니다.
2. **장치 식별은 서버가 합니다.** 고른 장치의 전송 방식, VID, PID, product string, 제조사 문자열 등을 `api.jcally.cn`에 보내 모델을 받습니다.
   서버가 모델을 찾지 못하면 연결하지 않습니다. 받은 모델은 브라우저 저장소에 기한을 두고 저장됩니다.
   모델에는 제어 프로토콜(`SPACETOUCH`/`SPACETOUCH_HID` 또는 `KTMICRO_HID`)이 들어 있습니다.
3. **설정 범위는 서버 모델에서 옵니다.** 볼륨의 최소·최대·단계와 읽기·쓰기 가능 여부, 화면 밝기 단계 수, 채널 밸런스의 범위와 단계, 게인 모드(LOW/HIGH), UAC 모드, 마이크 유무.
   번들에 기본값 표("legacy")가 있지만 웹 도구의 호출은 모두 그것을 쓰지 않도록 부릅니다.
4. **EQ 범위도 서버 모델에서 옵니다.** EQ 지원 여부, 저장 방식(`SINGLE_SLOT`/`MULTI_SLOT`/`VOLATILE`), 쓸 수 있는 EQ 번호, 샘플레이트(계수 계산용), 밴드 수, 프리앰프 범위와 단계,
   필터 종류별 주파수·Q·게인 범위. 이 숫자는 번들 어디에도 없습니다.
   dacctl은 EQ 계수를 장치의 샘플레이트로 계산하고 범위를 검사한 뒤에만 보내므로([장비 안전 수칙](../../../CLAUDE.md#장비-안전-수칙)), 이것을 모르면 EQ를 쓸 수 없습니다.
5. **SPACETOUCH 명령 표가 두 벌이고 번호가 겹칩니다** (아래 [명령 표](#명령-표)). 장치가 어느 표를 쓰는지는 서버 모델로만 알 수 있습니다.
   같은 바이트가 한 표에서는 설정 읽기, 다른 표나 WalkPlay에서는 공장 초기화나 일련번호 쓰기가 될 수 있습니다. **서버 모델 없이 무엇이든 보내는 것은 안전하지 않습니다.**
6. **KTMicro 장치의 레지스터 주소는 서버에서 옵니다.** EQ 그룹의 시작 레지스터, 밴드 수, 펌웨어 버전 레지스터가 서버 모델에 있고, 웹 도구는 그 프로필 밖의 레지스터 읽기·쓰기를 거부합니다.
   번들에는 레이아웃을 확인하려고 읽기만 하는 고정 레지스터가 몇 개 있을 뿐입니다.
7. **JM20PRO는 WalkPlay 서버에 의존합니다.** WalkPlay 웹 도구는 제품 정보와 기능(`SchemeNo`, 프리셋 숨김 등)을 `walkplay-api.szwalkplay.com`에서 받습니다.
   NiceHCK의 서버 의존 모델([장비 목록](../README.md#nicehck))과 같은 사정입니다. dacctl의 WalkPlay 드라이버는 모델마다 VID·PID, 밴드 수, 샘플레이트를 알아야 하는데, JM20PRO의 값은 공식 자료에 없습니다.

## 공식 웹앱이 보내는 프레임

**공식 웹앱 정적 분석, 실기기 미확인 (2026-12-07). dacctl은 이 중 아무것도 구현하지 않습니다.**
바이트는 WebHID `sendReport(0x4B, data)`의 `data`(리포트 ID를 뺀 것)를 `byte0`부터 셉니다.

### SPACETOUCH (리포트 `0x4B`)

- **전송:** 출력 리포트 `0x4B`. 웹 도구는 리포트 `0x4B`에 입력 1바이트 이상, 출력 63바이트 이상이 있는 인터페이스를 엽니다.
  프레임은 출력 리포트 길이(장치 설명자, 없으면 63)까지 `00`으로 채워 보냅니다. WalkPlay 공식 NiceHCK 도구가 짧은 프레임을 그대로 보내는 것과 다릅니다.
- **프레임:** `byte0` 방향(`0x80` 읽기, `0x01` 쓰기), `byte1` 명령, `byte2` 길이, `byte3`부터 데이터. [WalkPlay HID](../walkplay/hid.md#프레임-형식)와 같은 배치입니다.
  `byte2`의 뜻은 명령 표마다 다릅니다 (아래).

#### 명령 표

웹 도구에 명령 표가 두 벌 있습니다. 이름은 웹 도구의 상수 이름입니다.

DSP 표 (`byte2` = 데이터 길이):

| 명령 | 이름 | 명령 | 이름 |
| --- | --- | --- | --- |
| `0x01` | `SAVE_EQ` | `0x11` | `SET_DAC_FILTER` |
| `0x05` | `ERASE_CONFIG` | `0x14` | `SET_DEVICE_NAME` |
| `0x06` | `SET_ADC_VOLUME` | `0x16` | `SET_CHANNEL_BALANCE` |
| `0x07` | `SET_DAC_VOLUME` | `0x17` | `RESTORE_FACTORY` |
| `0x09` | `SET_DAC_EQ_FILTER` | `0x18` | `SET_LIGHT_EFFECT` |
| `0x0A` | `APPLY_DAC_EQ` | `0x19` | `SET_GAIN_MODE` |
| `0x0C` | `READ_FIRMWARE_VERSION` | `0x1B` | `SET_NOISE_REDUCTION` |
| `0x0D` | `WRITE_FLASH_DATA` | `0x1D` | `SET_DAC_MODE` |
| `0x0E` | `READ_CHIP_ID` | `0x1E` | `SET_UAC_MODE` |
| `0x21` | `HANDSHAKE` | `0x22`, `0x23` | `SET_3D_MODE`, `SET_3D_PROFILE` |
| `0xFE` | `RESET_CHIP` | `0xFF` | `ENTER_FIRMWARE_UPGRADE` |

설정 표 (`byte2` = 4 + 데이터 길이. 읽기는 `80 <명령> 04`):

| 명령 | 읽기 | 쓰기 |
| --- | --- | --- |
| `0x01` | — | `SAVE_EQ` (`01 01 04`) |
| `0x10` | 마이크 | 마이크 켬/끔 (`01 10 05 <0/1>`) |
| `0x11` | 볼륨 | 볼륨 (`01 11 05 <0–255>`, 범위는 서버) |
| `0x12` | 게인 | 게인 (`01 12 05 <0 낮음 / 1 높음>`) |
| `0x13` | 장치 이름 | 장치 이름 쓰기 |
| `0x14` | UAC 모드 | UAC 모드 바꾸기 (장치가 다시 연결됨) |
| `0x15` | 화면 밝기 | 화면 밝기 (`01 15 05 <1–255>`) |
| `0x16` | 채널 밸런스 (`80 16 04`, int16 LE) | **`RESTORE_FACTORY`** (`01 16 04`, 데이터 없음) |
| `0x17` | 현재 EQ 번호 (`80 17 04`) | 채널 밸런스 (`01 17 06 <lo> <hi>`, int16 LE) |
| `0x18` | — | 현재 EQ 번호 바꾸기 (`01 18 05 <번호>`) |
| `0x19` | 일련번호 | 일련번호 쓰기 |
| `0x1B` | 기기 언어 | 기기 언어 (`01 1B 05 <0–3>`: 중국어, 영어, 일본어, 한국어) |
| `0x1C` | 기본 장치 이름 | — |

겹치는 번호 (같은 바이트가 표마다 다른 뜻):

| 프레임 | 설정 표 | DSP 표 | [WalkPlay](../walkplay/hid.md#명령-목록) |
| --- | --- | --- | --- |
| `01 11 …` | 볼륨 | 디지털 필터 (`SET_DAC_FILTER`) | 디지털 필터 (`FILTER_TYPE`) |
| `01 16 …` | **공장 초기화** | 채널 밸런스 | 채널 밸런스 (`01 16 04 <채널> <lo> <hi>`) |
| `01 17 …` | 채널 밸런스 | **공장 초기화** | — (devicePEQ에만 있고 보내지 않음) |
| `01 19 …` | **일련번호 쓰기** | 게인 모드 | 게인 (`GAIN_LEVEL`) |
| `80 17 04` | 현재 EQ 번호 | — | — |

WalkPlay식 밸런스 쓰기(`01 16 04 …`)가 설정 표를 쓰는 장치에서 공장 초기화가 될 수 있습니다 (장치가 길이와 데이터를 어떻게 보는지는 미확인).

- **응답:** `byte1` 명령, `byte2` 길이, `byte3`부터 값. 설정 표 응답의 `byte2`는 값 길이 그대로이거나 4 + 값 길이입니다 (웹 도구는 둘 다 받음).

#### 연결 순서

1. `01 21 01 55` (`HANDSHAKE`). 응답이 없어도 됨 (350 ms 대기).
2. `80 0C 04` (펌웨어 버전). 실패하면 `80 0C 00`. 응답 `byte3`부터 ASCII.
3. 서버 모델이 허락하는 설정을 설정 표로 읽음.

#### 설정 쓰기

`01 <명령> 05 <값>` → 80 ms → `80 <명령> 04`로 다시 읽음 → 다르면 120 ms 뒤 한 번 더 읽음 → 그래도 다르면 오류.
웹 도구는 보내기 전에 값이 서버 모델의 범위와 단계 안에 있는지 검사합니다.

#### EQ

- EQ 번호 1–5, 뱅크 = 번호 − 1. 쓸 수 있는 것은 4와 5("Custom EQ 1/2")뿐입니다 (웹 도구 자체 제한, 서버 모델의 쓸 수 있는 번호와 함께 검사).
- 밴드 읽기: `80 09 04 <뱅크> <밴드> 00 00` (실패하면 `80 09 08 <뱅크> <밴드> 00 00`). 응답 `byte3`부터 33바이트.
- 밴드 데이터 33바이트 (쓰기는 `01 09 21` 뒤에 같은 33바이트. `byte3`에 뱅크가 들어가는 것 말고는 [WalkPlay 36바이트 프레임](../walkplay/hid.md#eq-밴드-쓰기-프레임-36바이트)과 같은 배치):

  | 오프셋 (데이터 안) | 크기 | 값 |
  | --- | --- | --- |
  | 0 | 1 | 뱅크 |
  | 1 | 1 | 밴드 |
  | 2–3 | 2 | `00 00` |
  | 4–23 | 20 | 계수 5개, 각 int32 LE (샘플레이트로 계산) |
  | 24–25 | 2 | 주파수 Hz, u16 LE (0이면 꺼짐) |
  | 26–27 | 2 | Q × 256, u16 LE |
  | 28–29 | 2 | 게인 dB × 256, s16 LE |
  | 30 | 1 | 필터 종류: 0 꺼짐, 1 로우 셸프, 2 피킹, 3 하이 셸프, 4 로우 패스, 5 하이 패스 |
  | 31 | 1 | 전체 게인 dB, s8 |
  | 32 | 1 | EQ 번호 |

- 쓰기 순서: 그 뱅크의 모든 밴드를 읽어 백업 → 바뀐 밴드마다 쓰기, 100 ms, 다시 읽어 비교 → 하나라도 다르면 백업으로 되돌림 → `01 18 05 <EQ 번호>` (현재 EQ, 80 ms) → `01 01 04` (`SAVE_EQ`, 플래시 저장).
- 현재 EQ 읽기: `80 17 04` → 응답 `byte2`가 `01`, `04`, `05` 중 하나이고 `byte3`이 번호 0–5.
- "Reset EQ": `01 05 01 03`, 1 s, `01 05 01 02`, 1 s (`ERASE_CONFIG`, 뜻 모름). **보내지 않습니다.**

#### 펌웨어

- 펌웨어는 `0x0D`(`WRITE_FLASH_DATA`, 40바이트 블록)로 쓰고 `0xFE`(`RESET_CHIP`)로 다시 시작합니다. 부트로더는 VID `0x2972`(Spacetouch), SPV40 부트로더는 `0666:0888`입니다.
  업데이트 뒤 웹 도구는 `2972:0104` 장치를 다시 찾습니다. 브라우저에서는 부트로더 진입이 막혀 있다고 웹 도구가 스스로 오류를 냅니다.
- 웹 도구는 VID `0x2972` 장치의 제조사 문자열을 `SPACETOUCH`로 채웁니다. 이 VID는 dacctl의 FiiO `VENDOR_ID`와 같습니다. `0666:0888`은 FiiO의 `NEVER_OPEN`에도 있습니다.

### KTMicro (리포트 `0x4B`, 10바이트)

| 동작 | 보내는 `data` (10바이트) | 응답 (리포트 ID 포함) |
| --- | --- | --- |
| 레지스터 읽기 | `<레지스터 u32 LE> 52 00 00 00 00 00` | `4B <레지스터 u32 LE> 52 00 <값 u32 LE>` |
| 레지스터 쓰기 | `<레지스터 u32 LE> 57 00 <값 u32 LE>` | 없어도 됨 (350 ms) |
| 내장 EQ 선택 | `00 00 00 00 51 00 <0–2 u32 LE>` | `4B 00 00 00 00 51 00 4F 00 00 00` |
| 내장 EQ 읽기 | `00 00 00 00 50 00 00 00 00 00` | `… 50 00 <0–2> …` |

- EQ 밴드 하나는 레지스터 두 개입니다: 첫째 = (주파수 Hz << 16) | (게인 dB × 10의 아래 16비트), 둘째 = (필터 종류 비트 << 16) | (Q × 1000). 필터 종류 비트는 읽은 값을 그대로 둡니다.
- 쓰기 순서: 두 레지스터를 읽고 → 바뀌지 않았는지 확인 → 쓰기 → 다시 읽어 비교.
- 레지스터 주소(EQ 그룹 시작, 펌웨어 버전)는 서버 모델에서 옵니다. 레지스터 `0x3A`는 추가 확인으로 읽습니다.
- 같은 레지스터 프로토콜이 다른 브랜드(Tanchjim)의 KTMicro 이어폰에서도 보고되었습니다 (Tanchjim 브랜드 조사, 미확인).

## 안전 수칙

dacctl은 JCally 장치에 아무것도 보내지 않습니다. 앞으로도 아래는 **보내지 않습니다**.

- 펌웨어·부트로더: `0xFF` (`ENTER_FIRMWARE_UPGRADE`), `0xFE` (`RESET_CHIP`), `0x0D` (`WRITE_FLASH_DATA`). 부트로더 장치(`0666:0888`, Spacetouch 부트로더)는 열지 않습니다.
- 초기화: `ERASE_CONFIG` (`0x05`, "Reset EQ"), `RESTORE_FACTORY` (DSP 표 `0x17`, 설정 표 쓰기 `0x16`).
- UAC 모드 바꾸기 (설정 표 `0x14` 쓰기, DSP 표 `0x1E`), 장치 이름 쓰기 (설정 표 `0x13`, DSP 표 `0x14`), 일련번호 쓰기 (설정 표 `0x19`).
- `HANDSHAKE` (`01 21 01 55`): 뜻을 모릅니다.
- KTMicro: 공식 앱이 문서화된 사용자 기능에 쓰는 것이 아닌 레지스터 쓰기. 범용 레지스터 쓰기는 없습니다.
- WalkPlay 계열 장치: 리포트 `0x4B`에 `01 FF`를 보내지 않습니다.

## 앞으로 지원하려면

지원하려면 서버 없이도 모델마다 아래를 공식 자료(공식 앱의 화면, 공식 앱으로 설정한 뒤 dacctl로 읽은 값)나 실기기로 확정해야 합니다.

- USB VID·PID와 product string, 그 모델이 쓰는 프로토콜과 명령 표.
- 설정 범위(볼륨, 밸런스, 밝기 등)와 EQ 범위(밴드 수, 샘플레이트, 프리앰프, 필터별 주파수·Q·게인).
- **KTMicro 조건 (메인 세션 결정, 2026-12-07):** 공식 앱이 문서화된 사용자 기능(EQ 밴드, 프리앰프, EQ 켬/끔, 프리셋, 적용·저장)에 쓰는 레지스터 주소와 값만 구현합니다.
  쓰기 전에 읽고, 계산한 값은 범위를 검사하고, 범용 레지스터 쓰기는 두지 않습니다. JCally의 KTMicro 장치는 이 주소가 JCally 서버에서만 오므로 지금은 지원할 수 없습니다.

## 커뮤니티 교차 확인 (devicePEQ, 미확인)

devicePEQ 저장소의 자료입니다. **커뮤니티 자료이고 dacctl의 근거로 쓰지 않습니다.**

- `tests/captures/walkplay_schemeNo10_jm98max.json`: JM98MAX 캡처 (2026-05-03). VID `0x0661`, PID `0x0881`, product string `JM98MAX`, 펌웨어 응답 "V0.1", WalkPlay `SchemeNo` 10.
  캡처의 첫 요청은 짧은 WalkPlay식 `80 0C 00`입니다.
- `walkplayPreprocessor/walkplay.json` (WalkPlay 서버 목록의 사본):
  - JM20PRO: VID `0x3302`, PID `0x43C1`, 제목 "CS43131 HIFI Audio", 브랜드 JCALLY, 제조사 ALLYSAGE, `SchemeNo` 11.
  - `0661:0881`(위 JM98MAX의 ID)은 이름 없는 "TT39518F01-PRO"(`SchemeNo` 10)로 들어 있습니다.
- `devicePEQ/usbDeviceConfig.js`: product string "KT02H20 HIFI Audio"(제조사 JCally, JM12로 추정)를 KTMicro VID `0x31B2` 묶음에 5밴드로 둡니다 (PID는 적지 않음).
  같은 저장소의 캡처 `tests/captures/ktmicro_kt02h20_hifi_audio.json`(2026-05-03)은 이 장치를 `31B2:0111`, 10밴드 ±12 dB로 적어 설정 파일과 밴드 수가 다릅니다.

## 미해결 항목

- JM98MAX2, Galaxy SONATA의 USB VID·PID와 product string. 웹 도구의 펌웨어 경로가 `2972:0104`를 찾으므로 둘 중 하나가 VID `0x2972`일 수 있습니다 (추정).
- JM98MAX가 JCally 웹 도구와 WalkPlay 도구 중 어느 쪽 프로토콜(SPACETOUCH 설정 표, DSP 표, WalkPlay)에 답하는지. devicePEQ 캡처는 WalkPlay식이었습니다 (커뮤니티).
- JM20PRO의 USB ID(devicePEQ의 `3302:43C1`), 밴드 수, 샘플레이트. 공식 자료로 확인하지 못했습니다.
- 설정 표의 `01 16 04`(공장 초기화)와 WalkPlay식 `01 16 04 <채널> <lo> <hi>`(밸런스)를 장치가 어떻게 구별하는지.
- JCally 앱(Android/iOS)의 배포처와 동작.
- JM12의 공식 제어 소프트웨어 유무 (펌웨어 페이지는 앱을 "under construction"이라고 적음).
