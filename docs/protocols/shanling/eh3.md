# SHANLING EH3

프로토콜은 [C7 A3 HID](c7a3.md), 공식 소프트웨어와 식별은 [개요](overview.md)에 있습니다.
공식 앱은 EH3를 자기 화면(`EH3_USBActivity`, `EH3Manager`)으로 다루고, 항목 번호가 H7 화면과 다릅니다.

## 요약

| 항목 | 값 |
| --- | --- |
| 전송 | USB HID로 추정 (인터페이스 4, 리포트 ID 없는 8바이트 출력·입력) |
| 식별 정보 | VID `0x20B1`(XMOS), PID `0x301F`, product string `Shanling EH3` |
| 설정이 장치에 저장됨 | 미확인 |
| 단계 | L2 (Unverified) |

## 출처와 검증 상태

| 출처 | 내용 | 신뢰도 |
| --- | --- | --- |
| 공식 Android 앱 Eddict Player 2.3.8 (`EH3_USBActivity`, `EH3Manager`, `activity_eh3_usb.xml`, `strings.xml`, 2026-12-07) | 항목 번호, F0·F1 배치, 목록, 범위, 이름 | 공식 앱 정적 분석 |
| 공식 제품 페이지 https://en.shanling.com/product/440 (2026-12-07) | 제품 사진: 데스크톱 기기, 앞면 화면에 "I2S输入", 뒷면에 IIS/LVDS(HDMI 모양), USB DAC, USB AUDIO, 동축·광 입력, RCA·XLR 출력 (페이지 내용은 그림뿐) | 공식 자료 |
| 실기기 | 없음 | 미확인 |

## 설정 필드

| 설정 (`SettingId`) | 항목 | 읽기 | 값 | 라벨 |
| --- | --- | --- | --- | --- |
| `volume` | `01` (보고는 `0C`도) | F0 byte 2 | 0–100 | 앱 "Volume" 슬라이더 (max 100). + 버튼은 100에서 101을 보냄 |
| `gain` | `03` | F0 byte 4 | 0 Low, 1 Medium, 2 High | 앱의 게인 버튼 셋 (왼쪽 0, 가운데 1, 오른쪽 2) |
| `digital_filter` | `02` | F0 byte 3 | 0–6 | Minimum phase, Linear phase apodizing, Linear phase fast roll-off, Linear phase slow roll-off, Minimum phase fast roll-off, Minimum phase slow roll-off, Minimum phase slow roll-off low dispersion |
| `balance` | `04` | F0 byte 5–6 | −10–10 | 음수는 L, 양수는 R. 슬라이더 위치 − 10 (H 시리즈는 ±12) |
| `screen_brightness` | `09` | F1 byte 4 | 0–9 | 앱 "Backlight brightness" 슬라이더 (max 9). + 버튼은 9에서 10을 보냄 |
| (SyncLink) | `06` | F0 byte 7 | 0, 1 | 뺌 |
| (재생 모드) | `07` | F1 byte 2 | 0–3 | 뺌. Play in order, Repeat once, Shuffle, Repeat |
| (SRC) | `08` | F1 byte 3 | 0–7 | 뺌. Bypass, DSD512, DSD256, DSD128, DSD64, 768000, 384000, 192000 |
| (출력 선택) | `0A` | F1 byte 5 | 0–2 | 뺌. Pre-Output, Line-Out Output, Headphone Output |
| (I2S 입력 모드) | `0B` | F1 byte 6 | 0–4 | 뺌. ET3 Mode, Mode 1, Mode 2, Mode 3, Mode 4 |

뺀 이유는 [C7 A3 HID](c7a3.md#넣지-않은-것)에 있습니다.

- **볼륨 보고:** 앱은 볼륨을 쓴 뒤 `C7 A3 0F …`로 DAC 볼륨을 읽지만(`EH3Manager.getInfoType(12)`), 자기 파서는 항목 1–12만 받아서 `0F` 응답을 버리고 항목 `0C`를 볼륨으로 받습니다.
  dacctl은 `0F`를 보내지 않고, `0C` 보고를 볼륨으로 받습니다.
- EH3 화면에는 화면 방향, 화면 꺼짐 시간, 자동 전원 끄기가 없습니다.

## 앱별 메뉴 이름

| Eddict (English) | Eddict (中文) | dacctl |
| --- | --- | --- |
| USB Control | USB耳放控制 | (장치 화면) |
| Version | 版本号 | 펌웨어 버전 |
| Volume | 音量 | Volume (`volume`) |
| Gain: Low gain, Medium gain, High gain | 增益: 低增益, 中增益, 高增益 | Gain (`gain`): Low, Medium, High |
| Digital filter | 数字滤波器 | Digital Filter (`digital_filter`) |
| Minimum phase … Minimum phase slow roll-off low dispersion | 最小相位, 线性相位变迹, 线性相位快速滚降, 线性相位慢速滚降, 最小相位快速滚降, 最小相位慢速滚降, 最小相位慢速滚降低分散 | Minimum Phase … Minimum Phase Slow Roll-off Low Dispersion |
| Channel balance | 声道平衡 | Channel Balance (`balance`) |
| SRC | SRC | (없음) |
| Play mpde (앱의 오타) | 播放模式 | (없음) |
| Output selection: Pre-Output, Line-Out Output, Headphone Output | 输出选择: 前级输出, 线路输出, 耳机输出 | (없음) |
| SyncLink | SyncLink | (없음) |
| IIS Input Mode | IIS输入模式 | (없음) |
| Backlight brightness | 背光亮度 | Screen Brightness (`screen_brightness`) |

## 연결 절차

[C7 A3 HID](c7a3.md#연결-절차)와 같습니다: `05` → `F0` → `F1` (앱 코드의 이름은 `getInfoType(5)`, `(13)`, `(14)`이고 보내는 바이트는 H7 화면과 같음).

| 단계 | TX | 기대 RX (추정) |
| --- | --- | --- |
| 버전 | `C7 A3 05 00 00 00 00 00` | `C7 A3 05 <major> <minor> <beta> 00 00` |
| F0 | `C7 A3 F0 00 00 00 00 00` | `C7 F0 <볼륨> <필터> <게인> <L> <R> <SyncLink>` |
| F1 | `C7 A3 F1 00 00 00 00 00` | `C7 F1 <재생 모드> <SRC> <밝기> <출력> <I2S 모드> 00` |
| 밝기 9 | `C7 A3 09 09 00 00 00 00` | `C7 A3 09 09 00 00 00 00` (에코, 추정) |

## 안전 수칙

- 출력 선택, SRC, I2S 입력 모드, SyncLink, 재생 모드는 보내지 않습니다.
- 출력이 Line-Out이나 Pre-Out일 때 볼륨이 어떻게 동작하는지 모릅니다. 실기기 검증은 헤드폰 출력에서, 화면 밝기부터 합니다.

## 미해결 항목

- [C7 A3 HID](c7a3.md#미해결-항목)의 항목들.
- 출력 선택이 Line-Out·Pre-Out일 때 볼륨 쓰기가 출력 레벨을 바꾸는지.
- 볼륨 쓰기 뒤 장치가 항목 `01`과 `0C` 중 무엇으로 보고하는지, `0F` 읽기에 답하는지.
- 밝기 10(앱의 + 버튼), 볼륨 101을 장치가 어떻게 처리하는지.
