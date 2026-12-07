# SHANLING UA7

프로토콜은 [AA 55 HID](aa55.md), 공식 소프트웨어와 식별은 [개요](overview.md)에 있습니다.
공식 앱은 UA7을 다른 브랜드 모델(ONIX XI2, dacctl은 다루지 않음)과 같은 화면(`Xi2Activity`)으로 제어하고, product string이 `Shanling UA7`이면 장치 그림, 디지털 필터 목록, 화면 보호기 목록을 바꿉니다.

## 요약

| 항목 | 값 |
| --- | --- |
| 전송 | USB HID (인터페이스 2, 출력 리포트 `0x01` 40바이트로 추정) |
| 식별 정보 | VID `0x20B1`(XMOS), PID `0x3021`(공식 앱의 `Config.USB_UA7_PID`), product string `Shanling UA7`, manufacturer에 `Shanling` |
| 설정이 장치에 저장됨 | 미확인 |
| 단계 | L2 (Unverified) |

## 출처와 검증 상태

| 출처 | 내용 | 신뢰도 |
| --- | --- | --- |
| 공식 Android 앱 Eddict Player 2.3.8 (`Xi2Activity`: `getDevice`, `readyEndpoint`, `setVal`, `onClick`, `onStopTrackingTouch`, `getDigitalFilterList`, `sys_control_command`; `activity_xi2.xml`; `strings.xml`, 2026-12-07) | 설정 번호, page 배치, 값, 이름, 숨긴 항목 | 공식 앱 정적 분석 |
| 공식 제품 페이지 https://en.shanling.com/product/483 (2026-12-07) | ESS ES9069 DAC, JAN6418 진공관 2개와 "Switch Between Tubes and Transistor", 0.87인치 OLED, 3.5 mm·4.4 mm 출력, UAC 1.0 / UAC 2.0, 출력 사양을 Tube Mode·Transistor Mode로 따로 적음 | 공식 자료 |
| 실기기 | 없음 | 미확인 |

## 전송 계층과 프레임

[AA 55 HID](aa55.md#프레임-형식)와 같습니다. 리포트 ID `0x01`, byte 5 = `01`. 공식 앱은 인터페이스가 4개 이상인 장치에서 번호 2인 인터페이스를 claim합니다.

## 설정 필드

설정 번호는 쓰기 프레임의 byte 3이자 에코의 byte 3입니다. "읽기"는 page 응답의 byte 위치(리포트 ID를 뺀 오프셋)입니다.

| 설정 (`SettingId`) | 번호 | 읽기 | 값 | 라벨 |
| --- | --- | --- | --- | --- |
| `volume` | `01` | page 1 byte 3 | 0–100 | 앱의 볼륨 슬라이더(`seekbar_volume`, max 100, 라벨 `amp_volume` "Volume"). 지금 볼륨. 앱의 +/− 버튼은 99에서 멈추고, 에코를 기다리지 않고 스스로 화면 값을 바꿈 |
| `gain` | `02` | page 1 byte 4 | 0 Low, 1 High | 앱의 스위치 그림(`amy_gain_style`)이 선택이면 High. 앱은 양수면 High로 읽음 |
| `digital_filter` | `03` | page 1 byte 5 | 0–7 | 아래 표. 앱은 범위 밖 값을 F0으로 표시 |
| `balance` | `04` | page 1 byte 6 | −12–12 (부호 있는 바이트) | 슬라이더 위치 − 12. 음수는 L, 양수는 R |
| `button_function` | `05` | page 2 byte 6 | 0, 1, 2 | 0 DAC Volume +/−, 1 System Volume +/−(앱 "Volume adjustment +/−"), 2 Previous/Next Track(앱 "Up and down", "일부 폰에서 안 될 수 있음" 안내). UA6와 같음 |
| `screen_brightness` | `06` | page 2 byte 3 | 0–10 | 앱 "Backlight brightness", 슬라이더 max 10 |
| `screen_rotation` | `07` | page 2 byte 5 | 0 (0°), 1 (180°) | 앱 버튼 "0°", "180°" |
| (글꼴) | `08` | page 3 byte 3 | 0–7 (Font1–Font8) | dacctl에서 뺌 (아래) |
| `screen_timeout` | `09` | page 2 byte 4 | 10, 20, 30, 40, 50, 60, 0 | 앱 "Screensaver" 목록: 항목 번호가 i이면 (i + 1) × 10초, 마지막 항목 "Shut down"(关闭)은 0. UA6의 15초 단위와 다름 |
| `amp_mode` | `0B` | page 3 byte 5 | 0 Transistor, 1 Tube | 앱의 "Tube Mode" 스위치(`ll_mode`, 뷰 이름 `iv_transistor`). 켬(1)이 진공관. 앱은 정확히 1일 때만 켬으로 표시 |
| (DRE) | `15` (21) | page 3 byte 6 | 0, 1 | 앱 레이아웃에서 `ll_dre`가 `visibility="gone"`이고 코드가 다시 보이게 하지 않음. 앱이 보낼 수 없으므로 dacctl에서 뺌 |
| (알 수 없음) | | page 3 byte 4 | | 앱은 로그에만 찍고 쓰지 않음 |

디지털 필터 (`getDigitalFilterList(0)`, product string이 `ONIX XI2`가 아닐 때의 목록. ES9069의 필터 이름):

| 값 | Eddict (English) | Eddict (中文) | dacctl |
| --- | --- | --- | --- |
| 0 | Minimum phase(F0) | 最小相位 | Minimum Phase (F0) |
| 1 | Linear phase apodizing(F1) | 线性相位变迹 | Linear Phase Apodizing (F1) |
| 2 | Linear phase fast roll-off filter(F2) | 线性相位快速滚降 | Linear Phase Fast Roll-off (F2) |
| 3 | Linear phase fast roll-off low-ripple filter(F3) | 低纹波线性相位快速滚降 | Linear Phase Fast Roll-off Low-ripple (F3) |
| 4 | Linear phase slow roll-off filter(F4) | 线性相位慢速滚降 | Linear Phase Slow Roll-off (F4) |
| 5 | Minimum phase fast roll-off filter(F5) | 最小相位快速滚降 | Minimum Phase Fast Roll-off (F5) |
| 6 | Minimum phase slow roll-off filter(F6) | 最小相位慢速滚降 | Minimum Phase Slow Roll-off (F6) |
| 7 | Minimum phase slow roll-off low dispersion(F7) | 最小相位慢速滚降低分散 | Minimum Phase Slow Roll-off Low Dispersion (F7) |

**뺀 설정:** 글꼴(`08`)은 UA6와 같은 이유(화면 꾸미기, 새 `SettingId`가 필요함)로 뺐습니다. DRE(`15`)는 공식 앱이 숨겨서 보내지 않는 설정이라 뺐습니다.
OTA 업데이트(`ll_ota`, 화면에 보임)는 [안전 수칙](#안전-수칙)에 따라 구현하지 않습니다.

## 앱별 메뉴 이름

| Eddict (English) | Eddict (中文) | dacctl |
| --- | --- | --- |
| USB Control | USB耳放控制 | (장치 화면) |
| Version | 版本号 | 펌웨어 버전 |
| Volume | 音量 | Volume (`volume`) |
| Gain (Low/High) | 增益 | Gain (`gain`) |
| Tube Mode (스위치) | 电子管模式 | Amp Mode (`amp_mode`): Transistor, Tube |
| Font Settings | 字体 | (없음) |
| Digital filter | 数字滤波器 | Digital Filter (`digital_filter`) |
| Channel balance | 声道平衡 | Channel Balance (`balance`) |
| Button function settings | 按键功能 | Button Function (`button_function`) |
| DAC Volume +/- | DAC音量 +/- | DAC Volume +/- |
| Volume adjustment +/- | 音量调节 +/- | System Volume +/- |
| Up and down | 上下曲 | Previous/Next Track |
| Screen Orientation: 0°, 180° | 屏幕方向 | Screen Rotation (`screen_rotation`): 0°, 180° |
| Screensaver (10s … 60s, Shut down) | 屏保时间 (…, 关闭) | Screensaver (`screen_timeout`): 10–60 seconds, Off |
| Backlight brightness | 背光亮度 | Screen Brightness (`screen_brightness`) |
| OTA Upgrade | OTA升级 | (없음) |
| DRE Mode (숨김) | DRE模式 | (없음) |

## 연결 절차

1. page 0(버전) → page 1 → page 2 → page 3을 차례로 읽습니다. 각 page는 앞 page의 응답이 온 뒤 500 ms 쉬고 보냅니다 ([AA 55 HID](aa55.md#연결-절차)).
2. 공식 앱은 page 3 뒤에 page 4도 읽지만 `Xi2Activity`는 page 4 응답(`24`)을 page로 해석하지 않습니다 (그 바이트를 에코처럼 읽음). dacctl은 page 4를 읽지 않습니다.

예 (공식 앱이 보내는 바이트, 리포트 `0x01`, 40바이트 중 앞 6바이트 … 체크섬):

| 단계 | TX | 기대 RX (추정) |
| --- | --- | --- |
| page 0 | `AA 55 10 FF 00 01 … F0` | `AA 55 20 <버전 3바이트> …` |
| page 1 | `AA 55 10 FF 01 01 … EF` | `AA 55 21 <볼륨> <게인> <필터> <밸런스> …` |
| page 2 | `AA 55 10 FF 02 01 … EE` | `AA 55 22 <밝기> <화면 보호기> <회전> <버튼> …` |
| page 3 | `AA 55 10 FF 03 01 … ED` | `AA 55 23 <글꼴> <?> <진공관> <DRE> …` |
| 화면 보호기 50초 | `AA 55 10 09 32 01 … B4` | `AA 55 10 09 32 …` (에코, 추정) |
| 트랜지스터 모드 | `AA 55 10 0B 00 01 … E4` | `AA 55 10 0B 00 …` (에코, 추정) |

## 타이밍과 견고성

- page 응답 대기 1000 ms, 재시도 1회, 응답 뒤 500 ms 쉼. 응답이 끝내 없으면 남은 page를 읽지 않습니다.
- 쓰기는 응답을 기다리지 않고, 공식 앱처럼 쓰기 사이에 쉬지 않습니다.

## 안전 수칙

- [AA 55 HID](aa55.md#안전-수칙)와 같습니다. 보내는 설정 번호는 위 표에서 dacctl이 쓰는 것(`01`–`07`, `09`, `0B`)뿐입니다. 글꼴(`08`)과 DRE(`15`)는 보내지 않습니다.
- 공식 앱의 UA7 화면에는 S/PDIF 스위치도 쓰기 잠금도 없습니다 (`spdif_toast`를 띄우는 메서드가 있지만 부르는 곳이 없음).
- 실기기 검증은 화면 밝기, 화면 보호기, 화면 회전처럼 소리와 무관한 설정부터 합니다.
  게인과 앰프 모드(진공관 ↔ 트랜지스터)는 볼륨을 낮춘 뒤 시험합니다. 진공관 모드는 THD+N이 0.15 %로 트랜지스터 모드(0.0006 %)와 소리가 다릅니다 (제품 페이지 사양).
- 펌웨어 버전이 `FF FF FF`이면 아무것도 보내지 않습니다.

## 미해결 항목

- [AA 55 HID](aa55.md#미해결-항목)의 리포트 설명자, 응답 머리, 에코 관련 항목.
- 설정이 장치에 저장되는지.
- 앰프 모드를 바꿀 때 장치가 소리를 잠시 끊거나 진공관 예열 시간이 있는지, USB 연결이 유지되는지.
- page 3 byte 4가 무엇인지 (공식 앱은 로그에만 찍음).
- DRE(`15`)를 장치가 받는지, 무엇을 하는지. 공식 앱이 숨긴 이유.
- 장치가 볼륨 쓰기의 에코를 보내는지 (앱의 +/− 버튼은 에코를 기다리지 않음).
- 화면 보호기에 10초 단위가 아닌 값이 오는지 (앱은 60초 미만의 5초 단위 값도 그대로 표시함).
- 제품 페이지의 "USB Modes: UAC 1.0 / UAC 2.0" 전환은 공식 앱에 없습니다 (장치 메뉴에서만 바꾸는 것으로 추정). dacctl도 보내지 않습니다.
