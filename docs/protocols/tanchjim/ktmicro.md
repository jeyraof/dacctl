# TANCHJIM KT Micro 레지스터 프로토콜 (DSP 이어폰)

공식 TANCHJIM Android 앱이 "DSP" 장비(앱의 `DeviceInfoHelper.DSP_DEVICE_TYPES`, 내부 이름 "FeiFan" `isFeiFanProtocolDevice`)를 USB로 제어할 때 쓰는 프로토콜입니다.
KT Micro DSP 칩(USB VID `0x31B2`)의 레지스터를 **HID 리포트 `0x4B`**, 10바이트 프레임으로 읽고 씁니다.
[TTGK](ttgk.md)와 리포트 ID만 같고 프레임은 전혀 다릅니다. 모델별 차이(주파수 저장 방식, 마이크 게인)는 [DSP 이어폰 모델 문서](dsp-earphones.md)에 있습니다.

공식 앱이 이 프로토콜로 묶는 장비 (11개, 모두 dacctl에 있음): ONE DSP, ZERO DSP, TANYA DSP, ZERO ULTIMA, BUNNY(BUNNY DSP), FISSION, FISSION Rational HiFi Edition, EA FORCE, FOLA, ORIGIN Lost Manor(ORIGIN AT), DSP S.

> **dacctl은 레지스터 명령을 함부로 보내지 않습니다.** 이 프로토콜은 레지스터 번호를 그대로 보내는 형식이라, dacctl은 공식 앱이 쓰는 레지스터
> (EQ 밴드 `0x26`–`0x2F`, 마이크 게인 `0x65`)와 커밋만 보냅니다. 다른 레지스터는 읽지도 쓰지도 않습니다 ([허용 레지스터 맵](#허용-레지스터-맵), [안전 수칙](#안전-수칙)).

## 출처와 검증 상태

| 출처 | 내용 | 신뢰도 |
| --- | --- | --- |
| 공식 TANCHJIM Android 앱 2.5.8 (공식 다운로드 센터 https://tanchjim.com/services/ 의 APK, sha256 `a19e3555…298a57d`, 2026-12-07 받음), 정적 분석 | 프레임 문자열, 조회·쓰기 순서, 응답 해석, 값 변환(반올림·버림), 필터 종류 표, 주파수 절반 저장 모델, 마이크 게인 화면과 범위, 장치 목록 (`DSPCommand`, `CommandProcessingCenter`, `DeviceCommunicateHelper`, `UsbConnectProvider`, `ByteUtils`, `DeviceInfoHelper`, `DeviceBaseInfo`, `DSPProductType`, `FilterTypeMapping`, `AutoEqHelper`, `CustomizeEffectsActivity`, `FreqGainQAdapter`, `MicrophoneGainSetActivity`, `WireRodFragment`, `DoubleExtKt`, `StringExtKt`) | 높음 (제조사 구현) |
| [jeromeof/devicePEQ](https://github.com/jeromeof/devicePEQ) (0BSD) 실기기 기록 `tests/captures/ktmicro_tanchjim_one_dsp.json`, `ktmicro_tanchjim_bunny_dsp.json` (2026-05-03), `ktmicro_tanchjim_fission_dsp.json` (2026-05-08) | VID/PID, product string, 읽기·쓰기·커밋 응답의 실제 바이트 | 실기기 기록 (커뮤니티). devicePEQ는 자기 형식의 요청(공식 앱이 쓰지 않는 `0x24`, `0x66` 포함)을 보냈으므로 **응답 바이트만** 씀 |
| devicePEQ `devicePEQ/ktmicroUsbHidHandler.js`, `usbDeviceConfig.js` | 프레임 형식, 필터 종류 일부, 모델별 설정(`compensate2X`), 다른 브랜드의 같은 PID | 참고. 공식 앱과 다른 곳은 [미해결 항목](#미해결-항목) |
| dacctl 실기기 테스트 | 없음 | — |

> 이 문서는 프로토콜을 사실관계(바이트 표, 순서, 규칙)로 기술합니다. 제조사 코드나 바이너리는 저장소에 넣지 않습니다.
> 바이트 위치는 리포트 ID를 뺀 데이터 기준입니다 (WebHID가 넘기는 형식). 공식 앱의 코드는 리포트 ID `4B`를 앞에 붙인 배열로 다루므로 앱 코드의 위치보다 하나 작습니다.

## 전송 계층

- **공식 앱 (Android USB 호스트 API):** [TTGK](ttgk.md#전송-계층)와 같은 연결 코드입니다. 인터럽트·벌크 엔드포인트가 있는 인터페이스(HID)를 차지하고,
  8바이트보다 긴 프레임은 OUT 엔드포인트로 씁니다. 이 프로토콜의 프레임은 리포트 ID를 포함해 11바이트라 언제나 이 길로 갑니다.
- **모든 프레임 뒤에 응답을 읽습니다.** 앱은 조회든 쓰기든 커밋이든 보내고 나서 IN 엔드포인트를 최대 5초 동안 읽습니다 ("쓰기만" 모드를 쓰지 않음. TTGK와 다름).
- 앱이 보내는 첫 바이트는 언제나 `4B`이고, 인터럽트 전송의 첫 바이트는 HID 리포트 ID입니다. 그래서 **WebHID로는 `sendReport(0x4B, 10바이트)`** 와 같습니다.
- 장치 → 호스트: 입력 리포트 `0x4B`, 10바이트 (devicePEQ 실기기 기록 세 개 모두).
- 리포트 설명자, 다른 리포트 ID의 유무: 미확인.

## 프레임 형식

```
 byte:  0      1   2   3    4    5    6    7    8    9
      +------+---+---+---+----+---+----+----+----+----+
      | REG  | 00| 00| 00| OP | 00| d0 | d1 | d2 | d3 |
      +------+---+---+---+----+---+----+----+----+----+
```

| OP | 뜻 | 요청 | 응답 (실기기 기록) |
| --- | --- | --- | --- |
| `52` (`R`) | 레지스터 읽기 | `<REG> 00 00 00 52 00 00 00 00 00` | `<REG> 00 00 00 52 00 <d0 d1 d2 d3>`: 레지스터를 되풀이하고 값을 담음 |
| `57` (`W`) | 레지스터 쓰기 | `<REG> 00 00 00 57 00 <d0 d1 d2 d3>` | `byte4` = `57`, `byte6` = `03`. **`byte0`은 모델마다 다름** (아래) |
| `53` (`S`) | 커밋 (앱의 `CMD_SAVE_REG`) | `00 00 00 00 53 00 00 00 00 00` | `00 00 00 00 53 00 03 00 00 00` |

- **쓰기 응답의 `byte0` (실기기 기록):** BUNNY DSP와 FISSION DSP는 레지스터를 되풀이합니다 (`26 00 00 00 57 00 03 …`).
  **ONE DSP는 레지스터 대신 하나씩 늘어나는 수를 씁니다** (`26`을 쓰면 `02 …`, `27`이면 `03 …`, … `2F`면 `0B …`).
  그래서 dacctl은 읽기 응답을 (리포트 `0x4B`, `byte0` = 레지스터, `byte4` = `52`)로, 쓰기와 커밋 응답을 `byte4`(`57`, `53`)만으로 짝짓습니다.
- 쓰기·커밋 응답의 `byte6` `03`이 무슨 뜻인지는 모릅니다 (미확인). dacctl은 응답의 값으로 쓰지 않습니다.
- devicePEQ 기록에서 쓰기 응답이 읽기 응답처럼 레지스터를 되풀이하는 경우(BUNNY)가 있으므로, **`byte4`가 `52`가 아닌 응답은 값으로 해석하지 않습니다.**
  (BUNNY의 `26 00 00 00 57 00 03 00 00 00`을 읽기로 해석하면 게인 +0.3 dB, 0 Hz가 됨.)
- 다중 바이트 값은 리틀 엔디언입니다.

## 허용 레지스터 맵

dacctl이 주소로 쓰는 것은 아래가 전부입니다. 코어는 이 표의 레지스터만 만들 수 있는 형(`Register`)으로 프레임을 만들고, 드라이버 API는 레지스터 번호를 받지 않습니다 (EQ 값과 마이크 게인만).

| 레지스터 | 필드 (`d0 d1 d2 d3`) | 값 | 읽기/쓰기 | 모델 | 출처 |
| --- | --- | --- | --- | --- | --- |
| `0x26 + 2n` (n = 0..4: `26 28 2A 2C 2E`) | `d0 d1` 게인, `d2 d3` 주파수 | 게인: dB × 10, int16 LE. 주파수: Hz, 16비트 LE (앱은 부호 있는 값으로 읽음). **ONE DSP·ZERO DSP·TANYA DSP는 절반**을 저장 ([아래](#주파수-2배-모델)) | 읽기, 쓰기 | 11개 모두 | 앱 `DSPCommand` (`eqCommandArray`, `modeDataInit`, `decodeEQCommand`, `getTypeCQGain`), 실기기 기록 |
| `0x27 + 2n` (`27 29 2B 2D 2F`) | `d0 d1` Q, `d2` 필터 종류, `d3` | Q × 1000, 16비트 LE (앱은 부호 있는 값으로 읽음). 필터 종류는 [표](#필터-종류). `d3`은 앱이 읽지 않고 `00`으로 씀 | 읽기, 쓰기 | 11개 모두 | 같음 |
| `0x65` | `d0` 마이크 게인, `d1 d2 d3` | dB × 2, int8. `d1..d3`은 앱이 읽지 않고 `00`으로 씀 | 읽기, 쓰기 | ONE DSP, ZERO DSP, TANYA DSP, ZERO ULTIMA, BUNNY (앱이 마이크 게인 화면을 보여 주는 모델) | 앱 `CMD_GET_DIGITAL_ADC`, `saveADCCommand`, `decodeDigitalAdc` |
| 커밋 `00 00 00 00 53 …` | 없음 (모두 `00`) | — | 쓰기만 | 11개 모두 | 앱 `CMD_SAVE_REG` (`saveReg`) |

- **dacctl이 보내지 않는 것:** 위 표 밖의 모든 레지스터와 OP. 특히 devicePEQ가 읽고 쓰는 `0x24`(EQ 슬롯·켬/끔으로 추정)와 `0x66`(프리게인으로 추정)은
  **공식 TANCHJIM 앱이 보내지 않으므로** dacctl도 보내지 않습니다. devicePEQ의 `43`(clear) OP도 보내지 않습니다.
- 앱의 `CMD_BACKSTAGE_DISCONNECT`(DSP S 전용, 앱이 백그라운드로 갈 때)는 커밋과 바이트가 같습니다. dacctl은 따로 보내지 않습니다.

## EQ

5밴드 (앱의 `getEqPointNum`: 이 장비들은 기본값 5). 밴드 n의 게인·주파수는 `0x26 + 2n`, Q·필터 종류는 `0x27 + 2n`입니다.
**전체 게인(Preamp)은 없습니다**: 앱은 이 장비에서 Preamp 화면을 막고("The current device does not support Preamp adjustment") 관련 레지스터를 보내지 않습니다.

### 읽기 (앱의 `decodeEQCommand`)

| 값 | 해석 |
| --- | --- |
| 게인 | `d1 d0`을 부호 있는 16비트로 ÷ 10, 소수 첫째 자리로 반올림 (정수 ÷ 10이라 그대로) |
| 주파수 | `d3 d2`를 부호 있는 16비트로. 주파수 2배 모델은 × 2 |
| Q | `d1 d0`을 부호 있는 16비트로 ÷ 1000, **소수 첫째 자리로 반올림** (Java `Math.round`, 0.5는 올림). 장치에 0.707이 있으면 앱은 0.7로 보이고, 적용하면 700을 씀 |
| 필터 종류 | 앱은 받은 배열의 **끝에서 두 번째 바이트**의 16진 문자열에서 첫 글자를 버린 것(낮은 니블)을 씁니다. 응답이 리포트 ID 포함 11바이트이므로 `d2`입니다 |

- 앱은 `0x27`(밴드 0의 Q)을 받을 때 모은 값을 비우고 다시 세기 시작하므로, 반드시 `0x27`부터 읽습니다 (앱의 읽기 순서).
- 앱은 응답의 OP(`byte4`)를 보지 않고 레지스터 번호로만 해석합니다. 앱은 EQ 화면에서 읽기만 보내므로 문제가 없지만, dacctl은 OP까지 봅니다.
- 앱의 편집 화면은 20 Hz보다 낮은 주파수를 20으로 보여 줍니다. dacctl은 장치 값을 그대로 보여 주고, 편집기 범위(30 Hz 이상) 밖이면 고칠 때까지 쓰지 않습니다.

### 쓰기 (앱의 `getTypeCQGain`)

앱은 편집기의 값을 문자열("−3.2 30 0.3 …", 게인은 소수 한 자리, 주파수는 정수, Q는 소수 한 자리)로 만든 뒤 다음처럼 바이트를 만듭니다.

| 값 | 앱의 계산 | 바이트 |
| --- | --- | --- |
| 게인 | 양수: `(int)(float(게인) × 10)`. 음수: `(int)(65536 − float(|게인|) × 10)` (32비트 float, 버림) | `d0 d1`, 16비트 LE |
| 주파수 | `Integer.parseInt(주파수)`. 주파수 2배 모델은 `÷ 2` (정수 나눗셈, 버림) | `d2 d3`, 16비트 LE |
| Q | `(int)(float(Q) × 1000)` (버림) | `d0 d1`, 16비트 LE |
| 필터 종류 | `"0" + 종류 숫자` | `d2`, `d3` = `00` |

- **앱 편집기가 주는 모든 값(게인 −12 ~ +12 dB, Q 0.1 ~ 10의 0.1 단위)에서 이 버림 계산은 `게인 × 10`, `Q × 1000`을 정확히 냅니다**
  (dacctl 테스트 `gain_and_q_bytes_match_the_official_apps_truncation`에서 모두 비교). 음수 게인의 `65536 − x`는 16비트 2의 보수와 같습니다.
- dacctl은 편집기 단위 밖의 값(예: Q 0.75, 게인 2.25 dB, 99.6 Hz)을 먼저 앱 편집기의 단위로 반올림(0.5는 올림, 앱의 `Math.round`와 같음)한 뒤 위처럼 씁니다.
  앱 편집기는 그런 값을 받지 않습니다 ("Only one decimal place is allowed").

### 주파수 2배 모델

앱은 장치 이름의 약칭(`DeviceBaseInfo.abbreviation`)이 `DSPProductType`(`ZERO`, `ONE`, `TANYA`)이면 **읽은 주파수를 2배로, 쓸 주파수를 절반(정수 나눗셈)으로** 바꿉니다
(`getHalfOrDoubleFre`, `getTypeCQGain`). 해당 모델: ONE DSP(`ONE`), ZERO DSP(`ZERO`), TANYA DSP(`TANYA`). ZERO ULTIMA(약칭 `ZERO ULTIMA`)는 해당하지 않습니다.

- 이 모델들은 장치가 2 Hz 단위로 저장하므로 dacctl의 주파수 단위도 2 Hz입니다. 홀수 Hz를 쓰면 앱처럼 내려서 짝수가 됩니다 (1001 Hz → `500` → 다시 읽으면 1000 Hz).
- **devicePEQ와 다름:** devicePEQ는 ONE DSP에 `compensate2X: false`(주파수 그대로)를 둡니다. ONE DSP 실기기 기록의 밴드 0 주파수는 `1E 00`(30)으로,
  공식 앱으로 보면 60 Hz, devicePEQ로 보면 30 Hz입니다. 어느 쪽이 실제 필터 주파수인지는 기록만으로 알 수 없어 [미해결](#미해결-항목)로 두고 **공식 앱을 따릅니다.**

### 필터 종류

앱의 FeiFan 표 (`FilterTypeMapping.FEI_FAN_DECODE`/`ENCODE`):

| 바이트 | 종류 | 앱 표기 |
| --- | --- | --- |
| `0` | 피킹 | PK |
| `1` | 로우패스 | LP |
| `2` | 하이패스 | HP |
| `3` | 로우 셸프 | LS |
| `4` | 하이 셸프 | HS |

- **계수를 보내지 않습니다.** TTGK와 달리 장치가 종류·주파수·Q·게인으로 필터를 스스로 계산합니다.
- 앱의 EQ 편집기는 이 장비에서도 밴드마다 PK, LP, HP, LS, HS 다섯 가지를 고르게 하고 위 표의 `0`–`4`를 씁니다. 장치에서 읽은 종류를 그대로 보여 주고, 바꾸지 않으면 그대로 다시 씁니다.
  서버의 공식·커뮤니티 EQ는 함께 받은 종류 문자열을 쓰고, 없으면 `0 0 0 0 0`(모두 피킹)을 씁니다.
- 앱 코드에 `0 0 0 0 1`(밴드 5 로우패스, 이름은 게임용)이 있지만 쓰는 곳은 없습니다.
- 표에 없는 값을 읽으면 앱은 그 밴드를 건너뛰어 뒤 밴드의 종류가 한 칸씩 밀립니다 (앱의 결함). **dacctl은 모르는 종류가 하나라도 있으면 EQ를 보여 주지도 쓰지도 않고** 경고를 냅니다.
- 실기기 기록: ONE DSP의 밴드 0이 `03`(로우 셸프, 공장 설정으로 보임). 나머지 밴드와 BUNNY, FISSION은 모두 `00`.
- **dacctl:** 위 다섯 종류를 앱과 같은 바이트로 씁니다. 장치가 보고한 종류는 사용자가 바꾸지 않으면 그대로 씁니다.
  응답 곡선은 dacctl의 RBJ 식으로 그리며(장치의 실제 계산은 미확인), 샘플레이트는 **44100 Hz**입니다 (앱이 필터 곡선을 그릴 때 쓰는 값, `AutoEqHelper.createBiquadCoeffs`).

### 범위 (앱의 `CustomizeEffectsActivity` 기본값. 이 장비들에는 따로 정한 범위가 없음)

| 항목 | 값 | 앱 안내 문구 |
| --- | --- | --- |
| 주파수 | 30 ~ 20000 Hz, 정수 (2배 모델은 저장 단위 2 Hz) | "The frequency setting range is 30-20000Hz" |
| 게인 | −12 ~ +12 dB, 0.1 dB | "Gain setting range: -12 to 12 dB. Only one decimal place is allowed." |
| Q | 0.1 ~ 10.0, 0.1 | "Q setting range: 0.1 to 10.0 … Only one decimal place is allowed." |
| 전체 게인 | 없음 | "The current device does not support Preamp adjustment" |

## 마이크 게인 (레지스터 `0x65`, 앱의 "digital ADC")

| 항목 | 값 |
| --- | --- |
| 읽기 | `65 00 00 00 52 00 00 00 00 00` (`CMD_GET_DIGITAL_ADC`). 앱은 마이크 게인 화면을 열 때 보냄 |
| 응답 해석 (`decodeDigitalAdc`) | 응답이 리포트 ID 포함 11바이트 이상이고 `byte0` = `65`, `byte4` = `52`일 때 `d0`(`byte6`)을 읽어 `0x80`보다 크면 `(d0 − 256) ÷ 2`, 아니면 `d0 ÷ 2` (정수 나눗셈, 0 쪽으로 버림). `0x80`은 +64로 읽음 |
| 쓰기 (`saveADCCommand`) | `65 00 00 00 57 00 <게인 × 2, int8> 00 00 00` (−12 dB → `E8`, +12 dB → `18`, −60 dB → `88`) |
| 쓰기 순서 (`saveDigitalAdc`) | 위 쓰기, 응답, 400 ms, 커밋 `00 00 00 00 53 …`, 응답 |
| 범위 | −60 ~ +12 dB, 1 dB (마이크 게인 화면의 TTGK가 아닌 장비 범위, `MicrophoneGainSetActivity`) |
| 화면이 있는 모델 | 앱의 `NO_MICROPHONE`(DSP S, EA FORCE, FOLA, FISSION Rational, FISSION DSP, ORIGIN AT, DSP M)에 없는 DSP 장비: **ONE DSP, ZERO DSP, TANYA DSP, ZERO ULTIMA, BUNNY**. 표는 `DeviceInfoHelper.NO_MICROPHONE`, 화면 진입 버튼의 표시는 `WireRodFragment.judgeMicrophoneGainSet` |

- 실기기 기록이 없어 응답 배치는 앱 코드의 해석만 근거입니다 (미확인).
- dacctl은 `mic_gain`(정수 dB)으로, 처음 읽기 전에는 쓰지 않고, 슬라이더를 놓을 때만 쓰기와 커밋을 보냅니다 (`controls.ts`의 `COMMIT_ON_RELEASE`). 범위 밖의 값은 범위 끝으로 보여 줍니다.

## 커밋 (`00 00 00 00 53 00 00 00 00 00`)

- 앱은 EQ를 적용할 때(밴드 쓰기 10개 뒤)와 마이크 게인을 쓸 때마다 이것을 보냅니다 (`CommandProcessingCenter.saveReg`). 이름은 `CMD_SAVE_REG`이고, 보낸 뒤 "Successfully saved"를 보여 줍니다.
- **앞서 쓴 레지스터 값을 장치의 플래시에 저장하는 것으로 추정합니다.** 근거는 앱의 이름(`SAVE_REG`)과 "저장됨" 표시뿐이고, 커밋 없이 레지스터 쓰기만 했을 때
  소리가 바로 바뀌는지, 전원을 끄면 되돌아가는지는 미확인입니다. dacctl은 플래시 쓰기로 보고 EQ는 "장치에 적용"을 누를 때만, 마이크 게인은 슬라이더를 놓을 때만 보냅니다.
- 앱은 커밋을 보낸 뒤 자기 USB 연결을 닫습니다 (`disconnect()`: 장치 명령이 아니라 Android 연결 해제). dacctl은 따라 하지 않고 연결을 유지합니다.
  devicePEQ는 TANCHJIM 장비에서 커밋 뒤에도 연결을 유지했고 커밋 응답을 받았습니다 (Kiwi Ears 장비에는 연결을 끊는 설정을 둠).

## 연결 절차 (공식 앱)

장치 화면(`WireRodFragment`)이 열리면 400 ms 뒤 EQ를 읽습니다 (`getDSPEQData`). 프레임마다 응답을 읽고(최대 5초) 400 ms 기다립니다:

```
27 00 00 00 52 00 00 00 00 00     밴드 0 Q·종류
29 …  2B …  2D …  2F …            밴드 1..4 Q·종류
26 00 00 00 52 00 00 00 00 00     밴드 0 게인·주파수
28 …  2A …  2C …  2E …            밴드 1..4 게인·주파수
```

- 마이크 게인 `65 … 52 …`는 마이크 게인 화면을 열 때 읽습니다.
- **버전은 읽지 않습니다.** 앱은 이 장비들에 버전 조회를 보내지 않고 펌웨어 업데이트 화면도 열지 않습니다 (TTGK만 `getVersion`). dacctl도 펌웨어 버전을 보여 주지 않습니다.
- 응답이 없을 때 값을 지어내는 처리(TTGK의 `starGate2TimeoutHandling`)는 이 장비들에는 없습니다.

## 쓰기 순서 (공식 앱)

모든 프레임은 응답을 읽은 뒤 400 ms(`UNIFIED_DELAY_TIME`)를 기다립니다.

**EQ 적용** (EQ 편집기의 Apply, 공식·커뮤니티·게임 EQ, FOLA의 가상 채널. 앱의 `getTypeCQGain` → `setSoundEffects`): 레지스터 순서로 10개, 그다음 커밋.

```
26 00 00 00 57 00 <게인> <주파수>      밴드 0
27 00 00 00 57 00 <Q> <종류> 00        밴드 0
28 …  29 …  2A …  2B …  2C …  2D …  2E …  2F …
00 00 00 00 53 00 00 00 00 00          커밋
```

**마이크 게인** (화면에서 슬라이더를 놓거나 −/+를 누를 때): `65 00 00 00 57 00 <dB × 2> 00 00 00`, 커밋.

## 타이밍과 견고성

- 앱은 모든 프레임 뒤에 응답(최대 5초)과 400 ms를 기다립니다. EQ 적용은 프레임 11개라 약 4.4초 걸립니다.
- devicePEQ는 실기기 세 대의 레지스터를 간격 없이(응답을 받자마자) 읽었고, 쓰기는 응답을 기다리지 않고 연달아 보냈습니다. 모두 응답을 받았습니다 (기록).

## dacctl 구현

코어: `crates/dacctl-core/src/devices/tanchjim/ktmicro.rs` (드라이버 `KtMicroDriver`, 모델별 `Profile`), 모델 `dsp_earphones.rs`.

| 항목 | 값 |
| --- | --- |
| 프레임 | 공식 앱과 같은 10바이트 (`Packet::HidOutput`, 리포트 `0x4B`) |
| 응답 판별 | 읽기: 리포트 `0x4B`, `byte0` = 레지스터, `byte4` = `52`. 쓰기: `byte4` = `57`. 커밋: `byte4` = `53` |
| 응답 대기 | 읽기·쓰기 1000 ms, 1회 재전송 (같은 레지스터를 다시 읽거나 같은 값을 다시 씀). 커밋 5000 ms(앱과 같음), **재전송 없음** |
| 조회 뒤 간격 | 20 ms (**앱과 다름**: 앱은 400 ms. dacctl은 조회마다 응답을 기다리고, devicePEQ가 간격 없이 실기기를 읽음) |
| 쓰기·커밋 뒤 간격 | 400 ms (앱과 같음) |
| 초기 조회 | 앱의 EQ 읽기 순서 10개, 그다음 마이크 게인(있는 모델만). 앱은 마이크 게인을 그 화면에서 읽음 |
| EQ 값 | 읽을 때 앱처럼 게인 ÷ 10, Q는 0.1 단위로 반올림, 2배 모델은 주파수 × 2. 쓸 때 앱 편집기 단위로 반올림한 뒤 앱과 같은 바이트, 2배 모델은 주파수 ÷ 2(정수 나눗셈) |
| 범위 검사 | 프레임을 만들기 전에 게인 ±12 dB, 주파수 30 ~ 20000 Hz, Q 0.1 ~ 10, 종류 `0`–`4`, 마이크 −60 ~ +12 dB를 검사하고 벗어나면 거부 |
| 필터 종류 | 피킹, 로우·하이 셸프, 로우·하이패스 (앱과 같은 바이트). 장치가 모르는 종류를 보고하면 EQ를 보여 주지 않고 쓰지 않음 (경고) |
| 전체 게인 | 없음 (0 dB 고정, 웹앱은 칸을 숨김) |
| 읽기 전 쓰기 | 밴드 레지스터 10개를 모두 읽기 전에는 EQ를 쓰지 않음 (`EqNotReady`), `0x65`를 읽기 전에는 마이크 게인을 쓰지 않음 (`NotReady`) |
| 플래시 쓰기(커밋) | EQ는 "장치에 적용"을 누를 때만, 마이크 게인은 슬라이더를 놓을 때만 |
| 쓰기 응답 | 값으로 쓰지 않음 (쓰기 성공 확인에만). 상태는 쓴 값으로 바꿈 |
| 다른 리포트 | 리포트 ID `0x4B`가 아닌 것, 10바이트보다 짧은 것, `byte4`가 `52`가 아닌 것, 허용 맵 밖의 레지스터는 무시 |
| 펌웨어 버전 | 없음 (앱이 읽지 않음) |

## 식별

- **공식 앱은 USB product string만 봅니다** (`DeviceBaseInfo.findByOriginName`, 정확히 같은 문자열. 단 "DSP S"가 들어 있으면 "TANCHJIM-DSP S"를 포함하는 문자열을 DSP S로 봄).
  VID/PID는 보지 않습니다. 모델별 product string은 [모델 문서](dsp-earphones.md#모델)에 있습니다.
- 실기기에서 본 PID (devicePEQ 기록): ONE DSP `31B2:0111`, BUNNY DSP `31B2:1112`, FISSION DSP `31B2:1119`. 나머지는 모릅니다.
- **PID는 TANCHJIM 것이 아닐 수 있습니다.** `0x31B2`는 칩 제조사 KT Micro의 VID이고, devicePEQ에 따르면 Kiwi Ears Allegro 계열도 `31B2:0111`을 씁니다.
  그래서 dacctl은 어떤 모델에도 PID를 주지 않고(`hid_ids` 없음), 위 PID 세 개의 장치 선택 창 필터(`ktmicro::NAME_FILTERS`) 아래에서 product string으로만 찾습니다.
- **PID를 모르는 모델은 장치 선택 창에 나오지 않을 수 있습니다.** VID 전체 필터(`31B2`)를 두면 PID를 모르는 모델도 고를 수 있지만,
  그 필터는 FiiO 공식 앱의 펌웨어 복구 장치 `31B2:FFF8`([FiiO HID](../fiio/hid.md#안전-수칙), 코어의 `fiio::NEVER_OPEN`)도 덮어 "복구 장치는 장치 선택 창에 내놓지 않는다"는 규칙에 어긋납니다.
  WebHID의 `exclusionFilters`로 그 장치를 빼는 방법이 있지만 레지스트리와 웹앱을 바꿔야 해서 아직 하지 않았습니다 ([미해결](#미해결-항목)).

## 안전 수칙

- [허용 레지스터 맵](#허용-레지스터-맵) 밖의 레지스터는 읽지도 쓰지도 않습니다. 레지스터 번호를 받는 범용 명령이나 "고급·디버그" 기능을 만들지 않습니다.
- devicePEQ가 쓰는 `0x24`(슬롯·EQ 켬/끔), `0x66`(프리게인), OP `43`(clear)은 공식 앱이 보내지 않으므로 보내지 않습니다.
- 모든 쓰기는 먼저 읽은 뒤에만, 범위를 검사한 값으로만 보냅니다. 커밋(플래시 저장으로 추정)은 사용자가 명시적으로 적용할 때만 보냅니다.
- 펌웨어 업데이트: 앱은 이 장비들에 펌웨어 업데이트 화면을 보여 주지 않습니다 (TTGK 장비만). 공식 다운로드 센터의 DSP S 펌웨어와 업데이트 도구는 dacctl의 범위 밖입니다.
- 장치가 모르는 필터 종류를 보고하면 EQ를 쓰지 않습니다 (덮어쓰지 않음).

## 미해결 항목

- **dacctl로 실기기를 확인한 적이 없습니다.** 11개 모델 모두 L2(Unverified)입니다.
- **주파수 2배:** 공식 앱은 ONE DSP·ZERO DSP·TANYA DSP의 주파수를 절반으로 저장하지만 devicePEQ는 ONE DSP에 `compensate2X: false`를 둡니다.
  ONE DSP 실기기 기록의 저장값 30, 200, 800, 1700, 4500은 앱으로 60 ~ 9000 Hz, devicePEQ로 30 ~ 4500 Hz입니다. 공식 앱과 dacctl로 같은 장치를 읽어 비교하고, 청감으로 확인해야 합니다.
  devicePEQ는 기본값을 `compensate2X: true`(오래된 KT Micro 장비는 100 Hz를 쓰면 200 Hz가 됨)로 둡니다.
- **커밋의 뜻:** 플래시 저장인지, 커밋 없이도 값이 적용·유지되는지. 앱이 커밋 뒤 USB 연결을 닫는 이유 (장치가 재열거하는지).
- 쓰기·커밋 응답의 `byte6` `03`, 읽기 응답의 `d3`, 마이크 레지스터의 `d1..d3`의 뜻.
- 마이크 게인 응답의 실제 배치 (실기기 기록 없음). 앱 코드는 `d0`만 읽음.
- 장치가 Q를 0.001 단위로 계산에 쓰는지 (앱은 0.1 단위로만 씀). 로우·하이패스에서 Q와 게인을 어떻게 쓰는지. 장치의 실제 필터 계산과 샘플레이트.
- `0x24`(devicePEQ의 슬롯, `02`가 EQ 끔으로 추정): 공식 앱은 이 레지스터를 다루지 않습니다. EQ가 꺼진 장치에서 밴드 쓰기가 들리는지 모릅니다.
- PID를 모르는 모델(ZERO DSP, TANYA DSP, ZERO ULTIMA, FISSION Rational, EA FORCE, FOLA, ORIGIN AT, DSP S)의 VID/PID, 그리고 장치 선택 창 필터 ([식별](#식별)).
- DSP S의 product string이 정확히 "TANCHJIM-DSP S"인지 (앱은 이 문자열을 포함하는 것을 모두 받음. dacctl은 전체가 같은 것만).
- FOLA의 "가상 채널"(5.1·7.1 가상 서라운드, 큰·보통·작은 공간 6가지)은 앱에 내장된 EQ 값을 위 EQ 적용 순서로 쓰는 것입니다. dacctl은 아직 프리셋으로 넣지 않았습니다.
- **devicePEQ와 다른 점** (공식 앱을 따름): devicePEQ는 `0x24`를 읽고(EQ가 꺼져 있으면 `0x24`에 슬롯을 써서 켬) `0x66`을 읽고 쓰며, 밴드를 레지스터 순서(`26`, `27`, …)로 읽고,
  쓰기 응답을 기다리지 않고, 일부 장비에 OP `43`(clear)을 보냅니다. 필터 종류는 PK `0`, LS `3`, HS `4`만 다룹니다.
