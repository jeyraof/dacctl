# MOONDROP OLD FASHIONED

공통 프레임 형식, 레지스터, 응답 해석, 적용 순서는 [MOONDROP KTMicro 레지스터 문서](ktmicro.md)를 따릅니다. 이 문서는 OLD FASHIONED 고유의 값만 다룹니다.

## 요약

| 항목 | 값 |
| --- | --- |
| 전송 | USB HID, 리포트 `0x4B`, 10바이트 프레임을 설명자 길이까지 채움 ([KTMicro 레지스터](ktmicro.md#전송-계층)) |
| 식별 정보 | VID `0x35D8` / PID `0x0122` (290). product string은 쓰지 않음 (공식 웹앱이 PID로만 고름) |
| 이름 | moondroplab.com 제품 목록의 표기 "OLD FASHIONED" (제품 페이지 제목은 "MOONDROP Old Fashioned 40mm On-ear Headphone"). 공식 웹앱 이름은 "Old Fashioned" |
| 제품 | 40 mm 온이어 헤드폰. USB 장치는 이 헤드폰용 USB-C 케이블의 DSP로 보임 (추정: 제품 페이지에는 3.5 mm 케이블만 있고, 판매처가 MOONDROP 앱·웹 튜닝을 지원하는 전용 USB-C 케이블을 따로 팖. 공식 웹앱은 이 장치를 헤드폰 종류로 둠) |
| 설정이 장치에 저장됨 | 예 (공식 웹앱이 적용 끝에 저장 명령 `53`을 보냄). 실기기 미확인 |
| 단계 | **L2 (Unverified)**: 공식 웹앱 기준으로 구현, 실기기 미확인. 시뮬레이터 `?demo=moondrop.old-fashioned` |

## 출처와 검증 상태

| 출처 | 내용 | 신뢰도 |
| --- | --- | --- |
| MOONDROP HUB 공식 웹앱 1.11.2 정적 분석 (2026-12-07) | PID, 모델 설정 (5밴드, 게인 −12 ~ +3 dB, Q는 기본값 0.1 ~ 10, 피킹만, 프리게인·전체 게인·EQ 번호 없음, 늘 PEQ, 펌웨어 업데이트 없음) | 높음 (정적 분석) |
| moondroplab.com 제품 목록, 제품 페이지 https://moondroplab.com/en/products/old-fashioned (2026-12-07) | 제품 이름, 제품 사진, 3.5 mm 케이블. 페이지의 "Online EQ"가 공식 웹앱으로 연결됨 | 공식 |
| 판매처: Linsoul "MOONDROP OldFashioned Dedicated Audio Cable", Headphone Zone "Old Fashioned Audio Cable", JB Hi-Fi (2026-12-07 검색) | 전용 USB-C 케이블(DAC 내장, MOONDROP 앱·웹 튜닝 지원)이 있다는 것 | 보조 |
| [devicePEQ](https://github.com/jeromeof/devicePEQ) `moondropOldFashionedUsbHidHandler.js`, `usbDeviceConfig.js` | 같은 레지스터 프로토콜, product string "Old Fashioned" | 낮음 (커뮤니티, 미확인) |
| 실기기 테스트 | 없음 | — |

## 설정 필드

| 설정 | 레지스터 | 값 | dacctl 이름 |
| --- | --- | --- | --- |
| EQ (`EqSpec`) | `0x26` ~ `0x2F`, 저장 `53` | 5밴드, 아래 표 | EQ 패널 |

다른 설정은 없습니다 (공식 웹앱에도 없음).

### EQ (공식 웹앱의 모델 설정과 기본값)

| 항목 | 값 |
| --- | --- |
| 밴드 수 | 5 |
| 주파수 | 20 ~ 20000 Hz, 1 Hz 단위 |
| 게인 | −12 ~ +3 dB, 0.1 dB 단위 |
| Q | 0.1 ~ 10 (모델 설정에 없어서 공식 웹앱 기본값), 장치는 0.001 단위로 저장 (공식 편집기의 입력 단위는 0.01) |
| 필터 종류 | 피킹만 |
| 전체 게인, 프리게인 | 없음 (dacctl 웹앱의 Global gain은 0 dB 고정) |
| 기본 밴드 | 20, 112, 632, 3557, 20000 Hz, 피킹, Q 0.707, 0 dB |

## 연결 절차

[CHU II DSP](chu-ii-dsp.md#연결-절차)와 같습니다: 밴드 레지스터 `0x26` ~ `0x2F`를 차례로 읽고(각 200 ms), 적용은 레지스터 10개를 쓰고(각 200 ms) 저장(200 ms), 그 뒤 다시 읽기.

## 안전 수칙

[공통 문서](ktmicro.md#안전-수칙)와 같습니다. 밴드 레지스터와 저장 외에는 아무것도 보내지 않습니다.

## 실기기 확인 기록

없음.

## 미해결 항목

- 실기기 확인 전부 ([공통 문서의 미해결 항목](ktmicro.md#미해결-항목)).
- USB 장치가 헤드폰에 딸린 케이블인지 따로 파는 케이블인지, product string이 무엇인지 (devicePEQ는 "Old Fashioned").
