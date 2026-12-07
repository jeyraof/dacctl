# MOONDROP FREEDSP PRO

공통 프레임 형식, 명령, 응답 해석, 적용 순서는 [MOONDROP HID 공통 문서](hid.md)를 따릅니다. 이 문서는 FREEDSP PRO 고유의 값만 다룹니다.

## 요약

| 항목 | 값 |
| --- | --- |
| 전송 | USB HID, 리포트 `0x4B`, 출력 리포트는 설명자 길이까지 채움 ([MOONDROP HID](hid.md#전송-계층)) |
| 식별 정보 | VID `0x35D8` / PID `0x98D3` (39123). product string은 쓰지 않음 (공식 웹앱이 PID로만 고름) |
| 이름 | moondroplab.com의 표기 "FREEDSP PRO" (USB-C → 0.78 mm 2핀 이어폰 케이블, CS43198). 공식 웹앱은 "FreeDSP Pro" |
| 설정이 장치에 저장됨 | 예 (공식 웹앱이 적용과 프리셋 선택 끝에 `01 01 00`으로 플래시에 저장). 실기기 미확인 |
| 단계 | **L2 (Unverified)**: 공식 웹앱 기준으로 구현, 실기기 미확인. 시뮬레이터 `?demo=moondrop.freedsp-pro` (Default 프리셋에서 시작) |

## 출처와 검증 상태

| 출처 | 내용 | 신뢰도 |
| --- | --- | --- |
| MOONDROP HUB 공식 웹앱 1.11.2 정적 분석 (2026-12-07) | PID, 모델 설정 (`peqIndex` 7, 8밴드, EQ 번호, 장치 프리셋 5개, 전체 게인, 프리게인은 펌웨어 0.6부터), 프리셋 이름 (영어 문구) | 높음 (정적 분석) |
| moondroplab.com 제품 목록, 제품 페이지 https://moondroplab.com/en/products/freedsp-pro (2026-12-07) | 제품 이름, 제품 사진 | 공식 |
| 실기기 테스트 | 없음 | — |

## 설정 필드

| 설정 (`SettingId`) | 명령 | 값 | dacctl 이름 |
| --- | --- | --- | --- |
| `eq_preset` | `0x0F` (그리고 [프리셋 선택](hid.md#프리셋-선택-공식-웹앱) 순서) | 아래 표 | EQ Preset (EQ 패널 머리) |
| EQ (`EqSpec`) | `0x09`, `0x0A`, `0x0F`, `0x23`, `0x03`, `0x01` | 8밴드, 아래 표 | EQ 패널 |

### 장치 프리셋 (EQ 번호)

| 번호 | 공식 웹앱 이름 (영어) | 공식 설명 | dacctl |
| --- | --- | --- | --- |
| `0` | Default | General audio settings, suitable for daily use | 내장 (읽기 전용) |
| `1` | Low-bass Enhancement | Moderately enhances the low-frequency atmosphere | 내장 |
| `2` | Low-bass Super Enhancement | Significantly boosts the low-frequency atmosphere | 내장 |
| `3` | Space Atmosphere Enhancement | Enhances the sense of space and ambiance | 내장 |
| `4` | High-frequency Enhancement | Strengthens high frequencies and details | 내장 |
| `7` | (PEQ 칸, 공식 웹앱의 편집기) | — | Custom (편집 가능) |

- 프리셋을 고르면 `01 0F 01 <번호>`, 프리게인 0(펌웨어 조건을 넘을 때만), 전체 게인 0, `01 01 00`, 그리고 다시 읽기를 보냅니다 (공식 웹앱과 같음).
- Custom을 고르면 지금 읽은 밴드와 전체 게인으로 적용 순서 전체를 보냅니다 ([공통 문서](hid.md#프리셋-선택-공식-웹앱)). 공식 웹앱은 PEQ 칸만 따로 고르는 프레임을 보내지 않습니다.
- 프리셋의 밴드 값은 공식 웹앱에 없습니다. dacctl은 장치에서 읽은 밴드를 그대로 보여 줍니다 (프리셋이 켜져 있을 때 무엇이 읽히는지 미확인).

### EQ (공식 웹앱의 기본값)

| 항목 | 값 |
| --- | --- |
| 밴드 수 | 8 |
| 주파수 | 20 ~ 20000 Hz, 1 Hz 단위 |
| 게인 | −18 ~ +12 dB, 0.1 dB 단위 |
| Q | 0.1 ~ 10, 0.01 단위 (셸프에서는 기울기) |
| 전체 게인 (Global Gain, `0x03`) | −18 ~ 0 dB, 0.1 dB 단위 |
| 프리게인 (`0x23`) | **펌웨어 "0.6" 이상일 때만** 읽고 자동 계산해서 씀 ([펌웨어 조건](hid.md#펌웨어-조건)). 그 전 펌웨어나 버전을 모를 때는 읽지도 쓰지도 않음 |
| 필터 종류 | 피킹, 로우 셸프, 하이 셸프, 로우패스, 하이패스 |
| 계수 샘플레이트 | 96000 (공식 웹앱 고정값) |
| 기본 밴드 | 20, 54, 144, 386, 1036, 2779, 7455, 20000 Hz, 피킹, Q 0.707, 0 dB |

## 앱별 이름

| 공식 웹앱 (영어) | dacctl |
| --- | --- |
| Presets (장치 프리셋 목록) | EQ Preset 선택 (내장) |
| Advanced (PEQ 편집기) | EQ 패널 (Custom일 때 편집) |
| Global gain | Global Gain |

## 연결 절차

```
80 0C 00              펌웨어 (응답으로 프리게인 여부를 정함)
80 0F 00              EQ 번호
80 09 02 00 00 … 07   밴드 8개 (각 50 ms)
80 23 00              프리게인 (펌웨어 0.6 이상일 때만)
80 03 00              전체 게인
```

공식 웹앱도 이 모델은 연결할 때 먼저 펌웨어를 읽습니다.

## 안전 수칙

[공통 문서](hid.md#안전-수칙)와 같습니다. 공식 웹앱 설정에 펌웨어 업데이트가 있지만, dacctl은 업데이트 명령을 보내지 않습니다.

## 실기기 확인 기록

없음.

## 미해결 항목

- 실기기 확인 전부 ([공통 문서의 미해결 항목](hid.md#미해결-항목)).
- 펌웨어 응답 뒤쪽에 남은 바이트가 있으면 공식 웹앱은 버전을 숫자로 읽지 못해 프리게인을 끕니다. dacctl도 같게 합니다. 실제 응답 형식은 미확인입니다.
- 프리셋이 켜져 있을 때 밴드 읽기가 돌려주는 값.
