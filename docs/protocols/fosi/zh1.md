# Fosi Audio ZH1

ZH1은 두 가지 프레임을 씁니다. EQ 모드 정보와 밴드는 [Fosi Audio XMOS HID 공통 문서](hid.md)의 `77` 프레임(응답은 기능 리포트)이고,
설정과 EQ 켬/끔·모드 선택은 **`55 AA` 프레임 안의 PARAMETER 명령**(응답은 입력 리포트)입니다 ([공통 문서의 `55 AA` 절](hid.md#55-aa-프레임-zh1-parameter)).
이 문서는 ZH1 고유의 연결 순서, 설정, EQ 규칙을 다룹니다. dacctl은 ZH3와 같은 드라이버(`ZhDriver`)로 구현했습니다.

코어: [`crates/dacctl-core/src/devices/fosi/zh1.rs`](../../../crates/dacctl-core/src/devices/fosi/zh1.rs) (모델), [`zh.rs`](../../../crates/dacctl-core/src/devices/fosi/zh.rs) (드라이버).

## 요약

| 항목 | 값 |
| --- | --- |
| 전송 | USB HID. 출력 리포트 `0x01`(63바이트). `77` 프레임의 응답은 기능 리포트 `0x01`, `55 AA` PARAMETER 프레임의 응답은 입력 리포트 `0x01` |
| VID / PID | `0x152A` / `0x8988` (UAC 1.0), `0x8989` (UAC 2.0) |
| USB product string | 미확인. 공식 웹앱은 `zh1`, `fosi audio zh1`, `fosi zh1`를 받아들이고, 이름이 없으면 "Fosi Audio ZH1"로 표시 |
| dacctl 식별 | `hid_ids` = `152A:8988`, `152A:8989` (다른 모델과 겹치지 않음). product string "Fosi Audio ZH1", "Fosi ZH1", "ZH1" |
| 설정이 장치에 저장됨 | 미확인 (공식 화면은 저장 명령을 보내지 않음) |
| 단계 | **L2 (Unverified)**: 공식 웹앱을 따라 구현했고 실제 장비로 확인하지 않음. 시뮬레이터 `?demo=fosi.zh1` |

ZH1은 1.2인치 LCD와 RGB 조명 다이얼이 있는 데스크톱 DAC·앰프입니다 (ESS ES9039Q2M, XMOS XU316, TPA6120 ×2, 완전 밸런스. 입력 USB·광·동축, 출력 6.35 mm·4.4 mm 헤드폰과 RCA.
메뉴 터치를 두 번 눌러 헤드폰과 RCA 스피커 출력을 바꾸고 출력마다 볼륨을 따로 기억함. UAC 1.0 지원. 공식 제품 페이지, 2026-10-28 Wayback 사본).
공식 웹앱의 ZH1 화면에는 서버를 쓰는 AI PEQ·룸 보정과 펌웨어 업데이트도 있는데, dacctl은 그것을 다루지 않습니다.

## 출처와 검증 상태

| 출처 | 내용 | 신뢰도 |
| --- | --- | --- |
| 공식 웹앱 [Fosi Audio Control Center](https://cc.fosiaudio.com/) (번들 `index-BFhAKBy3.js`의 ZH1 스토어 `zh1Store`(명령 표 `Jt`, PARAMETER 주소 `rn`, 값 표 `AU`·`Ou`·`pp`), `55 AA` 프레임을 만드는 `zh1OtaStore`(`buildFrame`, `parseFrame`, `getParameter`, `setParameter`, 상수 `di`·`xr`·`dm`), 화면 `Zh1View`, `Zh1PageHeader`, `Zh1VolumeArea`, `Zh1FilterPanel`, `Zh1DisplayPanel`, `Zh1PageContent`, `Zh1BandFilterSelect`, 영어 문구 `A9`. `index.html` Last-Modified 2026-12-04, 2026-12-07 내려받음) | 식별, 연결 순서, 컨트롤과 범위, 두 프레임 형식, 쓰기 순서, 응답 해석 | 높음 (제조사 구현). 정적 분석만 함 |
| 공식 제품 페이지 `fosiaudio.com/products/zh1-dac-amp` (2026-10-28 Wayback 사본. 제품 페이지는 자동 요청에 HTTP 429) | 칩, 입출력, 화면·조명, 출력 전환 | 중간 (제조사 설명) |
| Fosi ZH3 제품 페이지의 FAQ | "PO" 출력 = 헤드폰 출력, "R/X", "LO"와 구별 (같은 제조사의 용어) | 중간 (다른 모델의 설명. ZH1의 PO도 같은 뜻으로 추정) |
| dacctl 실기기 테스트 | 없음. ZH1의 응답 바이트를 잡은 자료도 없음 | — |

## 앱별 메뉴 이름

출처: 공식 웹앱의 ZH1 화면과 문구 (2026-12-07). 공식 Android·iOS 앱은 확인하지 않았습니다 (미확인).

| PARAMETER 주소 / 명령 | 공식 웹 (영어) | 공식 웹 (중국어) | dacctl |
| --- | --- | --- | --- |
| `04` 볼륨 | 볼륨 (이름 없이 노브와 슬라이더, 0~99) | — | Volume |
| `00` RCA 게인 | RCA Gain (L, H) | 增益 | RCA Gain (Low, High) |
| `01` 출력 | Output (PO, RCA, ALL, LO. LO에 "RCA 출력이 최대 볼륨" 주의) | 输出 | Output: PO (headphones), RCA, ALL, LO (line out) |
| `05` 필터 | Filter (Min Phase, Apodizing, Fast Linear, Fast Linear LR, Slow Linear, Fast Min, Slow Min, Low Dispersion) | 滤波器 | Digital Filter (같은 이름) |
| `02` 화면 밝기 | BRIGHTNESS (25%, 50%, 75%, 100%) | — | Screen Brightness (25~100 %) |
| `03` 화면 꺼짐 | TIMEOUT (5s, 15s, 30s, 60s, 2Min, 30Min, 60Min) | — | Screen Timeout |
| `08` PEQ 모드 | EQ (ON/OFF), Preset (장치가 보낸 모드 이름) | EQ, 预置 | EQ 패널의 EQ 스위치와 프리셋: Preset 1~6, PEQ 1~3 |
| `8C` | PEQ GAIN (−12~+12 레일) | — | EQ 패널의 Global Gain (−12~0) |
| `8D`/`8E` | FREQUENCY, FILTER, GAIN, Q | — | EQ 밴드 |
| `06`~`14`, `11`~`13` | LIGHTING (조명 모드, 색, 밝기, 감도) | — | 없음 (조명은 다루지 않음) |
| — | SUB, TREBLE, BASS, BYPASS | — | 없음 (화면 상태만 바꾸고 아무것도 보내지 않음) |

## `55 AA` PARAMETER 프레임

공식 앱은 ZH1의 설정을 `77 10`(직접 PARAMETER)이 아니라 펌웨어 업데이트용 스토어(`zh1OtaStore`)의 프레임으로 보냅니다. 스토어에 `77 10` 경로도 있지만 어느 화면도 부르지 않습니다.

| 바이트 | 값 | 비고 |
| --- | --- | --- |
| 0, 1 | `55 AA` | 머리 |
| 2 | `00` | 대상: XMOS(XU316). `03`은 MCU (공식 OTA가 씀. dacctl은 보내지 않음) |
| 3, 4 | `EE 39` | 고정 (`COMMAND`, `DATA_LENGTH` = 57) |
| 5 | `10` | 페이로드 명령 PARAMETER. 같은 프레임의 `00` VERSION, `01` UPDATE, `02` UPDATE_PACKET, `03` UPDATE_TAIL_PACKET은 펌웨어 업데이트용 (**금지**) |
| 6 | `00` GET / `01` SET | |
| 7 | 주소 | 아래 표 |
| 8 | 길이 | dacctl과 공식 화면은 늘 `01` (GET은 읽을 길이) |
| 9.. | 값 | SET만 |
| 10..61 | `00` | |
| 62 | 체크섬 | 바이트 0~61의 합의 하위 8비트 |

예: 볼륨 42 쓰기 `55 AA 00 EE 39 10 01 04 01 2A … 66`, PEQ 모드 읽기 `55 AA 00 EE 39 10 00 08 01 00 … 3F` (가운데는 모두 `00`).

- **응답:** GET에는 장치가 같은 모양의 **입력 리포트** `0x01`로 답합니다 (`55 AA … 10 00 <주소> <길이> <값…>`). 공식 앱은 머리, `EE 39`, 체크섬을 확인하고 명령 `10`·GET·주소로 짝짓고 5초 기다립니다.
  WebHID가 64바이트(앞에 리포트 ID)로 주면 첫 바이트를 뗍니다. SET에는 응답을 기다리지 않고, 정해진 시간 뒤 GET으로 다시 읽습니다.
- **값:** 주소 `00`~`05`의 응답은 길이가 2이면 두 바이트 중 0이 아닌 쪽(둘 다 0이 아니면 앞)을 값으로 봅니다. 주소 `08`은 길이 1이어야 합니다. 길이 4 이상(묶음)은 LED 값을 한꺼번에 읽을 때 씁니다.
- **dacctl:** GET은 `ReplyMatch::Bytes`로 `55 AA`, `EE 39`, `10`, `00`(GET), 주소를 보고 짝짓고(재시도 없이 5초, 공식 앱과 같음), 체크섬이 맞지 않거나 SET 응답·묶음·다른 주소인 입력 리포트는 버립니다.
  프레임은 PARAMETER만 만들 수 있는 함수 하나(`param_frame`)로 만들고, 주소는 아래 일곱 개, 값은 공식 화면이 쓰는 범위 안만 받습니다.

| 주소 | 이름 (공식) | 값 (보내는 것) | 공식 화면의 범위 | dacctl 설정 | 쓰기 뒤 다시 읽기까지 |
| --- | --- | --- | --- | --- | --- |
| `00` | RCA_GAIN | `0` L, `1` H | 두 단추 | `gain` (RCA Gain) | 1000 ms |
| `01` | OUTPUT_MODE | `0` PO, `1` RCA, `2` ALL, `3` LO | 네 단추 | `output` | 1000 ms |
| `02` | BRIGHTNESS | 단계 번호 `0`..`3` = 25, 50, 75, 100 % | 슬라이더 25~100, 25 단위 | `screen_brightness` (%, dacctl이 번호로 바꿈) | 0 |
| `03` | SCREEN_TIMEOUT | 단계 번호 `0`..`6` = 5 s, 15 s, 30 s, 60 s, 2 min, 30 min, 60 min | 슬라이더 7단계 | `screen_timeout` | 0 |
| `04` | VOLUME | `0`..`99` (스토어는 0~100으로 자르지만 노브·슬라이더는 0~99) | 0~99 | `volume` | 1000 ms |
| `05` | FILTER_MODE | `0`..`7` (위 메뉴 이름 표의 순서) | 여덟 단추 | `digital_filter` | 0 |
| `08` | PEQ_MODE | `0` EQ 끔, `1`..`9` EQ 켬 + 모드 `0`..`8` | — | `eq_enabled`, `eq_preset` | 50 ms (공식 화면의 `readbackDelayMs`) |

공식 표에는 `06` LED_BRIGHTNESS, `07` LED_SENSITIVITY도 있고, LED 색 주소 표(`06`~`14`: LED0~2와 FIXED2의 R·G·B)는 **`06`~`08`이 위 주소와 겹칩니다**. dacctl은 `06`, `07`과 LED 주소를 보내지 않습니다.

## 연결 절차

공식 화면(`bootstrapProtocol`)은 단계마다 20 ms를 쉬며 아래를 보냅니다. dacctl도 같은 순서와 간격으로 보냅니다.

| # | 프레임 | 응답 | 쓰는 것 |
| --- | --- | --- | --- |
| 1 | `77 8F` | 기능 리포트 | 장치 정보 `[pid, vid, product, vendor, serial]` (dacctl은 쓰지 않음) |
| 2 | `77 A6` | 기능 리포트 | 펌웨어 버전 (XMOS) |
| 3 | `77 91` | 기능 리포트 | 모드 수. 공식 앱은 `total`을 `predefined`~`predefined + 6`으로 자름 |
| 4 | `77 9E` | 기능 리포트 | `[enable, mode]`. 다음 단계의 PEQ 모드가 덮어씀 (dacctl은 쓰지 않음) |
| 5 | `77 8B 00` … `77 8B <total−1>` | 기능 리포트 | 모드마다 게인과 이름 (모드 사이는 쉬지 않음) |
| 6 | `55 AA … 10 00 08 01` (PEQ 모드 GET) | 입력 리포트 | EQ 켬/끔과 선택된 모드 |
| 7 | `77 8E <mode> 00` … `07` | 기능 리포트 | **EQ가 켜져 있을 때만** 선택된 모드의 8밴드 (밴드 사이 쉬지 않음) |
| 8 | PARAMETER GET `04` | 입력 리포트 | 볼륨 |
| 9 | `77 9F` | 기능 리포트 | 샘플레이트와 형식 (dacctl은 쓰지 않음) |
| 10 | PARAMETER GET `05` | 입력 리포트 | 필터 |
| 11 | PARAMETER GET `00` | 입력 리포트 | RCA 게인 |
| 12 | PARAMETER GET `01` | 입력 리포트 | 출력 |
| 13 | PARAMETER GET `02` | 입력 리포트 | 화면 밝기 |
| 14 | PARAMETER GET `03` | 입력 리포트 | 화면 꺼짐 시간 |

공식 화면이 연결할 때 더 보내지만 **dacctl이 보내지 않는 것**:

- 15단계 LED 값 묶음 읽기 (PARAMETER GET `06`, 길이 15): 조명은 다루지 않습니다.
- `zh1OtaStore`의 MCU 펌웨어 버전 요청 (`55 AA 00 EE 39 00 00 …`, 페이로드 명령 VERSION): 펌웨어 업데이트 경로라 보내지 않습니다.
- `zh1XmosOtaStore`의 XMOS 펌웨어 버전 요청 (`77 A6`, 2단계와 같은 프레임을 한 번 더).
- 1초마다 `77 9F`(샘플레이트) 폴링: 화면 위쪽의 표시용입니다.

7단계에서 공식 앱은 사용자 모드에 범위 밖 밴드(게인 ±30 dB 밖, 주파수 20~20000 Hz 밖)가 있으면 **그 모드를 바로 기본값으로 다시 씁니다**(`8D` ×8).
dacctl은 연결할 때 아무것도 쓰지 않습니다. 그 모드는 읽기 전용으로 두고 경고합니다.

## 설정 필드

| 설정 (`SettingId`) | 읽기 / 쓰기 | 값 | 라벨 (dacctl) | 쓰기 순서 (공식 화면) |
| --- | --- | --- | --- | --- |
| 볼륨 (`volume`) | GET `04` / SET `04 <v>` | `0`..`99` | Volume | SET → 1000 ms → GET |
| RCA 게인 (`gain`) | GET `00` / SET `00 <v>` | `0` L, `1` H | RCA Gain: Low, High | SET → 1000 ms → GET |
| 출력 (`output`) | GET `01` / SET `01 <v>` | `0`..`3` | Output: PO (headphones), RCA, ALL, LO (line out) | SET → 1000 ms → GET |
| 디지털 필터 (`digital_filter`) | GET `05` / SET `05 <v>` | `0`..`7` | Min Phase … Low Dispersion | SET → GET |
| 화면 밝기 (`screen_brightness`) | GET `02` / SET `02 <i>` | 25, 50, 75, 100 % (보내는 값은 `0`..`3`) | Screen Brightness | SET → GET |
| 화면 꺼짐 (`screen_timeout`) | GET `03` / SET `03 <i>` | `0`..`6` | Screen Timeout: 5 seconds … 60 minutes | SET → GET |
| EQ 스위치 (`eq_enabled`) | GET `08` / SET `08 <v>` | 끌 때 `0`, 켤 때 마지막 모드 + 1 (모르면 `1`) | EQ | SET → 50 ms → GET (값이 다르면 멈춤) |
| EQ 프리셋 (`eq_preset`) | GET `08` / SET `08 <m+1>` | `0`..`8` (EQ가 꺼져 있으면 값 없음) | Preset 1~6, PEQ 1~3 | SET → 50 ms → GET (값이 다르면 멈춤) → 8밴드 `8E` |

- 공식 화면은 같은 값을 다시 고르면 보내지 않습니다. dacctl도 같습니다 (EQ 스위치, 켜진 상태의 같은 프리셋).
- 프리셋을 고르면 EQ도 켜집니다 (PEQ 모드가 곧 켬/끔). EQ가 꺼진 상태에서 고르면 공식 화면은 "EQ는 PCM 192 kHz/24 bit까지만 지원" 알림을 한 번 보여 줍니다.
- **출력 LO:** 공식 화면은 LO 단추에 "이 모드에서는 RCA 출력이 최대 볼륨" 주의를 띄웁니다. dacctl은 출력이 LO로 바뀌었다고 장치가 알려 오면(연결 때의 값 제외) 경고합니다 ("In LO mode the RCA output is at maximum volume.").
- 장치가 스스로 보내는 PARAMETER GET 응답(노브 등)과 `77 94`(볼륨) 입력 리포트도 공식 앱처럼 상태에 반영합니다. 언제 오는지는 미확인입니다.
- 공식 화면의 볼륨 경고는 볼륨이 60을 넘을 때 노브에 마우스를 올리면 뜨는 풍선뿐이라 dacctl은 볼륨 경고를 두지 않습니다.
- 스토어의 입력 전환(`B0`), 음소거·모니터(`B1`~`B4`), LED 스위치(`96`)는 어느 화면도 부르지 않습니다. dacctl에도 없습니다.

## EQ

| 항목 | 값 | 출처 |
| --- | --- | --- |
| 모드 | 내장 `0`..`predefined−1`(공식 앱의 기본값 6), 그 뒤가 사용자 모드. PEQ 모드가 `9`까지라 모드는 `8`까지 | 공식 스토어 (`DU`=6, `setEqMode` 0~9) |
| 모드 이름 | 장치가 `8B`로 보냄 (공식 앱은 Preset, Jazz, Pop, Rock, Classic, R&B, 3A Game, Game, Movie, Custom1~6, User1~6을 번역해 표시). 공개 자료가 없어 dacctl은 Preset 1~6, PEQ 1~3으로 부름 (공식 화면의 내보내기 파일 이름이 `zh1_peq<n>`) | 공식 화면. 이름은 미확인 |
| 모드 수 | dacctl은 `91`이 내장 6개, 전체 7~9개일 때만 EQ를 다룸. 그 밖이면 경고하고 EQ를 건드리지 않음 (EQ 스위치는 됨) | dacctl |
| 밴드 수 | 모든 모드 8 | 공식 스토어 |
| 편집 | 사용자 모드만, EQ가 켜져 있을 때만. 주파수 20~20000 Hz 정수, 게인 −12~+12 dB(0.1), Q 0.1~12(0.1), 필터 Bypass·Peak·Low Shelf·High Shelf·Low Pass·High Pass. PEQ GAIN 레일은 −12~+12이지만 쓸 때 반올림해 −50~0으로 자름 | 공식 화면 |
| 쓰기 ("Save") | `8C <mode, gain, 장치가 보낸 이름>`(응답 읽지 않음) → `8B <mode>` → 밴드 0~7마다 `8D`(응답 읽지 않음) → `8E` → 마지막에 `8E` ×8. 사이에 쉬지 않음. **저장 명령(`92`)도 확인도 없음** | 공식 화면 (`syncPeqSnapshot`) |
| 밴드 값 | 주파수는 반올림해 20~20000, 게인 ±30, Q 0.1~12로 자르고 대역폭은 1. 화면은 밴드를 주파수 순으로 정렬해 0번부터 씀 | 공식 스토어 |
| 리셋 | 사용자 모드의 8밴드에 `8D`로 기본값(피킹, 32, 125, 500, 1000, 2000, 4000, 8000, 16000 Hz, Q 0.71, 0 dB, 대역폭 1). `90`은 쓰지 않음 | 공식 스토어 (`resetEqModeToDefault`) |

### dacctl의 EQ

- **Apply to device:** 사용자 모드(PEQ 1~3)가 선택되어 있고 EQ가 켜져 있을 때만 됩니다. 위 "쓰기"와 같은 프레임을 같은 순서로 보냅니다 (게인과 8밴드 모두, 저장 없음).
  모든 밴드를 dacctl에 보이는 값(편집 단위로 반올림: 주파수 1 Hz, 게인·Q 0.1)과 대역폭 1로 씁니다 (공식 화면도 모든 밴드를 반올림해 씀. 리셋 값 Q 0.71은 0.7이 됨).
  꺼져 있던 밴드는 바꾸지 않으면 꺼진 채(종류 `0`)로 씁니다. 밴드를 주파수 순으로 정렬하지 않고 dacctl에 보이는 순서대로 씁니다 (필터를 차례로 거치므로 소리는 같음).
- PEQ GAIN은 −12~0 dB 정수만 받습니다 (공식 화면에서 장치에 실제로 가는 범위).
- 보내기 전에 범위, 유한한 값, 공식 메뉴의 필터인지 검사합니다. 장치에서 읽은 밴드가 그 밖이면 그 모드는 읽기 전용이고, 사용자 모드면 경고합니다.
- EQ를 켤 때 공식 화면은 밴드를 읽지 않지만, dacctl은 프리셋을 고를 때처럼 켜진 모드의 8밴드를 `8E`로 읽습니다 (읽기만 더함).

## 타이밍과 견고성

- `77` 프레임: 응답은 보낸 직후 기능 리포트에서 읽습니다 (100 ms, 읽기 재시도 1회. [공통 문서](hid.md#dacctl-러너의-기능-리포트-응답)).
- PARAMETER GET: 입력 리포트를 5초까지 기다립니다 (공식 앱과 같음). SET 뒤 다시 읽기까지 위 표의 시간(0, 50, 1000 ms)을 쉽니다.
- 볼륨 슬라이더는 다른 장비처럼 드래그 중 100 ms에 한 번 쓰지만, 쓰기 하나가 SET + 1초 + GET이라 그동안의 값은 마지막 하나로 모입니다.

## 안전 수칙

[공통 문서의 안전 수칙](hid.md#안전-수칙)에 더해:

- **`55 AA` 프레임을 보내기로 한 결정 (2026-12-07, Fosi 브랜드 작업에서 정하고 메인 세션이 승인).**
  `55 AA 00 EE 39` 프레임은 ZH1의 펌웨어 업데이트에도 쓰이므로, 원래는 이 프레임을 보내지 않기로 했습니다.
  하지만 공식 ZH1 화면은 설정과 EQ 켬/끔·모드 선택을 모두 이 프레임의 PARAMETER(`10`) 명령으로 읽고 씁니다. `77` 경로만으로는 고른 EQ 모드도 알 수 없습니다.
  그래서 PARAMETER만, 아래 조건으로 보내기로 했습니다:
  - 명령은 PARAMETER(`10`)의 GET·SET만, 주소는 0–5와 8만
  - 값은 공식 범위 안에서만
  - 업데이트·버전·LED 명령은 보내지 않음
  - 드라이버가 만들 수 있는 모든 프레임을 테스트로 확인
- `55 AA` 프레임은 **PARAMETER(`10`)의 GET·SET, 대상 `00`, 위 일곱 주소, 길이 1**만 보냅니다. 같은 프레임의 VERSION·UPDATE 명령(`00`~`03`), 대상 `03`(MCU), LED 주소와 LED 모드 명령(`11`~`13`)은 보내지 않습니다.
  테스트(`zh1_frames_are_only_the_allowed_ones`)가 dacctl이 만들 수 있는 모든 프레임을 돌려 이것을 확인합니다.
- `77` 프레임은 공식 ZH1 화면이 보내는 `8F A6 91 9E 8B 8E 9F 8C 8D`만 보냅니다. XMOS 펌웨어 업데이트(`A7`~`AC`, `AE` 재부팅), `90`, `9B`, `B0`~`B4`는 보내지 않습니다.
- 서버를 쓰는 AI PEQ·룸 보정(마이크 녹음)은 다루지 않습니다.
- 되돌리기: 설정은 원래 값으로 다시 쓰면 됩니다. 사용자 모드는 적용하기 전 값을 기억해 두었다가 다시 적용합니다.

## L3 실기기 검증 계획 (아직 안 함)

1. 연결과 조회만: 위 14단계의 TX와 RX. 특히 PARAMETER GET의 입력 리포트 응답(길이, 값, 체크섬), `91`의 `[total, predefined]`(예상 `[07~09 06]`), 모드 이름.
2. 화면 꺼짐 시간 하나 바꾸고 되돌리기 (소리와 무관): TX `55 AA 00 EE 39 10 01 03 01 <i> … <합>` → TX GET `03` → RX `55 AA … 10 00 03 01 <i>`.
3. 필터 하나 바꾸고 되돌리기, EQ 끄고 켜기 (PEQ 모드 `0` → 이전 모드 + 1).
4. PEQ 1에서 밴드 하나와 PEQ GAIN을 바꾸고 Apply. 다시 꽂아 남는지 (저장 명령이 없음).

## 미해결 항목

- USB product string, `91`이 돌려주는 모드 수와 모드 이름.
- PARAMETER SET에 장치가 입력 리포트로 답하는지 (공식 앱은 기다리지 않음), GET 응답이 얼마나 걸리는지.
- LED 색 주소 `06`~`08`과 LED_BRIGHTNESS·LED_SENSITIVITY·PEQ_MODE 주소가 겹치는 이유 (공식 앱은 PEQ 모드로 `08`을 씀).
- "PO"가 헤드폰 출력, "ALL"이 헤드폰과 RCA 모두인지 (ZH3 제품 FAQ의 용어로 추정).
- `8C`, `8D` 쓰기와 설정 쓰기가 전원을 꺼도 남는지.
- `77 94`(볼륨)과 PARAMETER `04`의 단위가 같은지 (공식 앱은 둘 다 같은 볼륨으로 받음).
- `9E` 응답의 둘째 값(`mode`)의 뜻.
