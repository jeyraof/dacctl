# SHANLING UA6

프로토콜은 [AA 55 HID](aa55.md), 공식 소프트웨어와 식별은 [개요](overview.md)에 있습니다. UA6 II는 [따로](ua6-ii.md) 적습니다.

## 요약

| 항목 | 값 |
| --- | --- |
| 전송 | USB HID (인터페이스 2, 출력 리포트 `0x01` 40바이트로 추정) |
| 식별 정보 | VID `0x20B1`(XMOS), PID `0x3039` 또는 `0x303A`(공식 앱이 UA6·UA6 II 모두에 둘 다 받음), product string `Shanling UA6` |
| 설정이 장치에 저장됨 | 미확인 (배터리가 있는 장비. 제품 페이지 "Battery Capacity: 220mAh") |
| 단계 | L2 (Unverified) |

## 출처와 검증 상태

| 출처 | 내용 | 신뢰도 |
| --- | --- | --- |
| 공식 Android 앱 Eddict Player 2.3.8 (`UA6Activity`, `activity_ua6.xml`, `strings.xml`, 2026-12-07) | 설정 번호, page 배치, 값, 이름 | 공식 앱 정적 분석 |
| 공식 제품 페이지 https://en.shanling.com/product/463 (2026-12-07) | CS43131 DAC 4개, 3.5 mm·4.4 mm 출력, 버튼으로 볼륨 조절("Adjust Volume: Press Top/Bottom"), 공식 앱 화면 그림(Volume 0–100, Gain Low, "Single or Dual DAC", F3 필터, 버전 01.01.00) | 공식 자료 |
| 리뷰 (Prime Audio, Head-Fi) | S/PDIF는 3.5 mm 단자로 나가는 동축 디지털 출력. 장치 메뉴에 DAC 모드(dual/quad), 버튼 모드(DAC volume, track up/down, system volume), S/PDIF on/off | 커뮤니티 자료 |
| 실기기 | 없음 | 미확인 |

## 전송 계층과 프레임

[AA 55 HID](aa55.md#프레임-형식)와 같습니다. 리포트 ID `0x01`, byte 5 = `01`.

## 설정 필드

설정 번호는 쓰기 프레임의 byte 3이자 에코의 byte 3입니다. "읽기"는 page 응답의 byte 위치(리포트 ID를 뺀 오프셋, [AA 55 HID](aa55.md#읽기-parameter-page))입니다.

| 설정 (`SettingId`) | 번호 | 읽기 | 값 | 라벨 |
| --- | --- | --- | --- | --- |
| `volume` | `01` | page 1 byte 3 | 0–100 | 앱의 볼륨 슬라이더(`seekbar_open`, max 100). 앱의 +/− 버튼은 99에서 멈추지만(UA3 화면에서 옮긴 코드) 슬라이더는 100을 보냄 |
| `gain` | `02` | page 1 byte 4 | 0 Low, 1 High | 앱은 양수면 High로 읽음 |
| `digital_filter` | `03` | page 1 byte 5 | 0–4 | F0 Sharp Roll-off, F1 Slow Roll-off, F2 Low Delay Sharp Roll-off, F3 Low Delay Slow Roll-off, F4 Non oversampling |
| `balance` | `04` | page 1 byte 6 | −12–12 (부호 있는 바이트) | 음수는 L, 양수는 R (앱의 "L3", "R2"). 단위 없음 |
| `button_function` | `05` | page 2 byte 3 | 0, 1, 2 | 0 DAC Volume +/− (UA6 자체 볼륨), 1 System Volume +/− (앱 "Volume adjustment +/−", 폰 볼륨), 2 Previous/Next Track (앱 "Up and down", 일부 폰에서 안 될 수 있다는 앱의 안내) |
| `screen_brightness` | `06` | page 2 byte 4 | 0–10 | 앱의 슬라이더 max 10 |
| `screen_rotation` | `07` | page 2 byte 5 | 0–3 | 0°, 90°, 180°, 270° |
| (글꼴) | `08` | page 2 byte 6 | 0–7 (Font1–Font8) | dacctl에서 뺌 (아래) |
| `screen_timeout` | `09` | page 3 byte 3 | 15, 30, 45, 60, 0 | 화면 보호기 초. 0은 끔 (앱 목록의 마지막 "Shut down"/"关闭") |
| `dac_mode` | `0A` | page 3 byte 4 | 0 Dual DAC, 1 Quad DAC | 앱의 스위치 그림이 끔 "Dual", 켬 "Quad" (`ua6_dac_selector`). 제품 페이지 그림의 이름은 "Single or Dual DAC" |
| `coaxial_output` | `0B` | page 3 byte 5 | 0, 1 | 앱 "SPDIF". 3.5 mm 단자의 동축 S/PDIF 출력 (리뷰) |
| `theme_mode` | `0C` | page 3 byte 6 | 0–3 | Default, Far Peak, Inked, Shadow |
| (글꼴 색 R, G, B) | `0D`, `0E`, `0F` | page 4 byte 4–6 | 0–31 | dacctl에서 뺌 (아래) |

**뺀 설정:** 글꼴(`08`)과 글꼴 색(`0D`–`0F`)은 화면 꾸미기용이고, 넣으려면 새 `SettingId`가 넷 필요해서 뺐습니다. 그래서 page 4도 읽지 않습니다.
OTA 업데이트(`layout_ota`)는 [안전 수칙](#안전-수칙)에 따라 구현하지 않습니다.

## 앱별 메뉴 이름

| Eddict (English) | Eddict (中文) | dacctl |
| --- | --- | --- |
| USB Control | USB耳放控制 | (장치 화면) |
| Version | 版本号 | 펌웨어 버전 |
| Volume | 音量 | Volume (`volume`) |
| Gain (Low/High) | 增益 | Gain (`gain`) |
| DAC (스위치 Dual/Quad) | DAC | DAC Mode (`dac_mode`): Dual DAC, Quad DAC |
| Digital filter | 数字滤波器 | Digital Filter (`digital_filter`) |
| Sharp Roll-off(F0) … Non oversampling(F4) | 快速滚降 … 无过采样 | Sharp Roll-off (F0) … Non Oversampling (F4) |
| Channel balance | 声道平衡 | Channel Balance (`balance`) |
| SPDIF | SPDIF | Coaxial Output (`coaxial_output`) |
| Button function settings | 按键功能 | Button Function (`button_function`) |
| DAC Volume +/- | DAC音量 +/- | DAC Volume +/- |
| Volume adjustment +/- | 音量调节 +/- | System Volume +/- |
| Up and down | 上下曲 | Previous/Next Track |
| Screen Orientation | 屏幕方向 | Screen Rotation (`screen_rotation`) |
| Screensaver (15s … 60s, Shut down) | 屏保时间 (…, 关闭) | Screensaver (`screen_timeout`): 15–60 seconds, Off |
| Backlight brightness | 背光亮度 | Screen Brightness (`screen_brightness`) |
| Font Settings | 字体 | (없음) |
| Font color | 字体颜色 | (없음) |
| Background theme: Default, Far Peak, Inked, Shadow | 背景主题: 默认, 远峰, 墨彩, 影界 | Background Theme (`theme_mode`) |
| OTA Upgrade | OTA升级 | (없음) |

## 연결 절차

1. page 0(버전) → page 1 → page 2 → page 3을 차례로 읽습니다. 각 page는 앞 page의 응답이 온 뒤 500 ms 쉬고 보냅니다 ([AA 55 HID](aa55.md#연결-절차)).
2. 공식 앱은 page 3 뒤에 page 4(글꼴 색)도 읽지만 dacctl은 읽지 않습니다.

예 (공식 앱이 보내는 바이트, 리포트 `0x01`, 40바이트 중 앞 6바이트 … 체크섬):

| 단계 | TX | 기대 RX (추정) |
| --- | --- | --- |
| page 0 | `AA 55 10 FF 00 01 … F0` | `AA 55 20 <버전 3바이트> …` |
| page 1 | `AA 55 10 FF 01 01 … EF` | `AA 55 21 <볼륨> <게인> <필터> <밸런스> …` |
| page 2 | `AA 55 10 FF 02 01 … EE` | `AA 55 22 <버튼> <밝기> <회전> <글꼴> …` |
| page 3 | `AA 55 10 FF 03 01 … ED` | `AA 55 23 <화면 보호기> <DAC> <S/PDIF> <테마> …` |
| 화면 밝기 5 | `AA 55 10 06 05 01 … E4` | `AA 55 10 06 05 …` (에코, 추정) |

## 타이밍과 견고성

- page 응답 대기 1000 ms, 재시도 1회, 응답 뒤 500 ms 쉼. 응답이 끝내 없으면 남은 page를 읽지 않습니다.
- 쓰기는 응답을 기다리지 않고, 공식 앱처럼 쓰기 사이에 쉬지 않습니다.

## 안전 수칙

- **S/PDIF 출력이 켜져 있으면** 공식 앱은 볼륨, 게인, DAC, 디지털 필터, 채널 밸런스를 바꾸지 않습니다
  (앱 안내 "When SPDIF output is enabled, volume, gain, DAC, Filters, Channel balance, charging settings are disabled", 볼륨·밸런스·DAC 버튼은 "SPDIF Activated" 알림).
  dacctl도 그동안 이 다섯 설정의 쓰기를 거부합니다 (`NotAllowed`: "turn the coaxial (S/PDIF) output off first"). S/PDIF 상태(page 3)를 읽기 전에는 이 다섯 설정을 쓰지 않습니다.
- S/PDIF를 켜면 3.5 mm 단자가 디지털 출력이 됩니다 (리뷰). 3.5 mm에 이어폰을 꽂은 채 켜지 않도록 실기기 검증 안내에 적습니다.
- 펌웨어 버전이 `FF FF FF`이면 아무것도 보내지 않습니다 ([AA 55 HID](aa55.md#안전-수칙)).
- 실기기 검증은 화면 밝기, 화면 보호기, 테마처럼 소리와 무관한 설정부터 합니다. 게인과 DAC 모드(Quad가 출력이 큼, 리뷰)는 볼륨을 낮춘 뒤 시험합니다.

## 미해결 항목

- [AA 55 HID](aa55.md#미해결-항목)의 리포트 설명자, 응답 머리, 에코 관련 항목.
- 설정이 장치에 저장되는지 (USB를 뽑았다 꽂은 뒤, 배터리가 다 닳은 뒤).
- 볼륨 100을 장치가 받아들이는지 (앱의 +/− 버튼은 99까지).
- 화면 보호기 0이 "화면 보호기 끔"인지 "화면 끔"인지. 장치 메뉴에 15초 단위가 아닌 값이 있는지.
- 버튼 기능 1(System Volume)과 2(Previous/Next Track)에서 장치가 HID 소비자 키를 보내는지, 그 입력 리포트가 같은 인터페이스에 있는지.
- 밸런스 한 단계의 크기(dB).
