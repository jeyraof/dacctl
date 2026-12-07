# MOONDROP MM3A

공통 프레임 형식, 명령, 응답 해석, 적용 순서는 [MOONDROP 파라미터 HID 공통 문서](param-hid.md)를 따릅니다. 이 문서는 MM3A 고유의 값만 다룹니다.

## 요약

| 항목 | 값 |
| --- | --- |
| 제품 | 3인치 우퍼와 실크 돔 트위터의 액티브 데스크톱 스피커 한 쌍. USB, 광, 3.5 mm AUX, 블루투스 입력, 디지털 DSP 크로스오버, 앱이나 PC로 PEQ 조정. 중국 판매 2026-07-22 (공개 제품 정보) |
| 전송 | USB HID, 리포트 `0x4B`, 출력 리포트는 설명자 길이까지 채움 ([전송 계층](param-hid.md#전송-계층)) |
| 식별 정보 | VID `0x35D8` / PID `0x012E` (302). product string은 쓰지 않음 (공식 웹앱이 PID로만 고름) |
| 이름 | moondroplab.com에 제품 페이지가 없어(2026-12-07 제품 목록에 없음) 공식 웹앱의 표기 "MM3A" |
| 계열 | 스피커 계열 (공식 웹앱의 오류 문구로는 Bluetrum 칩) |
| 설정이 장치에 저장됨 | 예 (공식 웹앱이 적용과 프리셋 선택 끝에 `01 01 00`으로 플래시에 저장). 실기기 미확인 |
| 조건 | **펌웨어 1.2.3 이상**일 때만 EQ를 읽고 씀 ([펌웨어 조건](param-hid.md#펌웨어-조건-스피커-계열)) |
| 단계 | **L2 (Unverified)**: 공식 웹앱 기준으로 구현, 실기기 미확인. 시뮬레이터 `?demo=moondrop.mm3a` (Monitor 프리셋에서 시작, 펌웨어 "1.2.3"은 지어낸 값) |

## 출처와 검증 상태

| 출처 | 내용 | 신뢰도 |
| --- | --- | --- |
| MOONDROP HUB 공식 웹앱 1.11.2 정적 분석 (2026-12-07) | PID, 모델 설정 (`peqIndex` 63, 8밴드, EQ 번호와 프리셋 4개, PEQ 겹치기, 자동 프리게인과 적용 전 내림, 전체 게인 없음, 장치를 연 뒤 1000 ms 대기, 펌웨어 1.2.3 미만이면 MOONDROP 앱으로 업데이트 요구, 스피커 보정, 서버가 정하는 기능), 프리셋 이름 (영어 문구), 장치 그림 | 높음 (정적 분석) |
| [Gizmochina, 2026-07-20](https://www.gizmochina.com/2026/07/20/moondrop-launches-mm3a-desktop-speakers-with-multi-curved-cabinet-and-dsp-tuning/) (2026-12-07 확인) | 제품 이름, 판매 시작(2026-07-22, 중국), 입력(USB, 광, 3.5 mm AUX, 블루투스), DSP 크로스오버, 앱이나 PC로 PEQ | 공개 제품 정보 (보도) |
| 실기기 테스트 | 없음 | — |

## 설정 필드

| 설정 (`SettingId`) | 명령 | 값 | dacctl 이름 |
| --- | --- | --- | --- |
| `eq_preset` | `0x0F`, `0x01` ([프리셋과 PEQ 겹치기](param-hid.md#프리셋과-peq-겹치기-스피커-계열)) | 아래 표 | EQ Preset (EQ 패널 머리) |
| EQ (`EqSpec`) | `0x0F`, `0x23`, `0x09`, `0x01` | 8밴드, 아래 표 | EQ 패널 |

### 장치 프리셋 (EQ 번호)

| 번호 | 공식 웹앱 이름 (영어) | 공식 설명 | dacctl |
| --- | --- | --- | --- |
| `0` | Monitor | Flat and accurate monitoring, suitable for production and critical listening | 내장 (읽기 전용) |
| `1` | Music | Balanced music listening experience for daily enjoyment | 내장 |
| `2` | Movie | Highlights dialogue and atmosphere, suitable for movies | 내장 |
| `3` | Game | Optimizes positioning and immersion for gaming | 내장 |
| `63` | (PEQ 칸, 공식 웹앱의 편집기) | — | Custom (편집 가능) |

- 프리셋을 고르면 `01 0F 01 <번호>`, `01 01 00`, 그리고 다시 읽기를 보냅니다 (공식 웹앱의 프리셋 선택과 같음. PEQ 겹치기라서 프리게인은 쓰지 않음).
- Custom을 고르면 `01 0F 01 3F`, `01 01 00`, 그리고 다시 읽기를 보냅니다 (공식 웹앱이 PEQ 편집기를 열 때 보내는 것과 같음). dacctl은 EQ 패널을 여는 것만으로는 쓰지 않습니다.
- 프리셋의 밴드 값은 공식 웹앱에 없습니다. dacctl은 장치에서 읽은 밴드(PEQ)를 그대로 보여 줍니다.

### EQ (공식 웹앱의 기본값)

| 항목 | 값 |
| --- | --- |
| 밴드 수 | 8 |
| 주파수 | 20 ~ 20000 Hz, 1 Hz 단위 |
| 게인 | −18 ~ +12 dB, 0.1 dB 단위 |
| Q | 0.1 ~ 10, 0.01 단위 |
| 전체 게인 | 없음 (dacctl EQ 패널의 Global Gain은 0으로 고정) |
| 프리게인 (`0x23`) | 자동 계산해서 씀. 적용할 때 밴드 쓰기 전에 −128 dB(`01 23 02 00 80`)로 내림 |
| 필터 종류 | 피킹, 로우 셸프, 하이 셸프, 로우패스, 하이패스 (계수는 장치가 계산) |
| 기본 밴드 | 20, 54, 144, 386, 1036, 2779, 7455, 20000 Hz, 피킹, Q 0.707, 0 dB |

## 앱별 이름

| 공식 웹앱 (영어) | dacctl |
| --- | --- |
| Presets (Monitor, Music, Movie, Game) | EQ Preset 선택 (내장) |
| Advanced (PEQ 편집기) | EQ 패널 (Custom일 때 편집) |
| 제어판: L/R channel reverse, Auto sleep, Prompt tone | 없음 (서버가 정하는 기능, [구현하지 않음](param-hid.md#서버가-정하는-기능-구현하지-않음)) |
| Speaker calibration | 없음 (범위 밖) |

## 연결 절차

```
80 0C 00              펌웨어 → 1.2.3 미만이거나 숫자 형식이 아니면 여기서 멈추고 경고
80 0F 00              EQ 번호
80 09 02 00 00 … 07   밴드 8개 (각 50 ms)
80 23 00              프리게인
```

공식 웹앱은 장치를 연 뒤 1000 ms 기다리고 펌웨어를 읽습니다 ([연결 절차](param-hid.md#연결-절차)).

## EQ 적용

```
01 0F 01 3F (150 ms)  01 23 02 00 80 (50 ms)  밴드 8개 (각 25 ms)  01 23 02 <자동> (50 ms)  01 01 00 (200 ms)
```

그 뒤 밴드 8개, `80 23 00`, `80 0F 00`을 다시 읽습니다 ([EQ 적용 순서](param-hid.md#eq-적용-순서-공식-웹앱-writeparameters)).

## 안전 수칙

[공통 문서](param-hid.md#안전-수칙)와 같습니다. 펌웨어가 1.2.3보다 낮으면 공식 웹앱은 MOONDROP 앱으로 업데이트하라고만 하고 EQ를 건드리지 않으므로, dacctl도 읽지도 쓰지도 않습니다.
dacctl은 펌웨어 업데이트 명령을 보내지 않습니다 (공식 웹앱에도 이 계열의 업데이트는 구현되어 있지 않음).

## 실기기 확인 기록

없음.

## 미해결 항목

- 실기기 확인 전부 ([공통 문서의 미해결 항목](param-hid.md#미해결-항목)).
- 펌웨어 응답의 형식 (버전 뒤에 남은 바이트가 있으면 dacctl은 EQ를 건드리지 않음).
- PEQ 겹치기의 뜻: 프리셋이 켜져 있을 때 PEQ가 함께 적용되는지, PEQ 칸 63이 프리셋 없는 상태인지.
- `01 04`(오프셋 저장)를 보내지 않을 때 프리게인이 저장되는지.
- 한 쌍 가운데 어느 스피커가 USB HID로 보이는지, 두 스피커에 같은 EQ가 들어가는지.
