# TANCHJIM SPACE PRO AT

SPACE PRO의 "Asano Tanch"(浅野天琪) 판입니다. 공통 프레임 형식과 명령은 [TANCHJIM TTGK 공통 문서](ttgk.md)와 그 [SPACE 계열](ttgk.md#space-계열-dac-설정)을 따르고,
설정 범위와 기능은 [SPACE II](space-ii.md#설정-필드)와 같습니다 (공식 앱이 세 모델을 같은 코드로 다룸). 이 문서는 SPACE PRO AT의 식별 정보만 다룹니다.

## 요약

| 항목 | 값 |
| --- | --- |
| 전송 | USB HID, 리포트 ID `0x4B` ([TTGK](ttgk.md)) |
| 식별 정보 | product string `TANCHJIM-SPACE PRO AT` (공식 앱). **PID 모름**: VID `0x3302` 장치 가운데 이 product string으로 찾음 (추정) |
| 하드웨어 | [SPACE PRO](space-pro.md)와 같은 사양의 한정판으로 보임 (공식 제품 페이지가 같은 페이지에 두 판의 값과 설명서를 함께 둠) |
| 설정이 장치에 저장됨 | [SPACE II](space-ii.md#요약)와 같음 |
| 단계 | **L2 구현 (Unverified)**: SPACE II와 같은 설정과 10밴드 PEQ. 공식 Android 앱 2.5.8 기준 |

## 출처와 검증 상태

| 출처 | 내용 | 신뢰도 |
| --- | --- | --- |
| 공식 TANCHJIM Android 앱 2.5.8 (2026-12-07 받음), 정적 분석 | product string, 장치 그림(`ic_item_space_pro_at`), 설정과 범위 (SPACE II와 같음), 화면 색만 다름 | 높음 (제조사 구현) |
| 공식 제품 페이지 https://tanchjim.com/products/dac/space-pro/ (2026-12-07) | SPACE PRO AT의 값(¥648)과 설명서 링크, 대표 사진(Asano Tanch 판) | 높음 |
| 실기기 기록 | 없음 | — |

## 식별

- 공식 앱은 평소 USB product string으로 모델을 고릅니다 (`DeviceBaseInfo.findByOriginName`, 정확히 같은 문자열).
- 앱의 PID 표(`StarGate2Command.getDeviceByVidPid`)는 펌웨어 복구 중인 장치의 메모리에서 읽은 VID/PID에만 씁니다. 그 표는 `0x3302`의
  `0x43D4`·`0xF3D4`(STARGATE II), `0x129D`(DSP M), `0x4381`(SPACE II), `0x4367`(SPACE PRO)이 아닌 **모든 PID를 SPACE PRO AT로** 봅니다
  (표는 메모리의 리틀 엔디언 바이트를 문자열로 비교함: SPACE PRO는 `67 43`).
  그래서 SPACE PRO AT의 PID는 알 수 없습니다.
- dacctl은 장치 선택 창에 VID `0x3302` 전체를 보여 주고(다른 TANCHJIM·WalkPlay 모델과 같은 필터), product string이 `TANCHJIM-SPACE PRO AT`인 장치를 이 모델로 엽니다.
  PID가 SPACE PRO의 `0x4367`이면 SPACE PRO로 열리는데, 두 모델은 설정이 같아 동작은 같습니다.

## 앱별 메뉴 이름

[SPACE II](space-ii.md#앱별-메뉴-이름)와 같습니다. 앱은 이 모델에서 볼륨 막대, 밸런스 손잡이, DRE 스위치의 색과 그림만 바꿉니다.

| 필드 | 공식 Android 앱 (영어 / 중국어) | dacctl |
| --- | --- | --- |
| 게인, 필터, 마이크 게인, DAC 출력 모드, DRE, 밸런스 | Gain, Wave filter, Microphone Gain Setting, DAC mode, DAC DRE optimization, Channel balance | Gain, Digital Filter, Microphone Gain, DAC Output Mode, DRE Optimization, Channel Balance |
| 볼륨 | Current volume | 없음 ([SPACE II](space-ii.md#볼륨을-제공하지-않는-이유)) |
| EQ, 전체 게인 | EQ Customize, Preamp | Parametric EQ, Global Gain |

## 설정 필드

[SPACE II](space-ii.md#설정-필드)와 같습니다.

## 연결 절차

[SPACE II](space-ii.md#연결-절차)와 같습니다.

## 타이밍과 견고성

[SPACE II](space-ii.md#타이밍과-견고성)와 같습니다.

## 안전 수칙

[공통 문서](ttgk.md#안전-수칙)와 [SPACE II](space-ii.md#안전-수칙).

## 실기기 확인 기록

없음. 써 보신 분은 [장비 보고](https://github.com/jeyraof/dacctl/issues/new?template=device-report.yml)로 Protocol log를 보내 주세요.
특히 장치의 PID(로그 첫 줄)를 알려 주시면 PID로도 식별하게 바꿉니다. 확인할 것은 [SPACE II](space-ii.md#실기기-확인-기록)와 같습니다.

## 미해결 항목

- PID.
- [SPACE II의 미해결 항목](space-ii.md#미해결-항목).
