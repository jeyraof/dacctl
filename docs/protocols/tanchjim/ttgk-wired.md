# TANCHJIM USB DSP 이어폰과 DSP M (OLA II DSP, BUNNY G, DSP M)

공통 프레임 형식, 명령, 응답 해석, 쓰기 순서는 [TANCHJIM TTGK 공통 문서](ttgk.md)를 따릅니다.
이 문서는 공식 TANCHJIM 앱이 STARGATE II와 같은 TTGK 경로로 다루는 USB-C DSP 이어폰 두 모델과 DSP M 케이블의 식별 정보, 범위, 지원 기능만 다룹니다.
세 모델 모두 프레임은 STARGATE II와 같고, 다른 것은 마이크 게인이 있느냐(DSP M은 없음)와 식별 방법뿐입니다.

## 요약

| dacctl 모델 (id) | 공식 앱 (`DeviceBaseInfo`) | USB product string (공식 앱) | USB ID | 밴드 | 마이크 게인 | 제품 |
| --- | --- | --- | --- | --- | --- | --- |
| OLA II DSP (`tanchjim.ola-ii-dsp`) | `OLA_II_DSP`, 표시 이름 TANCHJIM-OLA II DSP | `TANCHJIM-OLA II DSP` | 모름. VID `0x3302` 추정 | 8 | 있음 | OLA II 이어폰의 Type-C DSP 케이블 판 (공식 제품 페이지의 "Type-C DSP" 선택지, 인라인 마이크) |
| BUNNY G (`tanchjim.bunny-g`) | `BUNNY_GAME`, 표시 이름 TANCHJIM-BUNNY FOR GAMING | `BUNNY FOR GAMING` | 모름. VID `0x3302` 추정 | 8 | 있음 | USB-C 전용 게이밍 이어폰, 마이크 있음 |
| DSP M (`tanchjim.dsp-m`) | `DSP_M`, 표시 이름 TANCHJIM-DSP M | `TANCHJIM-DSP M` | `3302:129D` (공식 앱의 PID 표, 아래) | 8 | 없음 (`NO_MICROPHONE`) | 분리형 케이블 이어폰용 USB-C DSP 변환기. 앱의 장치 그림에 "DSP-Master"라고 적혀 있음 |

| 항목 | 값 |
| --- | --- |
| 전송 | USB HID, 리포트 ID `0x4B` ([TTGK](ttgk.md)) |
| 설정이 장치에 저장됨 | 예로 추정 (공식 앱이 EQ와 마이크 게인을 쓸 때마다 저장 순서를 보냄). 미확인 |
| 단계 | **L2 구현 (Unverified)**: 8밴드 PEQ와 전체 게인, 마이크 게인(DSP M 제외), 펌웨어 버전. 공식 Android 앱 2.5.8 기준 |

공식 앱이 같은 묶음으로 다루는 PINTO DSP와 RITA·RITA AT의 USB 항목은 넣지 않았습니다 ([아래](#넣지-않은-모델)).

## 출처와 검증 상태

| 출처 | 내용 | 신뢰도 |
| --- | --- | --- |
| 공식 TANCHJIM Android 앱 2.5.8 (https://tanchjim.com/services/ 의 APK, sha256 `a19e3555…298a57d`, 2026-12-07 받음), 정적 분석 | product string과 USB 경로의 모델 선택 (`DeviceBaseInfo`, `DeviceInfoHelper.createDeviceBean`), TTGK 묶음 (`TTGK_PROTOCOL_DEVICE`, `TTGK_WIRED_EARPHONES`), 밴드 수 (`getEqPointNum`), 마이크 유무 (`NO_MICROPHONE`), DSP M의 PID (`StarGate2Command.getDeviceByVidPid`), 화면별 기능 (`WireRodFragment`, `SpaceIIGameActivity`), EQ 범위 (`CustomizeEffectsActivity`), 마이크 게인 범위 (`MicrophoneGainSetActivity`), 가상 채널 곡선 (`VirtualChannelType`, `VirtualChannelFragment`, `Space2Command`), 연결 관리 (`CommandProcessingCenter`, `DeviceCommunicateHelper`) | 높음 (제조사 구현) |
| 공식 제품 페이지 (2026-12-07): [OLA II](https://tanchjim.com/products/earphones/iem/ola-ii/), [BUNNY G](https://tanchjim.com/products/earphones/iem/bunny-g/), [RITA](https://tanchjim.com/products/earphones/over-ear/rita/), [RITA AT](https://tanchjim.com/products/earphones/tws/rita-at/) | OLA II의 Type-C DSP 판과 8밴드 PEQ, 제품 사진. BUNNY G 페이지는 USB나 DSP를 언급하지 않음. RITA·RITA AT 페이지는 USB-C를 충전 입력(5V-1A)으로만 적음 | 높음 |
| [pragmaticaudio.com OLA II 리뷰](https://www.pragmaticaudio.com/reviews/2026/08/tanchjim-ola-ii/) (2026-08) | OLA II Type-C DSP 케이블의 인라인 리모컨과 마이크, 8밴드 PEQ, 필터 편집기에서 옮겨 적은 기본 EQ (아래) | 커뮤니티 |
| BUNNY G 판매처·리뷰 ([theaudiostore.in](https://www.theaudiostore.in/products/tanchjim-bunny-g-type-c-dsp-gaming-iem-earphones-with-microphone), [mobileaudiophile.com](https://mobileaudiophile.com/in-ear-earphones-iem-iems-reviews/tanchjim-bunny/) 등, 2026-12-07 검색) | USB-C 전용(3.5 mm 판 없음), 케이블의 DSP, 마이크, 앱의 PEQ·게임 EQ·가상 채널 | 커뮤니티 |
| [pragmaticaudio.com RITA 리뷰](https://www.pragmaticaudio.com/reviews/2026/03/tanchjim-rita/) (2026-03), RITA 제품 페이지 | RITA의 USB-C는 충전용, 유선은 3.5 mm. USB 오디오 언급 없음 | 커뮤니티, 공식 |
| [devicePEQ](https://github.com/jeromeof/devicePEQ) (0BSD) `devicePEQ/usbDeviceConfig.js` | `TANCHJIM-OLA II DSP`를 WalkPlay 장비로 다루고 Q 상한을 5.00으로 둠 ("Tanchjim 앱이 Q를 5.00으로 제한"). OLA II의 PID를 `0xC20C`로 추정 (근거 없이 이웃 PID에서 추정했다고 적음). WalkPlay PID 목록에 `0x129D` 있음 | 참고 (실기기 기록 없음) |
| dacctl 실기기 테스트 | 없음 | — |

## 식별

공식 앱은 USB 장치를 VID로 거르지 않고 모두 목록에 올린 뒤 USB product string으로 모델을 고릅니다 (`UsbHelper.getDeviceList`, `DeviceInfoHelper.createDeviceBean`).
이름은 공백까지 정확히 같아야 합니다. dacctl은 앞뒤 공백을 무시하고 대소문자를 구분하지 않습니다.

| product string | 공식 앱의 모델 | dacctl |
| --- | --- | --- |
| `TANCHJIM-OLA II DSP` | `OLA_II_DSP` | OLA II DSP |
| `BUNNY FOR GAMING` (TANCHJIM 접두어 없음. 앱 화면의 `TANCHJIM-BUNNY FOR GAMING`은 표시 이름일 뿐) | `BUNNY_GAME` | BUNNY G |
| `TANCHJIM-DSP M` | `DSP_M` | DSP M |

- **DSP M의 PID `0x129D` (공식 앱, 추정):** 앱은 펌웨어 복구 장치의 메모리에서 읽은 VID/PID(`80 0D` 응답의 바이트)를 모델로 바꾸는 표를 갖고 있고,
  거기서 `02 33` `9D 12`(리틀 엔디언, VID `0x3302` PID `0x129D`)가 `DSP_M`입니다. 같은 표의 STARGATE II PID `0x43D4`는 실기기 기록과 일치하므로
  `0x129D`도 DSP M이 평소에 쓰는 PID로 봅니다. devicePEQ의 WalkPlay PID 목록에도 있습니다. dacctl은 이 PID와 product string 둘 다로 DSP M을 찾습니다.
- **이어폰 두 모델의 VID (추정):** 앱 코드에 이어폰의 VID/PID는 없습니다. dacctl은 WalkPlay의 VID `0x3302` 장치 가운데 위 product string을 찾습니다
  (`name_filters`. STARGATE II·DSP M이 이 VID이고, devicePEQ도 OLA II DSP를 WalkPlay 장비로 다룸). 다른 VID를 쓰는 장치면 dacctl이 찾지 못하니 보고를 부탁합니다.
  장치 선택 창의 필터는 이미 STARGATE II가 넣는 `0x3302` 전체 그대로입니다.
- 펌웨어 업데이트·복구 장치 `0x0666:0x0888`은 이름이 무엇이든 식별하지 않습니다 ([TTGK 안전 수칙](ttgk.md#안전-수칙)).

### 넣지 않은 모델

- **PINTO DSP** (`PINTO_DSP`, product string `TANCHJIM-PINTO DSP`): 공식 앱에는 있지만 공개된 제품 정보가 없습니다.
- **RITA, RITA AT의 USB 항목** (`RITA_DSP`, `RITA_AT_DSP`): 공식 앱 2.5.8은 USB 장치 `TANCHJIM-RITA DSP`·`TANCHJIM-RITA`를 `RITA_DSP`로,
  `TANCHJIM-RITA AT DSP`·`TANCHJIM-RITA AT`를 `RITA_AT_DSP`로 받아 TTGK 유선 이어폰으로 다룹니다 (USB 장치 전용 `createDeviceBean(UsbDevice)`.
  같은 이름의 블루투스 장치는 블루투스 프로토콜 `RITACommand`로 다룸). 하지만 RITA·RITA AT는 블루투스 헤드폰이고, 공식 제품 페이지는 USB-C를 충전 입력으로만 적으며,
  리뷰도 유선 연결은 3.5 mm 아날로그라고 적습니다. USB HID로 나타난다는 근거가 앱 코드뿐이라, 실기기가 USB HID 인터페이스를 보여 줄 때까지 dacctl은 넣지 않습니다
  (지원하지 않는 모델 표에도 넣지 않음).

## 앱별 메뉴 이름

출처: 공식 Android 앱 2.5.8의 영어·중국어 문자열과 화면 배치 (2026-12-07). 공식 웹앱은 없습니다. 이름은 [STARGATE II](stargate-ii.md#앱별-메뉴-이름)와 같습니다.

| 필드 | 공식 Android 앱 (영어 / 중국어) | dacctl |
| --- | --- | --- |
| EQ 편집 화면 | EQ Customize | Parametric EQ (파라메트릭 EQ) |
| EQ 전체 게인 (`80 03` / `01 03`) | Preamp, Preamp Settings / Preamp设置 | Global Gain (전체 게인) |
| EQ 적용 | Apply | Apply to device (장치에 적용) |
| 마이크 게인 (`80 02` / `01 02`, DSP M 제외) | Microphone Gain Setting / 麦克风增益设置 | Microphone Gain (마이크 게인) |
| 펌웨어 버전 | `V`를 붙여 표시 | `V` 없이 |

## 지원 기능

공식 앱의 장치 화면(`WireRodFragment.judgeMicrophoneGainSet`, `specialUI`)이 모델마다 보여 주는 것:

| 기능 | OLA II DSP, BUNNY G | DSP M | dacctl |
| --- | --- | --- | --- |
| 8밴드 PEQ와 전체 게인 (EQ Customize) | 있음 | 있음 | 구현 (피킹만). 적용은 버튼으로만, 매번 플래시에 저장됨 |
| 마이크 게인 (−15 ~ +15 dB) | 있음 | 없음 (`NO_MICROPHONE`) | 이어폰 두 모델만 구현. 슬라이더를 놓을 때만 씀 |
| 공식 프리셋, 게임 EQ, 커뮤니티 EQ | 있음 (카드 셋). 모두 TANCHJIM 서버에서 받음 | 있음 (줄 셋). 서버 | 없음 (dacctl은 제조사 서버를 쓰지 않음) |
| 게임 EQ 화면의 가상 채널 탭 | 있음 | 있음 | 없음 ([아래](#가상-채널-곡선-넣지-않음)) |
| 게임 EQ 화면의 전술 인지 탭 (발소리·총소리 강조 조합) | 있음 | 있음 | 없음 (조합 목록을 서버에 저장) |
| 이어폰 선택 (`OPTIONAL_HEADPHONES`) | 없음 | 있음 (서버 목록) | 없음 |
| 펌웨어 업데이트 | 있음 | 있음 | 범위 밖 ([안전 수칙](ttgk.md#안전-수칙)) |

- 앱의 `hasVirtualChannelDevice()`(FOLA, DSP M, TTGK 유선 이어폰)는 2.5.8 어디에서도 쓰이지 않습니다. 장치 화면의 가상 채널 줄은 FOLA에만 나오고,
  TTGK 장치(STARGATE II 포함)는 게임 EQ 화면(`SpaceIIGameActivity`)의 세 번째 탭으로 가상 채널에 들어갑니다.

## 설정 필드

### EQ (공식 앱의 TTGK 범위)

앱의 EQ 편집기는 블루투스 헤드셋이 아닌 TTGK 장치에 모두 STARGATE II의 범위를 씁니다 (`CustomizeEffectsActivity.initRang` → `changeStargate2Rang`).

| 항목 | 값 |
| --- | --- |
| 밴드 수 | 8 (앱의 `getEqPointNum`) |
| 주파수 | 20 ~ 20000 Hz, 1 Hz 단위 |
| 게인 | −10 ~ +10 dB, 0.1 dB 단위 |
| Q | 0.10 ~ 5.00, 0.01 단위 (devicePEQ가 OLA II DSP에 둔 Q 상한 5.00과 같음) |
| EQ 전체 게인 (Preamp) | −8 ~ +4 dB, 1 dB 단위 (앱의 기본 범위) |
| 계수 계산 샘플레이트 | 96000 |
| 필터 종류 | dacctl은 피킹만 (`02`) |

- **기본 밴드:** 앱에는 이 모델들의 기본 EQ가 없습니다. dacctl의 평탄 설정은 STARGATE II와 같은 31, 62, 125, 250, 500, 1000, 4000, 16000 Hz, Q 0.75, 0 dB입니다.
- **프리셋:** 공식·게임·커뮤니티 EQ는 서버에서 받아 오고 APK에 이 모델들의 것은 없으므로 넣지 않습니다. dacctl 사용자 프리셋은 32부터의 번호를 `byte35`에 씁니다.
- **OLA II DSP의 기본 EQ (커뮤니티, 참고):** OLA II 리뷰가 필터 편집기 화면에서 옮겨 적은 값은 전체 게인 −2 dB, 피킹 8개
  (50 Hz Q 0.5 +2.0, 551 Hz Q 2.3 +2.0, 738 Hz Q 3.6 +1.2, 1433 Hz Q 1.1 −2.5, 2943 Hz Q 3.7 +3.0, 3461 Hz Q 0.7 −2.0, 5749 Hz Q 4.0 +1.9, 12400 Hz Q 3.0 −5.0)입니다.
  장치 바이트가 아니므로 dacctl의 기본값이나 프리셋으로 쓰지 않고, 시뮬레이터(`?demo=tanchjim.ola-ii-dsp`)의 처음 상태로만 씁니다.

### 가상 채널 곡선 (넣지 않음)

앱에 내장된 곡선 여섯 개(`VirtualChannelType`)입니다. 5밴드 곡선을 앱이 `0 20 0.75`(0 dB, 20 Hz, Q 0.75)로 채워 8밴드로 만듭니다 (`Space2Command.supplementaryFrequencyPoints`).

| 밴드 | 1 | 2 | 3 | 4 | 5 | 6 ~ 8 |
| --- | --- | --- | --- | --- | --- | --- |
| 주파수 (Hz) | 30 | 356 | 4025 | 10800 | 15230 | 20 |
| Q | 0.3 | 0.5 | 0.2 | 0.6 | 0.9 | 0.75 |
| 게인 (dB) | G1 | −8 | −9 | G2 | G2 | 0 |

| 곡선 | G1 | G2 |
| --- | --- | --- |
| 5.1 큰 공간 / 보통 / 작은 공간 | 0 / −1 / −2 | 4 / 3 / 2 |
| 7.1 큰 공간 / 보통 / 작은 공간 | 3 / 2 / 1 | 7 / 6 / 5 |

앱이 쓰는 방식 (`VirtualChannelFragment` → `getTypeCQGain(…, isPk = false, …)` → `getStargateFinalCmd`):

- 밴드 프레임과 저장 순서는 [EQ 적용](ttgk.md#쓰기-순서-공식-앱)과 같습니다.
- **필터 종류 바이트:** 게임용 기본값을 써서 밴드 5(번호 4, 15230 Hz)에 `04`(로우패스), 나머지에 `02`를 씁니다. 계수는 모두 피킹 식입니다.
- **프리셋 번호:** 가상 채널 화면은 번호(`eqNumberIndex`)를 정하지 않으므로 마지막으로 정해진 값(앱을 켠 뒤 처음이면 0)이 그대로 들어갑니다.
- **전체 게인:** 곡선에 전체 게인이 없어서, 마지막으로 읽거나 쓴 값을 그대로 씁니다.

프리셋 번호가 정해져 있지 않고 종류 바이트도 dacctl의 쓰기(언제나 `02`)와 달라서 공식 프리셋으로 넣지 않았습니다. 같은 값을 PEQ 편집기에 직접 넣을 수는 있습니다 (종류 바이트 `02`, 번호 20).

### 마이크 게인 (이어폰 두 모델)

[STARGATE II](stargate-ii.md#설정-필드)와 같습니다: −15 ~ +15 dB 1 dB 단위 (TTGK 장비의 슬라이더 범위),
슬라이더를 놓거나 −/+를 누를 때 `01 02 02 00 <dB>`, `01 0A 04 00 00 FF FF`, `01 01`을 400 ms 간격으로. 화면을 열 때 `80 02`로 읽습니다.
DSP M은 앱이 이 화면을 숨기므로(`NO_MICROPHONE`) dacctl도 조회·설정하지 않습니다.

## 연결 절차

[공통 문서](ttgk.md#연결-절차-공식-앱)와 같습니다. dacctl의 초기 조회 (각 63바이트, 응답을 기다린 뒤 20 ms):

```
80 0C                             버전
80 09 1F 00 00 … 80 09 1F 00 07   EQ 밴드 8개
80 03 02 00 00                    전체 게인
80 02                             마이크 게인 (DSP M은 보내지 않음)
```

### 공식 앱의 연결 관리 (프레임과 무관)

앱의 `isDSPDevice()`는 KT Micro DSP 이어폰과 함께 TTGK 유선 이어폰(OLA II DSP, BUNNY G 등)에도 참입니다 (DSP M, STARGATE II는 아님).
그래서 앱은 이 모델들의 USB 연결(인터페이스)을 쓸 때만 열고 곧 닫습니다: 저장 순서를 보낸 뒤, 장치 화면이 지금 EQ의 이름을 정한 뒤, 앱이 백그라운드로 갈 때,
장치 목록이나 장치 화면이 아닌 곳에서 USB 권한을 받은 직후에 닫고, EQ·마이크 게인을 쓰기 전에 다시 엽니다
(`CommandProcessingCenter.saveReg`, `DeviceCommunicateHelper.connect`·`disconnect`, EQ를 쓰는 화면마다 `connect()`).
이때 장치로 보내는 프레임은 없습니다. 이유는 알 수 없습니다 (추정: 이어폰 리모컨 같은 다른 기능에 인터페이스를 돌려주려는 것).
dacctl은 WebHID 장치를 열어 둔 채로 씁니다. 이것이 장치 동작에 영향을 주는지는 미확인입니다.

## DSP M이 다른 점

- 프레임, 순서, 대기 시간은 다른 TTGK 장비와 같습니다. 저장 순서의 첫 프레임 이름이 `DSP_M_CMD_SAVE_REG`이지만 앱은 모든 TTGK 장비에 이 프레임을 씁니다.
- 앱의 `isStargate2()`는 DSP M에도 참이지만 2.5.8에서는 `DeviceInfoHelper` 밖에서 쓰이지 않습니다.
- 마이크 게인이 없고, 서버의 이어폰 목록에서 연결한 이어폰을 고르는 화면(`OPTIONAL_HEADPHONES`)이 있습니다 (범위 밖).

## 타이밍과 견고성

쓰기는 공식 앱처럼 400 ms 간격입니다. EQ 적용은 프레임 11개라 약 4.4초 걸립니다. 그 밖은 [공통 문서](ttgk.md#타이밍과-견고성).

## 안전 수칙

[공통 문서](ttgk.md#안전-수칙). 펌웨어 업데이트 화면의 명령(`80 0E`, `80 0D`, `01 0D`, `01 FF`)과 복구 장치 `0x0666:0x0888`은 쓰지 않습니다.

## 실기기 확인 기록

없음. 써 보신 분은 [장비 보고](https://github.com/jeyraof/dacctl/issues/new?template=device-report.yml)로 Protocol log를 보내 주세요.
L3 검증 때 확인할 것: VID/PID와 product string, 초기 조회 응답의 배치, 마이크 게인을 쓰고 다시 읽기, EQ 적용 뒤 다시 읽기와 USB를 뽑았다 꽂은 뒤 유지, 공식 앱과 교차 확인.

## 미해결 항목

- 이어폰 두 모델의 VID/PID. VID `0x3302`는 추정입니다. devicePEQ가 추정한 OLA II PID `0xC20C`는 근거가 없어 쓰지 않았습니다.
- DSP M의 PID `0x129D`가 평소 PID인지 (공식 앱의 복구용 표에만 있음).
- RITA, RITA AT가 USB HID 장치로 나타나는지 ([넣지 않은 모델](#넣지-않은-모델)). 나타나면 product string, VID/PID와 초기 조회 응답을 보고 다시 검토합니다.
- 앱이 이어폰 연결을 자주 닫는 이유와, dacctl이 연결을 열어 두는 것이 장치에 영향을 주는지.
- 공장 기본 EQ (OLA II DSP는 리뷰의 화면 값만 있음).
- 가상 채널 곡선을 쓸 때 장치가 종류 바이트 `04`를 계산에 쓰는지 ([공통 문서의 미해결 항목](ttgk.md#미해결-항목)).
- [공통 문서의 미해결 항목](ttgk.md#미해결-항목).
