# TANCHJIM DSP 이어폰 (KT Micro)

공통 프레임 형식, 레지스터, 응답 해석은 [TANCHJIM KT Micro 공통 문서](ktmicro.md)를 따릅니다.
이 문서는 공식 앱이 "DSP" 장비로 묶는 11개 모델(`DSP_DEVICE_TYPES`)의 차이와 지원 기능을 한 표로 다룹니다. 모델마다 다른 것은 product string, 주파수 저장 방식, 마이크 게인뿐입니다.

## 요약

| 항목 | 값 |
| --- | --- |
| 전송 | USB HID, 리포트 ID `0x4B`, 10바이트 ([KT Micro](ktmicro.md)) |
| 식별 정보 | VID `0x31B2`(KT Micro) + 공식 앱의 product string. 아는 PID는 실기기 기록의 세 개뿐 ([아래](#모델)) |
| 하드웨어 | USB-C 이어폰, 또는 USB-C(DSP) 플러그가 있는 교체형 케이블의 이어폰, DSP 플러그·케이블 (공식 제품 페이지) |
| 설정이 장치에 저장됨 | 예로 추정 (공식 앱이 쓸 때마다 커밋 `53`을 보내고 "Successfully saved"를 보여 줌). 미확인 |
| 단계 | **L2 구현 (Unverified)**: 5밴드 PEQ(필터 종류 5가지), 일부 모델의 마이크 게인. 공식 Android 앱 2.5.8 기준 |

## 출처와 검증 상태

| 출처 | 내용 | 신뢰도 |
| --- | --- | --- |
| 공식 TANCHJIM Android 앱 2.5.8 (2026-12-07 받음), 정적 분석 | product string, 표시 이름, 주파수 2배 모델(`DSPProductType`), 마이크 게인 화면이 있는 모델(`NO_MICROPHONE`, `WireRodFragment`), EQ·마이크 범위 | 높음 (제조사 구현) |
| 공식 제품 페이지 https://tanchjim.com/products/earphones/iem/ 아래 `one/`, `zero-dsp/`, `tanya-dsp/`, `zero-ultima/`, `bunny/`, `fission/`, `fission-rational-hifi/`, `ea-force/`, `fola/`, `lost-manor/` (2026-12-07) | 제품 이름, 사양, USB-C·DSP 플러그 유무, 제품 사진 | 높음 |
| devicePEQ 실기기 기록 (ONE DSP, BUNNY DSP 2026-05-03, FISSION DSP 2026-05-08) | VID/PID, product string, 레지스터 응답 바이트 | 실기기 기록 (커뮤니티) |
| dacctl 실기기 테스트 | 없음 | — |

## 모델

product string은 공식 앱의 `DeviceBaseInfo.originName`입니다 (정확히 같은 문자열로 찾음). 주파수 2배는 [공통 문서](ktmicro.md#주파수-2배-모델), 마이크 게인은 [공통 문서](ktmicro.md#마이크-게인-레지스터-0x65-앱의-digital-adc).

| dacctl 모델 (`tanchjim.*`) | 앱 enum | product string | 앱 표시 이름 | 실기기 PID | 주파수 2배 | 마이크 게인 | 제품 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| ONE DSP (`one-dsp`) | `ONE_DSP` | `TANCHJIM-ONE DSP` | TANCHJIM-ONE DSP | `0x0111` | 예 | 있음 | [one](https://tanchjim.com/products/earphones/iem/one/) |
| ZERO DSP (`zero-dsp`) | `ZERO_DSP` | `TANCHJIM-ZERO DSP` | TANCHJIM-ZERO DSP | 모름 | 예 | 있음 | [zero-dsp](https://tanchjim.com/products/earphones/iem/zero-dsp/) |
| TANYA DSP (`tanya-dsp`) | `TANYA_DSP` | `TANCHJIM TANYA DSP` (하이픈 없음) | TANCHJIM-TANYA DSP | 모름 | 예 | 있음 | [tanya-dsp](https://tanchjim.com/products/earphones/iem/tanya-dsp/) (谭雅 TANYA DSP, Type-C 케이블) |
| ZERO ULTIMA (`zero-ultima`) | `ZERO_ULTIMA` | `TANCHJIM-ZERO ULTIMA DSP` | TANCHJIM-ZERO ULTIMA | 모름 | 아니오 | 있음 | [zero-ultima](https://tanchjim.com/products/earphones/iem/zero-ultima/) (Type-C판과 3.5 mm판 중 Type-C판) |
| BUNNY (`bunny`) | `BUNNY_DSP` | `TANCHJIM BUNNY DSP` (하이픈 없음) | TANCHJIM-BUNNY DSP | `0x1112` | 아니오 | 있음 | [bunny](https://tanchjim.com/products/earphones/iem/bunny/) (Type-C판과 3.5 mm판 중 Type-C판. TTGK의 BUNNY FOR GAMING과 다른 제품) |
| FISSION (`fission`) | `FISSION_DSP` | `TANCHJIM-FISSION  DSP` (**공백 두 칸**) | TANCHJIM-FISSION DSP | `0x1119` | 아니오 | 없음 | [fission](https://tanchjim.com/products/earphones/iem/fission/) (3.5/4.4/USB-C 교체형 플러그) |
| FISSION Rational HiFi Edition (`fission-rational`) | `FISSION_RATIONAL` | `FISSION-Rational HiFi Edition` | FISSION-Rational HiFi Edition | 모름 | 아니오 | 없음 | [fission-rational-hifi](https://tanchjim.com/products/earphones/iem/fission-rational-hifi/) (FISSION联名版, USB-C 플러그) |
| EA FORCE (`ea-force`) | `EA_FORCE` | `TANCHJIM-EA FORCE` | TANCHJIM-EA FORCE | 모름 | 아니오 | 없음 | [ea-force](https://tanchjim.com/products/earphones/iem/ea-force/) (DSP-FORCE 플러그) |
| FOLA (`fola`) | `FOLA` | `TANCHJIM-FOLA` | TANCHJIM-FOLA | 모름 | 아니오 | 없음 | [fola](https://tanchjim.com/products/earphones/iem/fola/) (DSP-S 플러그) |
| ORIGIN Lost Manor (`origin-lost-manor`) | `ORIGIN_AT` | `TANCHJIM-ORIGIN AT` | ORIGIN 『Lost Manor』Limited Edition (중국어 ORIGIN 失落庄园限量版) | 모름 | 아니오 | 없음 | [lost-manor](https://tanchjim.com/products/earphones/iem/lost-manor/) (교체형 플러그) |
| DSP S (`dsp-s`) | `DSP_S` | `TANCHJIM-DSP S` (앱은 이 문자열을 포함하면 모두 받음) | TANCHJIM-DSP S | 모름 | 아니오 | 없음 | 제품 페이지 없음 (공식 다운로드 센터에 펌웨어가 있음). 이어폰을 골라 쓰는 DSP 플러그·케이블 (앱의 `OPTIONAL_HEADPHONES`) |

- **주파수 2배:** 앱의 `DSPProductType`(`ZERO`, `ONE`, `TANYA`)이 앱의 약칭(`abbreviation`)과 같은 모델만. ZERO ULTIMA의 약칭은 `ZERO ULTIMA`라 해당하지 않습니다.
- **마이크 게인:** `DeviceInfoHelper.NO_MICROPHONE`에 없는 모델만 장치 화면(`WireRodFragment.judgeMicrophoneGainSet`)에 마이크 게인 버튼이 나옵니다.
  `NO_MICROPHONE`: DSP S, EA FORCE, FOLA, FISSION Rational, FISSION DSP, ORIGIN AT (그리고 TTGK의 DSP M). 제품에 마이크가 있는지가 아니라 앱의 표를 따릅니다.
- FISSION과 FISSION Rational HiFi Edition은 앱의 약칭이 둘 다 `FISSION`이고, 앱은 서버에 물을 때만 `fullName`으로 둘을 구분합니다. 장치 동작에는 차이가 없습니다.

## 앱별 메뉴 이름

출처: 공식 Android 앱 2.5.8의 영어·중국어 문자열과 화면 배치 (2026-12-07). 공식 웹앱은 없습니다.

| 필드 | 공식 Android 앱 (영어 / 중국어) | dacctl |
| --- | --- | --- |
| EQ 편집 화면 | EQ Customize / 自定义音效 | Parametric EQ (파라메트릭 EQ) |
| EQ 밴드 칸 | Filter(PK, LP, HP, LS, HS), Freq, Gain, Q | 필터(피킹, 로우·하이 셸프, 로우·하이패스), 주파수, 게인, Q |
| EQ 적용 | Apply ("Applying..." / 应用中...) | Apply to device (장치에 적용) |
| 전체 게인 | 없음 ("The current device does not support Preamp adjustment") | 없음 (칸을 숨김) |
| 마이크 게인 (`0x65`) | Microphone Gain Setting / 麦克风增益设置 | Microphone Gain (마이크 게인) |
| 펌웨어 버전 | 없음 | 없음 |

## 지원 기능

| 기능 | 공식 앱 | dacctl |
| --- | --- | --- |
| 5밴드 PEQ와 필터 종류 | 있음 (EQ Customize) | 구현. 적용은 버튼으로만, 매번 커밋(플래시 저장으로 추정) |
| 마이크 게인 (−60 ~ +12 dB) | ONE DSP, ZERO DSP, TANYA DSP, ZERO ULTIMA, BUNNY | 같은 모델에 구현. 슬라이더를 놓을 때만 씀 (매번 커밋) |
| 공식 프리셋, 게임 EQ, 커뮤니티 EQ, AutoEQ | 있음 (모두 TANCHJIM 서버에서 받음) | 없음 (dacctl은 제조사 서버를 쓰지 않음) |
| FOLA 가상 채널 (5.1·7.1 가상 서라운드 6가지) | 있음 (앱에 내장된 EQ 값을 EQ 적용 순서로 씀) | 없음 (아직 프리셋으로 넣지 않음) |
| 펌웨어 업데이트 | 앱에 없음 (DSP S는 공식 다운로드 센터의 별도 도구) | 범위 밖 |

## 설정 필드

### EQ ([공통 문서](ktmicro.md#eq))

| 항목 | 값 |
| --- | --- |
| 밴드 수 | 5 |
| 주파수 | 30 ~ 20000 Hz. 주파수 2배 모델은 2 Hz 단위(장치가 절반을 저장) |
| 게인 | −12 ~ +12 dB, 0.1 dB |
| Q | 0.1 ~ 10.0, 0.1 |
| 전체 게인 | 없음 |
| 필터 종류 | 피킹 `0`, 로우패스 `1`, 하이패스 `2`, 로우 셸프 `3`, 하이 셸프 `4` |
| 응답 곡선 샘플레이트 | 44100 (그리기용, 앱이 필터 곡선을 그릴 때 쓰는 값. 장치는 스스로 계산) |

- **기본 밴드:** dacctl의 평탄 설정(평탄으로 되돌리기)은 앱 코드에 들어 있는 이 장비용 기본 EQ 문자열(`EQ_DEFAULT_SOUND_EFFECTS`: 30, 200, 1300, 1800, 7700 Hz, Q 0.3, 0.5, 2, 0.7, 0.5)의 주파수와 Q에 게인 0 dB, 모두 피킹입니다.
  앱은 이 문자열을 정의만 하고 쓰지 않습니다. 주파수가 모두 짝수라 2배 모델에서도 그대로 저장됩니다.

### 마이크 게인 ([공통 문서](ktmicro.md#마이크-게인-레지스터-0x65-앱의-digital-adc))

| 항목 | 값 |
| --- | --- |
| 범위 | −60 ~ +12 dB, 1 dB |
| 쓰기 | `65 00 00 00 57 00 <dB × 2> 00 00 00`, 400 ms, 커밋 `00 00 00 00 53 …` |
| dacctl | `mic_gain`. 처음 읽기 전에는 쓰지 않음. 슬라이더를 놓을 때만 씀 |

### 실기기 초기 상태 (devicePEQ 기록)

devicePEQ 사용자의 장비이므로 공장 기본값인지는 모릅니다. dacctl 시뮬레이터가 이 상태로 시작합니다 (`?demo=tanchjim.one-dsp`, `tanchjim.bunny`, `tanchjim.fission`).
다른 모델의 시뮬레이터는 위 기본 EQ 문자열의 게인(−3.2, −5.8, −0.5, −3.8, −3.5 dB)으로 시작합니다 (지어낸 상태).

| 모델 | 밴드 0 | 밴드 1 | 밴드 2 | 밴드 3 | 밴드 4 |
| --- | --- | --- | --- | --- | --- |
| ONE DSP (저장값 → 앱 해석) | 30 → 60 Hz, −4.0 dB, Q 3.0, **로우 셸프** | 200 → 400 Hz, −3.0 dB, Q 8.0 | 800 → 1600 Hz, −0.3 dB, Q 0.5 | 1700 → 3400 Hz, −4.0 dB, Q 0.6 | 4500 → 9000 Hz, −5.0 dB, Q 6.0 |
| BUNNY | 50 Hz, −4.0 dB, Q 6.0 | 200 Hz, +6.0 dB, Q 0.5 | 800 Hz, −0.3 dB, Q 0.5 | 1700 Hz, −3.0 dB, Q 4.5 | 7500 Hz, −6.0 dB, Q 7.0 |
| FISSION | 30 Hz, +10.0 dB, Q 0.3 | 200 Hz, −6.5 dB, Q 0.4 | 1300 Hz, −1.2 dB, Q 0.9 | 3000 Hz, −4.8 dB, Q 0.4 | 9000 Hz, −9.5 dB, Q 4.0 |

- 표에 없는 필터 종류는 모두 피킹(`00`)입니다.
- 쓰기 응답: ONE DSP는 `byte0`에 하나씩 늘어나는 수(`02` …`0B`), BUNNY와 FISSION은 레지스터. 커밋 응답은 셋 모두 `00 00 00 00 53 00 03 00 00 00`.
- devicePEQ가 함께 읽은 `0x24`는 ONE DSP·BUNNY `03`, FISSION `01`, `0x66`은 ONE DSP `00`, BUNNY `FA`, FISSION `FE FE` (dacctl과 공식 앱은 읽지 않음).

## 연결 절차

[공통 문서](ktmicro.md#연결-절차-공식-앱)와 같습니다. dacctl의 초기 조회 (각 10바이트, 응답을 기다린 뒤 20 ms):

```
27 … 29 … 2B … 2D … 2F 00 00 00 52 00 00 00 00 00    밴드 0..4 Q·종류
26 … 28 … 2A … 2C … 2E 00 00 00 52 00 00 00 00 00    밴드 0..4 게인·주파수
65 00 00 00 52 00 00 00 00 00                        마이크 게인 (있는 모델만)
```

## 타이밍과 견고성

- 쓰기는 공식 앱처럼 응답을 받고 400 ms 간격입니다. EQ 적용은 프레임 11개라 약 4.4초, 마이크 게인은 약 0.8초 걸립니다.
- 그 밖은 [공통 문서](ktmicro.md#타이밍과-견고성).

## 안전 수칙

[공통 문서](ktmicro.md#안전-수칙). 레지스터 `0x26`–`0x2F`, `0x65`(마이크 게인이 있는 모델만)와 커밋만 보냅니다.

## 실기기 확인 기록

없음. 써 보신 분은 [장비 보고](https://github.com/jeyraof/dacctl/issues/new?template=device-report.yml)로 Protocol log를 보내 주세요.
L3 검증 때 확인할 것:

1. 연결과 조회: 읽기 응답 10개(와 `0x65`)가 위 배치대로 오는지, 쓰기 응답의 `byte0`.
2. **ONE DSP·ZERO DSP·TANYA DSP의 주파수:** 공식 앱에 보이는 주파수와 dacctl에 보이는 주파수가 같은지 (devicePEQ와 공식 앱이 다름).
3. 되돌리기 쉬운 쓰기 하나(게인 작은 밴드 하나)를 적용하고 다시 읽기, 원래 값으로 되돌리기.
4. USB를 뽑았다 꽂은 뒤 유지되는지 (커밋의 뜻).
5. 마이크 게인을 쓰고 다시 읽기.

## 미해결 항목

- 여덟 모델의 PID. PID를 모르는 모델은 장치 선택 창에 나오지 않을 수 있습니다 ([식별](ktmicro.md#식별)).
- 공장 기본 EQ.
- [공통 문서의 미해결 항목](ktmicro.md#미해결-항목).
