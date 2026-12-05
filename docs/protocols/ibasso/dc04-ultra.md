# iBasso DC04 Ultra

공통 프레임 형식, 응답 매칭, 쓰기 규칙, EQ 프로토콜은 [HID64 공통 문서](hid64.md)를 따릅니다. 이 문서는 DC04 Ultra 고유의 필드 의미만 다룹니다.

## 요약

| 항목 | 값 |
| --- | --- |
| 프로토콜 | [iBasso HID64](hid64.md) (리포트 `0x4B`, 63바이트) |
| VID / PID | `0x0661` / `0x0883`, `0x0884`, `0x088A` |
| USB product string | 공식 웹앱에 없음 (dacctl은 PID로만 찾음) |
| 공식 웹앱의 이름 | DC04U. PID `0x088A`는 "DC04U 7.1", `0x0883`·`0x0884`는 FPGA 버전 첫 숫자가 3 이상이면 "DC04U HiFi" (표시만 다름) |
| 설정이 장치에 저장됨 | 예 (웹앱 `persistsSettings: true`, 미확인) |
| 단계 | **L2 (Unverified)**: 공식 웹앱을 따라 구현했고 실제 장비로 확인하지 않음. 시뮬레이터 `?demo=ibasso.dc04-ultra` |

제품 이름은 iBasso 제품 페이지(`https://ibasso.com/product/dc04ultra/`)를 따릅니다.

## 출처와 검증 상태

| 출처 | 내용 | 신뢰도 |
| --- | --- | --- |
| 공식 iBasso UAC 웹앱 (번들 `index-CGS7YA-J.js`, 화면 `Dc04uView-CFLnaOIU.js`, 2026-12-06) | 장치 표, 필드 배치, 보여 주는 설정, 라벨, 값 | 높음 (제조사 구현) |
| [dum1pr0/ibasso-control](https://github.com/dum1pr0/ibasso-control) | 실제 DC04 Ultra(펌웨어 `1.54.30`)에서 모든 섹션과 EQ 슬롯 세 개를 읽고, 화면 꺼짐 시간을 써서 되돌림. 쓰기 확인 프레임 하나와 쓰기 누락(약 1/5) 기록 | 중간 (커뮤니티. dacctl 미확인) |
| dacctl 실기기 테스트 | 없음 | — |

## 앱별 메뉴 이름

출처: 공식 웹앱 번들의 영어·중국어 문구 (2026-12-06). 공식 Android 앱 화면은 확인하지 않았습니다 (미확인).

| 필드 | 공식 웹 (영어) | 공식 웹 (중국어) | dacctl |
| --- | --- | --- | --- |
| 볼륨 `10` F0/F1 | Volume | 音量 | Volume |
| 필터 `20` F0 | Digital Filter | 数字滤波器 | Digital Filter |
| 필터 `20` F1 | Equalizer (Built-in EQ, Custom EQ) | 均衡器 | EQ 패널의 EQ 스위치와 프리셋 (`eq_enabled`, `eq_preset`) |
| 필터 `20` F2 | DRE Dynamic Range | DRE 动态增强 | DRE Dynamic Range |
| 코덱 `30` F0 | Coax Output | 同轴输出 | Coaxial Output |
| 코덱 `30` F1 | Channel Balance | 声道平衡 | Channel Balance |
| 코덱 `30` F2 | Gain Level | 增益挡位 | Gain Level |
| 화면 `40` F0 | Screen Orientation | 屏幕方向 | Screen Rotation |
| 화면 `40` F1 | Amp OP Voltage | 耳放电压 | Amp OP Voltage |
| 화면 `40` F2 | Screen Timeout | 熄屏时间 | Screen Timeout |
| 화면 `40` F3 | Device Language | 设备显示语言 | Device Language |
| 화면 `40` F4 | Device Theme Color | 设备主题颜色 | Device Theme Color |
| UAC `50` F0 | UAC Version (표시만) | UAC 版本 | 없음 (보존) |
| UAC `50` F1 | DAC Analog Supply | DAC 模拟供电 | DAC Analog Supply |
| UAC `50` F2 | Recording | 录音 | Recording |
| UAC `50` F3 | Theme Mode | 主题模式 | Theme Mode |
| UAC `50` F4 | 화면에 없음 (웹앱 내부 이름 brightness) | — | 없음 (보존) |

## 설정 필드

"보존"은 조회한 값을 그대로 다시 쓰는 필드입니다 ([read-modify-write](hid64.md#섹션-쓰기-규칙-read-modify-write)).

### 볼륨 (`10`)

`0`..`100`. 조회 응답 F0(왼쪽)을 씁니다. 쓰기 `01 3F 08 01 10 <v> <v>`.

### 필터 (`20`), 쓰기 CMD `11`

| 필드 | 설정 | 값 |
| --- | --- | --- |
| F0 | 디지털 필터 (`digital_filter`) | 아래 표 |
| F1 | EQ 번호 | `0` 꺼짐, `1`..`7` 내장 프리셋, `8`..`10` Custom 1..3 ([EQ](hid64.md#eq)) |
| F2 | DRE (`dre`) | `0` Off, `1` On, `2` Optimized |

| 값 | DC04U 화면 라벨 | 웹앱의 `phase` 묶음 라벨 (dacctl) |
| --- | --- | --- |
| `0` | PhaseComp Fast RollOff | Phase-comp Fast |
| `1` | PhaseComp Slow RollOff | Phase-comp Slow |
| `2` | LowLat Fast RollOff | Low-lat Fast |
| `3` | LowLat Slow RollOff | Low-lat Slow |
| `4` | NOS | NOS |

웹앱은 DC-Tonfa와 같은 필터 묶음(`phase`)으로 분류합니다. dacctl은 그 묶음의 짧은 라벨을 씁니다. 장치 화면 표기(D1..D5 등)는 미확인입니다.

### 코덱 (`30`), 쓰기 CMD `19`

| 필드 | 설정 | 값 |
| --- | --- | --- |
| F0 | 동축 출력 (`coaxial_output`) | `0` 끔, `1` 켬 |
| F1 | 채널 밸런스 (`balance`) | 장치 `0`..`20`, 가운데 `10`. dacctl은 `-10`..`+10` (장치 값 − 10, 음수가 왼쪽) |
| F2 | 게인 (`gain`) | `0` Low, `1` Mid, `2` High |

### 화면 (`40`), 쓰기 CMD `19`

| 필드 | 설정 | 값 |
| --- | --- | --- |
| F0 | 화면 회전 (`screen_rotation`) | `0` Normal (0°), `1` Flipped (180°) |
| F1 | 앰프 OP 전압 (`op_voltage`) | 장치 `0`..`20` = 4.0 ~ 6.0 V (0.1 V 단위). dacctl은 0.1 V 단위 `40`..`60` (장치 값 + 40), 표시 `V` 소수 한 자리 |
| F2 | 화면 꺼짐 시간 (`screen_timeout`) | `0` 10초, `1` 20초, `2` 30초, `3` 항상 켜짐 |
| F3 | 장치 언어 (`device_language`) | `0` English, `1` 中文, `2` 日本語 |
| F4 | 테마 색 (`theme_color`) | `0` Pink, `1` Gold, `2` Yellow, `3` Green, `4` Cyan, `5` Blue, `6` Purple |

- OP 전압: 웹앱 슬라이더의 범위가 4.0 ~ 6.0 V이고 눈금은 4.0, 4.2, …, 6.0입니다. 슬라이더 값은 0.1 V 단위입니다.
- 테마 색: 웹앱이 보여 주는 색은 순서대로 `#E95280`, `#C8A04A`, `#FFDD00`, `#6CE06E`, `#00DDFF`, `#4E7BEE`, `#9B6EF5`입니다.

### UAC (`50`), 쓰기 CMD `21`

| 필드 | 설정 | 값 |
| --- | --- | --- |
| F0 | USB 오디오 모드 | **보존.** `0` UAC 1.0, `1` UAC 2.0, `2` UAC 7.1 (PID `0x088A`). 웹앱은 표시만 함 |
| F1 | DAC 아날로그 전원 (`amp_mode`) | `0` Class AB, `1` Class H |
| F2 | 녹음 (`mic_input`) | `0` 끔, `1` 켬 |
| F3 | 테마 모드 (`theme_mode`) | `1` Static, `0` Dynamic (웹앱의 순서) |
| F4 | 화면 밝기로 추정 (웹앱 내부 이름 brightness) | **보존** |

- 웹앱의 로그 문구와 화면 라벨이 다른 필드가 둘 있습니다. dacctl은 사용자가 보는 화면 라벨을 따릅니다.
  - F1: 로그는 `0` "Class D", `1` "Class A", 화면은 `0` Class AB, `1` Class H.
  - F3: 로그는 `1` "动态"(동적), 화면은 `1` Static, `0` Dynamic. 어느 쪽이 맞는지는 미확인입니다.

### EQ

[HID64 공통 문서의 EQ](hid64.md#eq)와 같습니다. 10밴드, Custom 1..3(장치 슬롯 7..9)만 편집할 수 있고, 내장 프리셋 7개는 고르기만 합니다.

### 읽기 전용 정보

| 항목 | 얻는 방법 |
| --- | --- |
| FPGA(펌웨어) 버전 | `80 3F 08 58 F0` ([형식](hid64.md#fpga-버전)). 커뮤니티 기록: `1.54.30` |
| UAC 버전 | UAC 섹션 F0. 웹앱은 `UAC1`, `UAC2`, `UAC-7.1`로 표시. dacctl은 표시하지 않음 |

## 초기화 순서

[공통 문서](hid64.md#연결-절차)와 같습니다: FPGA 버전, 볼륨, 필터, 코덱, 화면, UAC, Custom 1..3의 밴드 10개씩.

## 예시

커뮤니티가 실제 DC04 Ultra에서 받은 화면 섹션 쓰기 확인 (ibasso-control, 펌웨어 `1.54.30`. dacctl 캡처 아님):

```
00 3F 08 00 40 00 05 02 00 04    회전 0, OP 전압 5 (4.5 V), 꺼짐 시간 2 (30초), 언어 0, 색 4 (Cyan)
```

이 화면 섹션에서 꺼짐 시간을 항상 켜짐으로 바꾸는 쓰기:

```
01 3F 08 19 40 00 05 03 00 04
```

코덱 섹션이 `00 0A 01`(동축 끔, 가운데, Mid)일 때 게인을 High로:

```
01 3F 08 19 30 00 0A 02
```

UAC 섹션이 `01 00 00 01 05`일 때 녹음을 켜기 (F0과 F4는 그대로):

```
01 3F 08 21 50 01 00 01 01 05
```

## 넣지 않은 것

| 항목 | 이유 |
| --- | --- |
| UAC 1.0/2.0, 7.1 전환 (UAC 섹션 F0) | 웹앱 코드에는 있지만 화면에서 부르지 않음. USB 구성이 바뀌는 설정이라 보존만 함 |
| UAC 섹션 F4 (밝기로 추정) | 화면에 없음 |
| "DC04U HiFi", "DC04U 7.1" 이름 구분 | 표시만 다르고 프로토콜은 같음 |
| 공식 추천 EQ 프리셋 | 제조사 서버 파일이라 내려받지 않음 |
| 내장 프리셋의 밴드 값 | 장치에서 읽을 수 없음 (웹앱의 그림은 표시용 고정 값) |

## 미해결 항목

- 실제 장비로 확인한 것이 없습니다. 커뮤니티의 DC04 Ultra 기록(응답 형식, 쓰기 확인, 쓰기 누락)과 공식 웹앱만 근거입니다.
- OP 전압, DAC 아날로그 전원, DRE가 소리에 주는 영향과, 바꿀 때 장치가 잠깐 소리를 끊는지.
- 녹음을 켜면 장치가 USB에 다시 연결되는지 (추정).
- UAC 섹션 F4의 뜻.
- 테마 모드 `0`/`1`의 뜻 (웹앱 화면 라벨과 로그 문구가 반대).
- 장치에서 직접 바꾼 설정을 장치가 알려 주는지 (자발 보고).

## 실기기 확인 기록

없음. Verified로 올리는 절차는 [새 장비 추가 안내서](../../adding-a-device.md#verified와-unverified)에 있습니다.
