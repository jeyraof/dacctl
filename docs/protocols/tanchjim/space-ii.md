# TANCHJIM SPACE II

공통 프레임 형식, 명령, 응답 해석은 [TANCHJIM TTGK 공통 문서](ttgk.md)를 따르고, DAC 설정 명령은 그 문서의 [SPACE 계열](ttgk.md#space-계열-dac-설정)에 있습니다.
이 문서는 SPACE II의 식별 정보와, SPACE 계열 세 모델(SPACE II, [SPACE PRO](space-pro.md), [SPACE PRO AT](space-pro-at.md))이 함께 쓰는 설정 범위를 다룹니다.
공식 앱은 세 모델을 같은 코드로 다룹니다 (`DeviceInfoHelper.isSPACEII`).

## 요약

| 항목 | 값 |
| --- | --- |
| 전송 | USB HID, 리포트 ID `0x4B` ([TTGK](ttgk.md)) |
| 식별 정보 | VID `0x3302` / PID `0x4381` (공식 앱의 PID 표에만 있음, 미확인), product string `TANCHJIM-SPACE II` (공식 앱) |
| 하드웨어 | USB-C → 3.5 mm 단일 종단 + 4.4 mm 밸런스 동글. PCM 32 bit/384 kHz, 3.5 mm 2 Vrms / 4.4 mm 4 Vrms, 최대 235 mW@32 Ω, UAC 1.0/2.0 (공식 제품 페이지). DRE 설명에 "431xx 칩" (공식 앱) |
| 설정이 장치에 저장됨 | EQ, 마이크 게인은 예로 추정 (공식 앱이 저장 프레임을 보냄). 게인·필터·DAC 출력 모드·DRE·밸런스는 미확인 (앱이 저장 프레임을 보내지 않음) |
| 단계 | **L2 구현 (Unverified)**: 게인, 디지털 필터, 마이크 게인, DAC 출력 모드, DRE 최적화, 채널 밸런스, 10밴드 PEQ와 전체 게인, 펌웨어 버전. 공식 Android 앱 2.5.8 기준. 볼륨은 제공하지 않음 ([아래](#볼륨을-제공하지-않는-이유)) |

## 출처와 검증 상태

| 출처 | 내용 | 신뢰도 |
| --- | --- | --- |
| 공식 TANCHJIM Android 앱 2.5.8 (2026-12-07 받음), 정적 분석 | product string, PID 표, 장치 화면의 조회·쓰기, 값의 뜻, 범위, 밴드 수, 초기화 EQ, 메뉴 이름 | 높음 (제조사 구현) |
| 공식 제품 페이지 https://tanchjim.com/products/dac/space-ii/ (2026-12-07) | 하드웨어 사양, 제품 사진 | 높음 |
| devicePEQ SPACE PRO 실기기 기록 (2026-05-03) | 같은 계열의 SPACE PRO가 EQ·버전·전체 게인에 TTGK대로 답함 ([SPACE PRO](space-pro.md)) | 실기기 기록 (커뮤니티, 다른 모델) |
| dacctl 실기기 테스트 | 없음 | — |

## 앱별 메뉴 이름

출처: 공식 Android 앱 2.5.8의 영어·중국어 문자열과 장치 화면 배치 (2026-12-07). 공식 웹앱은 없습니다. SPACE PRO, SPACE PRO AT도 같습니다.

| 필드 | 공식 Android 앱 (영어 / 중국어) | dacctl |
| --- | --- | --- |
| 볼륨 (`0x85`) | Current volume / 当前音量 (0 ~ 100 %) | 없음 ([아래](#볼륨을-제공하지-않는-이유)) |
| 게인 (`0x19`) | Gain / 增益, 대화 상자 Gain setting: Low gain 2Vrms, High gain 4Vrms / 低增益 2Vrms, 高增益 4Vrms | Gain (게인): Low, High (낮음, 높음) |
| 디지털 필터 (`0x11`) | Wave filter / 滤波器, 대화 상자 Filter settings | Digital Filter (디지털 필터), 선택지는 앱의 영어 이름 그대로 |
| 마이크 게인 (`0x02`) | Microphone Gain Setting / 麦克风增益设置 | Microphone Gain (마이크 게인) |
| DAC 출력 모드 (`0x1D`) | DAC mode / DAC输出模式: Class AB, Class H | DAC Output Mode (DAC 출력 모드): Class AB, Class H (AB급, H급) |
| DRE (`0x32`) | DAC DRE optimization / DAC DRE优化 (스위치) | DRE Optimization (DRE 최적화, 스위치) |
| 채널 밸런스 (`0x16`) | Channel balance / 声道平衡 (L, R) | Channel Balance (채널 밸런스) |
| EQ 편집 화면 | EQ Customize (Sound Settings 안) | Parametric EQ (파라메트릭 EQ) |
| EQ 전체 게인 (`0x03`) | Preamp | Global Gain (전체 게인) |
| 펌웨어 버전 | `V1.0`처럼 V를 붙임 | `1.0` |

## 지원 기능

| 기능 | 공식 앱 | dacctl |
| --- | --- | --- |
| 볼륨 | 있음 (놓을 때 씀, 저장 프레임 `01 04` 포함) | 없음 ([아래](#볼륨을-제공하지-않는-이유)). 운영 체제의 볼륨을 씀 |
| 게인, 디지털 필터, DAC 출력 모드, DRE 최적화 | 있음 | 구현 |
| 채널 밸런스 | 있음 (±127 dB, 1 dB 단위) | 구현 (±47 dB) |
| 마이크 게인 (−15 ~ +15 dB) | 있음 | 구현. 슬라이더를 놓을 때만 씀 (매번 플래시에 저장됨) |
| 10밴드 PEQ와 전체 게인 | 있음 (EQ Customize) | 구현 (피킹만). 적용은 버튼으로만, 매번 플래시에 저장됨 |
| 공식 프리셋, 커뮤니티 EQ, AutoEQ | 있음 (TANCHJIM 서버에서 받음) | 없음 (dacctl은 제조사 서버를 쓰지 않음) |
| 게임 EQ (게임 목록, 가상 서라운드, 전술 인식) | 있음 (서버 목록과 앱에 든 EQ, 일반 EQ 적용 순서로 씀) | 없음 ([공통 문서](ttgk.md#eq의-차이)) |
| 펌웨어 업데이트 | 있음 (장치 관리 화면의 버전) | 범위 밖 ([안전 수칙](ttgk.md#안전-수칙)) |

## 설정 필드

SPACE PRO, SPACE PRO AT도 같습니다. 명령과 바이트는 [공통 문서](ttgk.md#space-계열-dac-설정)에 있습니다.

| 설정 (`SettingId`) | 위치 | 값 | 라벨 |
| --- | --- | --- | --- |
| `Gain` | `80 19` `byte3` / `01 19 01 <v>` | `0` Low (앱: Low gain 2Vrms), `1` High (High gain 4Vrms) | Gain |
| `DigitalFilter` | `80 11` `byte3` / `01 11 01 <v>` | `1` Low latency fast steep descent, `2` Fast descent with phase compensation, `3` Low latency slow descent, `4` Slow descent with phase compensation, `5` Non over-sampling filter | Digital Filter |
| `MicGain` | `80 02` `byte4` (int8) / `01 02 02 00 <dB>` + `01 0A …` + `01 01` | −15 ~ +15 dB, 1 dB 단위 (TTGK 장비의 마이크 게인 화면) | Microphone Gain |
| `AmpMode` | `80 1D` `byte3` / `01 1D 01 <v>` | `0` Class AB, `1` Class H | DAC Output Mode |
| `Dre` | `80 32` `byte3` / `01 32 01 <v>` | 스위치. **켬 = `00`, 끔 = `01`** | DRE Optimization |
| `Balance` | `80 16 02 <채널>` `byte5` (int8 dB) / `01 16 04 <채널> <lo> <hi>` 두 번 | −47 ~ +47 dB, 1 dB 단위. 음수는 왼쪽으로 기움(오른쪽 채널을 줄임) | Channel Balance |

- **`SettingId` 선택:** Class AB/Class H는 헤드폰 앰프 전원의 등급이라 iBasso의 "DAC Analog Supply"와 같은 `AmpMode`를 씁니다 (`DacMode`가 아님).
  DRE는 `Dre`를 스위치(`Toggle`)로 씁니다. iBasso의 DRE(끔/켬/최적화 선택)와 라벨이 다릅니다.
- **게인:** 공식 앱은 "Low gain 2Vrms", "High gain 4Vrms"라고 부르지만, 공식 제품 페이지는 출력 전압을 3.5 mm 2 Vrms, 4.4 mm 4 Vrms로 적습니다.
  게인과 출력 단자의 관계는 미확인이라 dacctl은 Low, High라고만 씁니다.
- **밸런스 범위:** 앱의 슬라이더는 TTGK 장비에서 ±127 dB, 1 dB 단위입니다. 같은 WalkPlay 계열인 NiceHCK Octave가 48 dB 이상 줄이는 값을 제대로 처리하지 못했으므로
  ([Octave](../nicehck/octave.md)), 실기기로 확인하기 전까지 ±47 dB로 둡니다. 47 dB이면 이미 한쪽이 거의 들리지 않습니다. 장치가 그보다 큰 값을 돌려주면 ±47로 보여 줍니다.
- **모르는 값:** 응답이 위 범위나 선택지에 없으면 dacctl은 그 설정을 모르는 채로 두고 쓰지 않습니다.
- **DRE의 펌웨어 조건:** 앱의 "펌웨어를 올려야 DRE 최적화를 쓸 수 있다"는 안내(`dre_need_ota`)와 버전 검사는 LUNA와 첫 SPACE에만 해당하고, SPACE 계열은 언제나 스위치를 보여 줍니다.
  dacctl도 언제나 보여 줍니다.

### 볼륨을 제공하지 않는 이유

공식 앱의 볼륨 (`Space2Command`, 장치 화면의 Current volume):

| 항목 | 공식 앱 |
| --- | --- |
| 읽기 | `80 85`, 응답 `byte3` = 0 ~ 60. 장치 화면을 열 때 버전 다음에 읽고, DAC 출력 모드 응답 뒤 2초부터 3초마다 `80 85`, 400 ms, `80 19`로 볼륨과 게인을 다시 읽음 (장치 버튼으로 바뀐 값을 따라가려는 것으로 보임) |
| 쓰기 | 슬라이더를 놓고 500 ms 뒤 `01 85 01 <v>`, 바로 이어서 `01 04`(`SAVE_FLASH`). 볼륨을 바꿀 때마다 `01 04`가 감 |
| 값 | 슬라이더 0 ~ 100 %를 `v = ceil(% × 60 / 100)`으로 바꾸고, 읽은 값은 `v / 60 × 100`%로 보여 줌. 단위(dB인지)와 방향은 미확인, 0이 가장 작은 것으로 추정 |

dacctl은 이 볼륨을 넣지 않습니다 (`80 85`, `01 85`, `01 04`를 보내지 않음).

- 앱처럼 쓰면 볼륨을 바꿀 때마다 `01 04`로 플래시에 저장하게 됩니다(이름으로 보아 저장, 추정). dacctl 웹앱의 볼륨 슬라이더는 끄는 동안에도 쓰고,
  놓을 때만 쓰는 설정(`controls.ts`의 `COMMIT_ON_RELEASE`)은 모델별이 아니라 설정 키별이라 SPACE 계열만 바꿀 수 없습니다. 한 번 끌 때 플래시를 여러 번 쓰게 되어
  "플래시 쓰기는 사용자가 명시적으로 적용할 때만" 이라는 안전 수칙에 어긋납니다.
- `01 04` 없이 볼륨만 보내는 것은 장치에 대한 추측입니다 (값이 유지되는지, 적용되는지 모름).
- SPACE 계열은 UAC 장치라 운영 체제의 볼륨은 그대로 쓸 수 있습니다.

다시 넣을 조건은 [미해결 항목](#미해결-항목)에 있습니다.

### EQ (공식 앱의 TTGK 범위, `CustomizeEffectsActivity`)

| 항목 | 값 |
| --- | --- |
| 밴드 수 | 10 (앱의 `getEqPointNum`) |
| 주파수 | 20 ~ 20000 Hz, 1 Hz 단위 |
| 게인 | −10 ~ +10 dB, 0.1 dB 단위 |
| Q | 0.10 ~ 5.00, 0.01 단위 |
| EQ 전체 게인 (Preamp) | −8 ~ +4 dB, 1 dB 단위 |
| 계수 계산 샘플레이트 | 96000 |
| 필터 종류 | dacctl은 피킹만 (`02`). 앱이 SPACE 계열에 쓰는 종류도 `02`입니다 ([공통 문서](ttgk.md#eq의-차이)) |

- **기본 밴드:** 앱의 소리 설정 초기화 EQ(`Space2Command.DEFAULT_EFFECT_EQ`)인 31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000 Hz, Q 0.71, 0 dB, 전체 게인 0 dB를
  dacctl의 평탄 설정(시작 화면의 초안, 평탄으로 되돌리기)으로 씁니다.
- **프리셋:** 공식·커뮤니티·게임 EQ는 서버에서 받아 오므로 넣지 않습니다. 사용자 EQ의 프리셋 번호는 `20`, dacctl 사용자 프리셋은 32부터입니다 ([공통 문서](ttgk.md#eq-밴드-쓰기-프레임-63바이트-앱의-getstargatefinalcmd)).

## 연결 절차

dacctl의 초기 조회 (각 63바이트, 응답을 기다린 뒤 20 ms). 공식 앱의 장치 화면 순서에서 볼륨(`80 85`, 버전 다음)을 빼고, 소리 설정 화면의 EQ 조회를 이어 붙인 것입니다.

```
80 0C                       버전
80 02                       마이크 게인
80 11                       디지털 필터
80 19                       게인
80 1D                       DAC 출력 모드
80 32                       DRE
80 16 02 00, 80 16 02 01    밸런스 왼쪽, 오른쪽
80 09 1F 00 00 … 80 09 1F 00 09   EQ 밴드 10개
80 03 02 00 00              전체 게인
```

- 앱은 볼륨과 게인을 3초마다 다시 읽지만, dacctl은 게인을 연결할 때와 Re-read(사이드바의 새로고침 아이콘) 때만 읽습니다.

## 타이밍과 견고성

- 쓰기 뒤 400 ms (밸런스, 마이크 게인, EQ), 디지털 필터·게인·DAC 출력 모드·DRE 뒤 700 ms ([공통 문서](ttgk.md#dacctl-구현)).
- EQ 적용은 프레임 13개라 약 5.2초 걸립니다.

## 안전 수칙

[공통 문서](ttgk.md#안전-수칙). 펌웨어 업데이트 화면의 명령(`80 0E`, `80 0D`, `01 0D`, `01 FF`)과 복구 장치 `0x0666:0x0888`, 벤더 제어 요청은 쓰지 않습니다.
되돌리기 쉬운 설정부터 시험합니다: 디지털 필터, DAC 출력 모드, DRE는 원래 값으로 다시 쓰면 됩니다.

## 실기기 확인 기록

없음. 써 보신 분은 [장비 보고](https://github.com/jeyraof/dacctl/issues/new?template=device-report.yml)로 Protocol log를 보내 주세요.
L3 검증 때 확인할 것: 초기 조회의 응답 배치(특히 `80 16` 응답의 `byte4..6`, `80 32` 응답), 디지털 필터 → DAC 출력 모드 → DRE → 게인 → 밸런스 순서로 하나씩 쓰고 Re-read,
USB를 뽑았다 꽂은 뒤 유지되는지, 공식 앱과 교차 확인(앱으로 밸런스를 바꾸고 dacctl로 읽기).

## 미해결 항목

- PID `0x4381`인 SPACE II가 실제로 있는지 (공식 앱이 복구 장치의 메모리에서 읽은 PID를 모델로 바꾸는 표에만 있음). dacctl은 product string으로도 찾습니다.
- 마이크 입력이 있는지, 어느 단자에서 되는지 (앱은 마이크 게인 화면을 보여 주지만 제품 페이지의 사양에는 마이크 언급이 없음).
- **볼륨 (dacctl에 없음):** 웹앱이 모델별로 "놓을 때만 쓰기"를 지원하게 되면 앱처럼 `01 85 01 <v>`와 `01 04`를 놓을 때 한 번 쓰는 볼륨을 넣을 수 있습니다.
  또는 실기기로 `01 04`가 필요한지(없이도 볼륨이 적용되고 다시 꽂은 뒤 유지되는지) 확인되면 `01 85 01 <v>`만 쓰는 볼륨을 넣을 수 있습니다. 볼륨 값의 단위와 방향도 미확인입니다.
- [공통 문서의 미해결 항목](ttgk.md#미해결-항목), 특히 SPACE 계열 설정의 응답 배치, 밸런스 범위, DRE 끔의 뜻.
