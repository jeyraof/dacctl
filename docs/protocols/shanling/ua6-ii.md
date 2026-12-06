# SHANLING UA6 II

프로토콜은 [AA 55 HID](aa55.md), 공식 소프트웨어와 식별은 [개요](overview.md)에 있습니다.
공식 앱은 UA6와 같은 화면(`UA6Activity`)으로 제어하고 product string이 `Shanling UA6 II`이면 일부 항목을 숨기고 page 배치를 바꿉니다(`isUa6II`). 공통 내용은 [UA6](ua6.md)를 봅니다.

## 요약

| 항목 | 값 |
| --- | --- |
| 전송 | USB HID (인터페이스 2, 출력 리포트 `0x01` 40바이트로 추정) |
| 식별 정보 | VID `0x20B1`(XMOS), PID `0x3039` 또는 `0x303A`(UA6와 같이 둘 다 받음), product string `Shanling UA6 II` |
| 설정이 장치에 저장됨 | 미확인 |
| 단계 | L2 (Unverified) |

## 출처와 검증 상태

| 출처 | 내용 | 신뢰도 |
| --- | --- | --- |
| 공식 Android 앱 Eddict Player 2.3.8 (`UA6Activity`의 `isUa6II` 분기, `ua6ii_dac_selector`, 2026-12-07) | 숨기는 항목, page 배치, 회전 값, 테마 8개, DAC 스위치 Quad/Octo | 공식 앱 정적 분석 |
| 공식 제품 페이지 https://en.shanling.com/product/496 (2026-12-07) | "DACs: 8x CS43131", 3.5 mm·4.4 mm 출력, 0.95인치 OLED, UAC 1.0 / UAC 2.0 | 공식 자료 |
| 실기기 | 없음 | 미확인 |

## UA6와 다른 점

- 공식 앱이 숨기는 것: S/PDIF 스위치(`layout_spdf`), 회전의 90°·270° 버튼, 글꼴, 글꼴 색, OTA 업데이트. dacctl도 이것들을 두지 않습니다.
- 회전: 0°는 `0`, 180°는 `1`을 보냅니다 (UA6는 180°가 `2`).
- DAC 스위치: 끔 "Quad", 켬 "Octo" (`ua6ii_dac_selector`의 `dac_quad`, `dac_octo` 그림). 제품 페이지의 DAC 8개와 맞습니다.
- 테마: "Theme 1" – "Theme 8" (앱의 `ua_theme` + 번호).
- page 배치가 다르고 page 3에서 읽기를 멈춥니다.
- S/PDIF가 없으므로 쓰기 잠금도 없습니다.
- 볼륨 +/− 버튼을 누르면 공식 앱이 에코를 기다리지 않고 스스로 화면 값을 바꿉니다 (UA6는 에코로 바꿈). 장치가 볼륨 에코를 보내지 않을 가능성이 있습니다 (추정).

## 설정 필드

| 설정 (`SettingId`) | 번호 | 읽기 | 값 | 라벨 |
| --- | --- | --- | --- | --- |
| `volume` | `01` | page 1 byte 3 | 0–100 | UA6와 같음 |
| `gain` | `02` | page 1 byte 4 | 0 Low, 1 High | |
| `digital_filter` | `03` | page 1 byte 5 | 0–4 | UA6와 같은 F0–F4 |
| `balance` | `04` | page 1 byte 6 | −12–12 | |
| `screen_brightness` | `06` | page 2 byte 3 | 0–10 | |
| `screen_timeout` | `09` | page 2 byte 4 | 15, 30, 45, 60, 0 | 화면 보호기. 0은 끔 |
| `screen_rotation` | `07` | page 2 byte 5 | 0 (0°), 1 (180°) | |
| `button_function` | `05` | page 2 byte 6 | 0, 1, 2 | UA6와 같음 |
| `dac_mode` | `0A` | page 3 byte 3 | 0 Quad DAC, 1 Octo DAC | |
| `theme_mode` | `0C` | page 3 byte 4 | 0–7 | Theme 1 – Theme 8 |

page 3의 byte 5–6은 쓰지 않습니다 (공식 앱도 읽지 않음).

## 앱별 메뉴 이름

UA6와 같고, 다른 것만 적습니다 ([UA6](ua6.md#앱별-메뉴-이름)).

| Eddict (English) | Eddict (中文) | dacctl |
| --- | --- | --- |
| DAC (스위치 Quad/Octo) | DAC | DAC Mode (`dac_mode`): Quad DAC, Octo DAC |
| Screen Orientation: 0°, 180° | 屏幕方向 | Screen Rotation: 0°, 180° |
| Background theme: Theme1 – Theme8 | 背景主题: 主题1 – 主题8 | Background Theme: Theme 1 – Theme 8 |

## 연결 절차

| 단계 | TX (리포트 `0x01`, 앞 6바이트 … 체크섬) | 기대 RX (추정) |
| --- | --- | --- |
| page 0 | `AA 55 10 FF 00 01 … F0` | `AA 55 20 <버전 3바이트> …` |
| page 1 | `AA 55 10 FF 01 01 … EF` | `AA 55 21 <볼륨> <게인> <필터> <밸런스> …` |
| page 2 | `AA 55 10 FF 02 01 … EE` | `AA 55 22 <밝기> <화면 보호기> <회전> <버튼> …` |
| page 3 | `AA 55 10 FF 03 01 … ED` | `AA 55 23 <DAC> <테마> …` |
| 180° 회전 | `AA 55 10 07 01 01 … E7` | `AA 55 10 07 01 …` (에코, 추정) |

각 page는 앞 page의 응답 뒤 500 ms 쉬고 보냅니다 ([AA 55 HID](aa55.md#연결-절차)).

## 안전 수칙

[AA 55 HID](aa55.md#안전-수칙)와 같습니다. 게인과 DAC 모드(Octo)는 볼륨을 낮춘 뒤 시험합니다.

## 미해결 항목

- [UA6](ua6.md#미해결-항목)와 [AA 55 HID](aa55.md#미해결-항목)의 항목.
- 장치가 볼륨 쓰기의 에코를 보내는지.
- 제품 페이지에 "USB Modes: UAC 1.0 / UAC 2.0"이 있지만 공식 앱에는 UAC 모드 전환이 없습니다 (장치 메뉴에서만 바꾸는 것으로 추정). dacctl도 USB 모드 전환은 보내지 않습니다.
