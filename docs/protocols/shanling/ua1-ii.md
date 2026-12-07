# SHANLING UA1 II

프로토콜은 [AA 55 HID](aa55.md), 공식 소프트웨어와 식별은 [개요](overview.md)에 있습니다.
공식 앱은 UA1 II를 전용 화면(`UA1SecActivity`)으로 제어합니다. 같은 이름의 UA1(벤더 요청, [지원하지 않음](overview.md#usb-벤더-요청-ua1-ua1-pro-ua2-ua3-ua1s-ua1-plus-ua2-plus-ua4-ua5))과는 프로토콜이 다릅니다.

## 요약

| 항목 | 값 |
| --- | --- |
| 전송 | USB HID (인터페이스 2, 출력 리포트 `0x01` 40바이트로 추정) |
| 식별 정보 | VID `0x20B1`(XMOS), PID `0x3033`(공식 앱의 `Config.USB_UA1II_PID`), product string `Shanling UA1 II`, manufacturer에 `Shanling` |
| 설정이 장치에 저장됨 | 제품 페이지 "Always Saved" (미확인) |
| 단계 | L2 (Unverified) |

## 출처와 검증 상태

| 출처 | 내용 | 신뢰도 |
| --- | --- | --- |
| 공식 Android 앱 Eddict Player 2.3.8 (`UA1SecActivity`: `getDevice`, `readyEndpoint`, `setVal`, `screenOffset`, `onClick`, `onStopTrackingTouch`, `getDigitalFilterList`, `sys_control_command`; `activity_ua1_sec.xml`; `strings.xml`, 2026-12-07) | 설정 번호, page 배치, 값, 이름, 숨긴 항목 | 공식 앱 정적 분석 |
| 공식 제품 페이지 https://en.shanling.com/product/486 (2026-12-07) | Cirrus Logic CS43131 2개, 3.5 mm·4.4 mm 출력, 0.96인치 LCD(둥근 창 안), 버튼 4개, "Complete On-Device Settings"(필터, 게인, 밸런스, "Always Saved"), UAC 1.0 전환 모드, Eddict Player는 Android만 | 공식 자료 |
| 실기기 | 없음 | 미확인 |

## 전송 계층과 프레임

[AA 55 HID](aa55.md#프레임-형식)와 같습니다. 리포트 ID `0x01`, byte 5 = `01`. 공식 앱은 인터페이스가 4개 이상인 장치에서 번호 2인 인터페이스를 claim합니다.

## 설정 필드

설정 번호는 쓰기 프레임의 byte 3이자 에코의 byte 3입니다. "읽기"는 page 응답의 byte 위치(리포트 ID를 뺀 오프셋)입니다.

| 설정 (`SettingId`) | 번호 | 읽기 | 값 | 라벨 |
| --- | --- | --- | --- | --- |
| `volume` | `01` | page 1 byte 3 | 0–100 | 앱의 볼륨 슬라이더(max 100, 라벨 `amp_volume` "Volume"). 지금 볼륨. +/− 버튼은 99에서 멈추고 에코를 기다리지 않음 |
| `gain` | `02` | page 1 byte 4 | 0 Low, 1 High | 앱은 양수면 High로 읽음 |
| `digital_filter` | `03` | page 1 byte 5 | 0–4 | UA6와 같은 CS43131 필터 F0–F4: Sharp Roll-off, Slow Roll-off, Low Delay Sharp Roll-off, Low Delay Slow Roll-off, Non oversampling. 앱은 범위 밖 값을 F0으로 표시 |
| `balance` | `04` | page 1 byte 6 | −12–12 (부호 있는 바이트) | 슬라이더 위치 − 12 |
| `screen_brightness` | `06` | page 2 byte 3 | 0–10 | 앱 "Backlight brightness" |
| `screen_timeout` | `09` | page 2 byte 4 | 10, 20, 30, 40, 50, 60, 0 | 앱 "Screensaver": (항목 번호 + 1) × 10초, 마지막 항목 "Shut down"은 0 ([UA7](ua7.md)과 같음) |
| `screen_rotation` | `07` | page 2 byte 5 | 0–3 | 앱 버튼 "0°", "90°", "180°", "270°"가 0–3을 보냄 (UA6와 같음) |
| (화면 오프셋) | `15` (21) | page 3 byte 3 | 50–60 | 앱 "Screen offset"(屏幕偏移) 슬라이더 0–10에 50을 더해 보냄. dacctl에서 뺌 (아래) |

page 2 byte 6은 쓰지 않습니다 (공식 앱도 읽지 않음). 버튼 기능(`05`)은 이 화면에 없고, 앱은 설정 `05`, `08`, `0B`의 보고를 무시합니다.

**뺀 설정:** 화면 오프셋(`15`)은 이름과 범위(앱 0–10, 보내는 값 50–60)만 알고 무엇을 어느 방향으로 옮기는지는 앱에도 제품 페이지에도 설명이 없습니다.
새 `SettingId`가 필요하고, 앱은 50–60 밖의 보고를 무시하므로 장치가 그런 값을 보낼 때의 뜻도 모릅니다. 실기기로 효과를 확인한 뒤 넣습니다 ([미해결 항목](#미해결-항목)).
그래서 page 3도 읽지 않습니다. OTA 업데이트는 공식 앱이 숨기고(`ll_ota`가 `visibility="gone"`), dacctl도 구현하지 않습니다.

## 앱별 메뉴 이름

| Eddict (English) | Eddict (中文) | dacctl |
| --- | --- | --- |
| USB Control | USB耳放控制 | (장치 화면) |
| Version | 版本号 | 펌웨어 버전 |
| Volume | 音量 | Volume (`volume`) |
| Gain (Low/High) | 增益 | Gain (`gain`) |
| Digital filter | 数字滤波器 | Digital Filter (`digital_filter`) |
| Sharp Roll-off(F0) … Non oversampling(F4) | 快速滚降 … 无过采样 | Sharp Roll-off (F0) … Non Oversampling (F4) |
| Channel balance | 声道平衡 | Channel Balance (`balance`) |
| Screen Orientation: 0°, 90°, 180°, 270° | 屏幕方向 | Screen Rotation (`screen_rotation`) |
| Screen offset | 屏幕偏移 | (없음) |
| Screensaver (10s … 60s, Shut down) | 屏保时间 (…, 关闭) | Screensaver (`screen_timeout`): 10–60 seconds, Off |
| Backlight brightness | 背光亮度 | Screen Brightness (`screen_brightness`) |
| OTA Upgrade (숨김) | OTA升级 | (없음) |

## 연결 절차

1. page 0(버전) → page 1 → page 2를 차례로 읽습니다. 각 page는 앞 page의 응답이 온 뒤 500 ms 쉬고 보냅니다 ([AA 55 HID](aa55.md#연결-절차)).
2. 공식 앱은 이어서 page 3(화면 오프셋)과 page 4(응답을 page로 해석하지 않음)도 읽지만 dacctl은 읽지 않습니다.

예 (공식 앱이 보내는 바이트, 리포트 `0x01`, 40바이트 중 앞 6바이트 … 체크섬):

| 단계 | TX | 기대 RX (추정) |
| --- | --- | --- |
| page 0 | `AA 55 10 FF 00 01 … F0` | `AA 55 20 <버전 3바이트> …` |
| page 1 | `AA 55 10 FF 01 01 … EF` | `AA 55 21 <볼륨> <게인> <필터> <밸런스> …` |
| page 2 | `AA 55 10 FF 02 01 … EE` | `AA 55 22 <밝기> <화면 보호기> <회전> <?> …` |
| 270° 회전 | `AA 55 10 07 03 01 … E5` | `AA 55 10 07 03 …` (에코, 추정) |
| 화면 보호기 끔 | `AA 55 10 09 00 01 … E6` | `AA 55 10 09 00 …` (에코, 추정) |

## 타이밍과 견고성

- page 응답 대기 1000 ms, 재시도 1회, 응답 뒤 500 ms 쉼. 응답이 끝내 없으면 남은 page를 읽지 않습니다.
- 쓰기는 응답을 기다리지 않고, 공식 앱처럼 쓰기 사이에 쉬지 않습니다.

## 안전 수칙

- [AA 55 HID](aa55.md#안전-수칙)와 같습니다. 보내는 설정 번호는 `01`–`04`, `06`, `07`, `09`뿐입니다. 화면 오프셋(`15`)은 보내지 않습니다.
- 쓰기 잠금이 없습니다 (S/PDIF 없음).
- 실기기 검증은 화면 밝기, 화면 보호기, 화면 회전부터 합니다. 게인은 볼륨을 낮춘 뒤 시험합니다.
- 펌웨어 버전이 `FF FF FF`이면 아무것도 보내지 않습니다.

## 미해결 항목

- [AA 55 HID](aa55.md#미해결-항목)의 리포트 설명자, 응답 머리, 에코 관련 항목.
- 화면 오프셋(`15`, 값 50–60, page 3 byte 3)이 무엇을 하는지 (둥근 창 안에서 화면 내용의 위치를 옮기는 것으로 추정), 기본값, 50–60 밖의 값이 오는지.
  실기기로 확인되면 새 `SettingId`와 50을 빼는 값 변환을 더해 넣을 수 있습니다.
- 설정이 장치에 저장되는지 (제품 페이지는 "Always Saved").
- 장치가 볼륨 쓰기의 에코를 보내는지.
- 장치의 버튼 4개가 무엇을 하는지는 장치 쪽 설정입니다. 공식 앱에는 버튼 기능 설정이 없습니다.
- 제품 페이지의 UAC 1.0 전환 모드는 공식 앱에 없습니다. dacctl도 USB 모드 전환은 보내지 않습니다.
