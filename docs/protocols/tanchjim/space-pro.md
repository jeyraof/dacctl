# TANCHJIM SPACE PRO

공통 프레임 형식과 명령은 [TANCHJIM TTGK 공통 문서](ttgk.md)와 그 [SPACE 계열](ttgk.md#space-계열-dac-설정)을 따르고,
설정 범위와 기능은 [SPACE II](space-ii.md#설정-필드)와 같습니다 (공식 앱이 세 모델을 같은 코드로 다룸). 이 문서는 SPACE PRO의 식별 정보와 실기기 기록만 다룹니다.

## 요약

| 항목 | 값 |
| --- | --- |
| 전송 | USB HID, 리포트 ID `0x4B` ([TTGK](ttgk.md)) |
| 식별 정보 | VID `0x3302` / PID `0x4367` (공식 앱의 PID 표, devicePEQ 실기기 기록), product string `TANCHJIM-SPACE PRO` (공식 앱, 실기기 기록) |
| 하드웨어 | USB-C → 3.5 mm 단일 종단(2 Vrms) + 4.4 mm 밸런스(4 Vrms) 동글, 동적 범위 131 dB (공식 제품 페이지) |
| 설정이 장치에 저장됨 | [SPACE II](space-ii.md#요약)와 같음 |
| 단계 | **L2 구현 (Unverified)**: SPACE II와 같은 설정과 10밴드 PEQ. 공식 Android 앱 2.5.8 기준, EQ 응답은 실기기 기록으로 확인 |

## 출처와 검증 상태

| 출처 | 내용 | 신뢰도 |
| --- | --- | --- |
| 공식 TANCHJIM Android 앱 2.5.8 (2026-12-07 받음), 정적 분석 | product string, PID 표, 설정과 범위 (SPACE II와 같음) | 높음 (제조사 구현) |
| 공식 제품 페이지 https://tanchjim.com/products/dac/space-pro/ (2026-12-07) | 하드웨어 사양. 같은 페이지에 SPACE PRO와 [SPACE PRO AT](space-pro-at.md)의 값과 설명서가 함께 있음 | 높음 |
| devicePEQ SPACE PRO 실기기 기록 `walkplay_schemeno16_tanchjim_space_pro.json` (2026-05-03) | VID/PID, product string, 펌웨어 `1.0`, 버전·EQ 밴드 10개·전체 게인 응답 바이트 | 실기기 기록 (커뮤니티). devicePEQ의 조회는 공식 앱과 달라 응답 바이트만 씀 |
| dacctl 실기기 테스트 | 없음 | — |

## 앱별 메뉴 이름

[SPACE II](space-ii.md#앱별-메뉴-이름)와 같습니다. 공식 앱의 장치 그림만 다릅니다.

| 필드 | 공식 Android 앱 (영어 / 중국어) | dacctl |
| --- | --- | --- |
| 게인, 필터, 마이크 게인, DAC 출력 모드, DRE, 밸런스 | Gain, Wave filter, Microphone Gain Setting, DAC mode, DAC DRE optimization, Channel balance | Gain, Digital Filter, Microphone Gain, DAC Output Mode, DRE Optimization, Channel Balance |
| 볼륨 | Current volume | 없음 ([SPACE II](space-ii.md#볼륨을-제공하지-않는-이유)) |
| EQ, 전체 게인 | EQ Customize, Preamp | Parametric EQ, Global Gain |
| 펌웨어 버전 | `V1.0` | `1.0` |

## 설정 필드

[SPACE II](space-ii.md#설정-필드)와 같습니다.

### 실기기 초기 상태 (devicePEQ 기록, 2026-05-03)

devicePEQ 사용자의 장비이므로 공장 기본값인지는 모릅니다. dacctl 시뮬레이터(`?demo=tanchjim.space-pro`)가 이 EQ로 시작합니다 (DAC 설정은 지어낸 값).

| 밴드 | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 주파수 (Hz) | 62 | 125 | 250 | 500 | 1000 | 2000 | 4000 | 8000 | 16000 | 1000 |
| Q (저장 값) | 0.71 (182/256) | 0.71 | 0.71 | 0.71 | 0.71 | 0.71 | 0.71 | 0.71 | 0.71 | 0.71 (181/256) |
| 게인 (dB) | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |

- 전체 게인 0 dB, 필터 종류 모두 `02`, 프리셋 번호 `0x65`, 펌웨어 `1.0`.
- 밴드 0 ~ 8의 계수는 Q 0.71로 계산한 것과 바이트 단위로 같습니다. 밴드 9는 Q 181/256(약 0.707)로 계산한 다른 계수입니다 ([공통 문서](ttgk.md#eq의-차이)).

실기기 응답 (리포트 ID 제외, 뒤쪽 `00` 생략. devicePEQ가 짧은 조회를 보내 `byte2`와 필드 뒤의 바이트는 장치 버퍼에 남은 값):

```
80 0C 00 31 2E 30 00 …                     버전 "1.0" (byte7 이후는 남은 값)
80 09 00 00 00 00 00 00 00 00 40 5D A4 5D 80 81 A0 A2 3F A3 5B A2 7F 7F 5F 5D C0 3E 00 B6 00 00 00 02 00 65
                                           밴드 0: 62 Hz, Q 182/256, 0 dB, 피킹, 프리셋 번호 0x65
80 03 02 00 00 00 00 00 00 00 40 B6 B3 …   전체 게인 0 dB (byte10 이후는 밴드 9 응답이 남은 것)
```

## 연결 절차

[SPACE II](space-ii.md#연결-절차)와 같습니다.

## 타이밍과 견고성

[SPACE II](space-ii.md#타이밍과-견고성)와 같습니다. devicePEQ는 이 장비에 조회와 쓰기를 기다림 없이 이어 보냈고 응답을 모두 받았습니다 (기록).

## 안전 수칙

[공통 문서](ttgk.md#안전-수칙)와 [SPACE II](space-ii.md#안전-수칙).

## 실기기 확인 기록

없음 (dacctl로). devicePEQ 기록으로 EQ·버전·전체 게인 응답 배치만 확인했습니다.
써 보신 분은 [장비 보고](https://github.com/jeyraof/dacctl/issues/new?template=device-report.yml)로 Protocol log를 보내 주세요. 확인할 것은 [SPACE II](space-ii.md#실기기-확인-기록)와 같습니다.

## 미해결 항목

- devicePEQ와 다른 점: devicePEQ는 이 장비에도 STARGATE II처럼 짧은 조회, 37바이트 쓰기, `01 05 00`, `01 17 00`을 보냈습니다 ([공통 문서](ttgk.md#미해결-항목)). dacctl은 공식 앱을 따릅니다.
- [SPACE II의 미해결 항목](space-ii.md#미해결-항목).
