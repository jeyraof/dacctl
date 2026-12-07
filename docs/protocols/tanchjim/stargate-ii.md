# TANCHJIM STARGATE II

공통 프레임 형식, 명령, 응답 해석은 [TANCHJIM TTGK 공통 문서](ttgk.md)를 따릅니다. 이 문서는 STARGATE II 고유의 범위와 지원 기능만 다룹니다.

## 요약

| 항목 | 값 |
| --- | --- |
| 전송 | USB HID, 리포트 ID `0x4B` ([TTGK](ttgk.md)) |
| 식별 정보 | VID `0x3302` / PID `0x43D4` (devicePEQ 실기기 기록), `0xF3D4` (공식 앱의 PID 표에만 있음), product string `TANCHJIM-STARGATE II` (공식 앱, 실기기 기록) |
| 하드웨어 | USB-C → 3.5 mm 동글, 마이크 입력 있음 (공식 앱이 마이크 게인 화면을 보여 줌). PCM 384 kHz/32 bit, DSD256, 2 Vrms (공식 제품 페이지) |
| 설정이 장치에 저장됨 | 예로 추정 (공식 앱이 EQ와 마이크 게인을 쓸 때마다 저장 순서를 보냄). 미확인 |
| 단계 | **L2 구현 (Unverified)**: 8밴드 PEQ와 전체 게인, 마이크 게인, 펌웨어 버전. 공식 Android 앱 2.5.8 기준 |

## 출처와 검증 상태

| 출처 | 내용 | 신뢰도 |
| --- | --- | --- |
| 공식 TANCHJIM Android 앱 2.5.8 (2026-12-07 받음), 정적 분석 | product string, PID 표, 밴드 수, EQ·Preamp·마이크 게인 범위, 초기 조회와 쓰기 순서 | 높음 (제조사 구현) |
| 공식 제품 페이지 https://tanchjim.com/products/dac/stargate-ii/ (2026-12-07) | 하드웨어 사양, 제품 사진 | 높음 |
| devicePEQ STARGATE II 실기기 기록 (2026-05-03, 펌웨어 `0.3`) | VID/PID, product string, 버전·밴드·전체 게인 응답 바이트 | 실기기 기록 (커뮤니티) |
| dacctl 실기기 테스트 | 없음 | — |

## 앱별 메뉴 이름

출처: 공식 Android 앱 2.5.8의 영어·중국어 문자열과 화면 배치 (2026-12-07). 공식 웹앱은 없습니다.

| 필드 | 공식 Android 앱 (영어 / 중국어) | dacctl |
| --- | --- | --- |
| EQ 편집 화면 | EQ Customize | Parametric EQ (파라메트릭 EQ) |
| EQ 밴드 칸 | Filter, Freq, Gain, Quality | 필터(피킹만), 주파수, 게인, Q |
| EQ 전체 게인 (`80 03` / `01 03`) | Preamp, Preamp Settings / Preamp设置 | Global Gain (전체 게인) |
| EQ 적용 | Apply (적용 중 "Applying...") | Apply to device (장치에 적용) |
| 마이크 게인 (`80 02` / `01 02`) | Microphone Gain Setting / 麦克风增益设置 | Microphone Gain (마이크 게인) |
| 펌웨어 버전 | `V0.3`처럼 V를 붙임 | `0.3` |

## 지원 기능

| 기능 | 공식 앱 | dacctl |
| --- | --- | --- |
| 8밴드 PEQ와 전체 게인 | 있음 (EQ Customize) | 구현 (피킹만). 적용은 버튼으로만, 매번 플래시에 저장됨 |
| 마이크 게인 (−15 ~ +15 dB) | 있음 | 구현. 슬라이더를 놓을 때만 씀 (매번 플래시에 저장됨) |
| 공식 프리셋, 게임 EQ, 커뮤니티 EQ, AutoEQ | 있음 (모두 TANCHJIM 서버에서 받음) | 없음 (dacctl은 제조사 서버를 쓰지 않음. 앱에 STARGATE II용 내장 프리셋은 없음) |
| 펌웨어 업데이트 | 있음 | 범위 밖 ([안전 수칙](ttgk.md#안전-수칙)) |

## 설정 필드

### EQ (공식 앱의 TTGK 범위, `CustomizeEffectsActivity`)

| 항목 | 값 |
| --- | --- |
| 밴드 수 | 8 (앱의 `getEqPointNum`) |
| 주파수 | 20 ~ 20000 Hz, 1 Hz 단위 ("The frequency setting range is 20-20000Hz") |
| 게인 | −10 ~ +10 dB, 0.1 dB 단위 ("Gain setting range is -10~10dB") |
| Q | 0.10 ~ 5.00, 0.01 단위 ("The Q value setting range is 0.10~5.00", 0.50 ~ 3.00 권장) |
| EQ 전체 게인 (Preamp) | −8 ~ +4 dB, 1 dB 단위 (앱의 Preamp 슬라이더 기본 범위, 대화 상자 "The Preamp setting range is -8~4dB") |
| 계수 계산 샘플레이트 | 96000 |
| 필터 종류 | dacctl은 피킹만 (`02`). 앱은 종류를 고르게 하지만 계수는 피킹으로 계산함 ([공통 문서](ttgk.md#eq-밴드-쓰기-프레임-63바이트-앱의-getstargatefinalcmd)) |

- **기본 밴드:** 앱에는 STARGATE II의 기본 EQ가 없습니다 (앱의 빈 밴드 목록은 31, 62, 125, 250, 500, 1000, 20, 20 Hz, Q 0.75로 읽기 전 자리 채움).
  dacctl의 평탄 설정(시작 화면의 초안, 평탄으로 되돌리기)은 31, 62, 125, 250, 500, 1000, 4000, 16000 Hz, Q 0.75, 0 dB로 dacctl이 정한 값입니다.
- **프리셋:** 공식·커뮤니티·게임 EQ는 TANCHJIM 서버에서 받아 오고 APK에는 STARGATE II용이 없으므로, dacctl은 공식 프리셋을 넣지 않습니다.
  dacctl 사용자 프리셋은 다른 장비처럼 32부터 번호를 매겨 `byte35`에 씁니다 (앱은 이 번호를 읽지 않음).
- devicePEQ는 게인을 ±12 dB로 두지만 공식 앱의 ±10 dB를 따릅니다. 앱 범위 안에서도 게인이 크고 Q가 낮은 고음 밴드(예: +10 dB, Q 0.1, 20 kHz)는 계수가 Q2.30을 넘어 dacctl이 거부합니다.

### 마이크 게인 (`80 02` / `01 02 02 00 <dB>`, 공식 앱의 `MicrophoneGainSetActivity`)

| 항목 | 값 |
| --- | --- |
| 범위 | −15 ~ +15 dB, 1 dB 단위 (TTGK 장비의 슬라이더 범위. 다른 장비는 −60 ~ +12) |
| 쓰기 | 슬라이더를 놓거나 −/+를 누를 때 `01 02 02 00 <dB>`, 400 ms, `01 0A 04 00 00 FF FF`, 400 ms, `01 01` |
| 읽기 | 화면을 열 때 `80 02`, 응답 `byte4` (int8) |
| dacctl | `mic_gain`, 정수 dB. 처음 읽기 전에는 쓰지 않음. 범위 밖의 값은 범위 끝으로 보여 줌 |

### 실기기 초기 상태 (devicePEQ 기록, 2026-05-03)

devicePEQ 사용자의 장비이므로 공장 기본값은 아닙니다. dacctl 시뮬레이터(`?demo=tanchjim.stargate-ii`)가 이 상태로 시작합니다.

| 밴드 | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 주파수 (Hz) | 100 | 180 | 220 | 500 | 1080 | 2180 | 100 | 100 |
| Q | 0.18 | 1.0 | 2.0 | 1.3 | 0.8 | 2.0 | 1.0 | 1.0 |
| 게인 (dB) | 0 | −6.2 | −0.8 | −2.5 | +8.9 | −7.5 | 0 | 0 |

- 전체 게인 −8 dB, 필터 종류 모두 `02`, 프리셋 번호 `0x65`, 펌웨어 `0.3`.
- 저장된 계수는 위의 반올림한 값으로 계산한 것과 바이트 단위로 같습니다 (공식 앱과 같은 계산. dacctl 테스트 `band_frames_reproduce_the_real_device_bytes`).

## 연결 절차

[공통 문서](ttgk.md#연결-절차-공식-앱)와 같습니다. dacctl의 초기 조회 (각 63바이트, 응답을 기다린 뒤 20 ms):

```
80 0C                       버전
80 09 1F 00 00 … 80 09 1F 00 07   EQ 밴드 8개
80 03 02 00 00              전체 게인
80 02                       마이크 게인
```

## 타이밍과 견고성

- 쓰기는 공식 앱처럼 400 ms 간격입니다. EQ 적용은 프레임 11개라 약 4.4초 걸립니다.
- 그 밖은 [공통 문서](ttgk.md#타이밍과-견고성).

## 안전 수칙

[공통 문서](ttgk.md#안전-수칙). 펌웨어 업데이트 화면의 명령(`80 0E`, `80 0D`, `01 0D`, `01 FF`)과 복구 장치 `0x0666:0x0888`은 쓰지 않습니다.

## 실기기 확인 기록

없음. 써 보신 분은 [장비 보고](https://github.com/jeyraof/dacctl/issues/new?template=device-report.yml)로 Protocol log를 보내 주세요.
L3 검증 때 확인할 것: 초기 조회 응답의 배치(`byte2`, 마이크 게인 응답), 마이크 게인을 쓰고 다시 읽기, EQ 적용 뒤 다시 읽기와 USB를 뽑았다 꽂은 뒤 유지, 공식 앱과 교차 확인.

## 미해결 항목

- PID `0xF3D4`인 STARGATE II가 실제로 있는지 (공식 앱이 복구 장치의 메모리에서 읽은 PID를 모델로 바꾸는 표에만 있음).
- 공장 기본 EQ.
- 마이크 게인의 실제 동작 단위와 응답 배치 (실기기 기록 없음).
- [공통 문서의 미해결 항목](ttgk.md#미해결-항목).
