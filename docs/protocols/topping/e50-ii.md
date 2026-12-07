# TOPPING E50 II

데스크톱 DAC (AK4497S, XMOS XU316, 출력 RCA·TRS). 공통 16바이트 프레임과 여러 프레임 값의 규칙은 [TOPPING HID](hid.md)를 따릅니다.
이 문서는 E50 II 고유의 식별, 세션, 명령, 설정, PEQ만 다룹니다.

> 동작을 사실관계(바이트 표, 순서, 규칙)로 기술합니다. 제조사 코드는 옮겨 적지 않습니다.
> 별도 표시가 없으면 모든 사실은 **공식 웹앱 코드 정적 분석 기준이며 실기기 미확인**입니다. 근거는 `청크:줄`로 적습니다 ([출처](#출처와-검증-상태)).

## 요약

| 항목 | 값 |
| --- | --- |
| 전송 | USB HID, 리포트 ID 없음(`0`), 입력·출력 각 16바이트. 출력은 앞 `00`을 뺀 "밀린 프레임" ([전송 계층](#전송-계층)) |
| 식별 정보 | VID `0x152A` / PID `0x8750` (DX1 II, DX5 II, DX9 Discrete, D900 등과 같음). **모델은 product string으로만 구분** ([식별](#식별)) |
| 공식 앱 | TOPPING Home WEB, 장치 프로필 `e50ii`(`1h15:961–1018`), E50 II 컨트롤러(모듈 57915, `2zmg:539–1199`), 홈 화면 `o9`(`2xrl:25599–25819`) |
| 연결 | 프로필 순서(`0x1101`=1 → `0x1120`=1 → `0x1204` 읽기)를 **응답을 기다리지 않고** 보냄. 이어서 컨트롤러의 동기화: `0x710C` 읽기(49프레임) + 장치가 보내는 `0x7134`·`0x7135`. **셋 다 와야 제어 시작** ([연결 절차](#연결-절차)) |
| 하트비트 | `0x7136`=1 매 1초, 연결 직후부터 펌웨어와 상관없이 |
| 연결 끊기 | `0x1111`=1 (공식 프로필의 끊기 명령). **dacctl도 보냄** (사용자 결정 2026-12-08, [끊기](#끊기)) |
| 설정 쓰기 | 설정마다 명령 하나, 값 하나. 공식 컨트롤러는 장치가 같은 명령·값을 되돌려 보내기를 5초 기다리고, 오지 않으면 오류 없이 설정을 다시 읽음 (UAC 전환과 PEQ 선택은 기다리지 않음). dacctl도 같음 |
| 기능 | 공식 홈 화면의 모든 설정과 동작: 전원, 볼륨, 음소거, 샘플레이트, 입력, UAC 모드, 블루투스 모드·aptX Adaptive·연결 상태·페어링 지우기, ADAT 모드·채널, 출력 포트, Decode Mode, 출력 레벨, 밸런스, 극성, PCM·DSD 필터, PEQ 구성, 화면, 자동 대기, 리모컨·SEL 키 기능, 전환 범위, 씬, SEL 누름 ([화면과 설정](#화면과-설정)). 빠진 것: 공장 초기화, 펌웨어 업데이트, 클라우드 PEQ 미리 듣기 |
| PEQ | 장치 설정 3개(EQ1–EQ3, 이름은 장치에 저장, 지우기 없음), 10밴드 (장치 형식은 11밴드), L/R 따로 가능, 필터 5종, 게인 ±12 dB, Q 0.1–20, 프리앰프 ±12 dB |
| 최소 펌웨어 | 공식 웹앱은 MCU 버전 V1.52(`0x0152`) 미만이면 제어를 막음 (`2zmg:1719`). 다운로드 페이지는 V1.56 이상을 요구 |
| 단계 | **L2 구현 (Unverified)**. 공식 웹앱 기준, 실기기 없음, `verified: false`. 시뮬레이터 `?demo=topping.e50-ii` ([dacctl 구현](#dacctl-구현)) |

## 출처와 검증 상태

| 출처 | 내용 | 신뢰도 |
| --- | --- | --- |
| TOPPING Home WEB 공식 웹앱 (https://home.toppingaudio.com, 빌드 `azkria2TtBhpB5E-6bgIZ`, 2026-12-07~08 정적 분석) | 식별, 세션, 명령, 설정 블록, 값 표, 화면 순서와 이름, 잠금, 쓰기 순서와 기다림, PEQ 읽기·쓰기·이름·만들기 | 높음 (공식 구현, 실행하지 않음) |
| TOPPING 다운로드 페이지 (2026-08-06 표기) | 공식 웹앱 지원 모델, E50 II 펌웨어 V1.56 이상. TOPPING Home 모바일 앱도 E50 II 지원 | 제조사 자료 |
| E50 II 제품 페이지 https://www.toppingaudio.com/product-item/e50-ii (2026-12-07 확인) | 10밴드 PEQ, L/R 따로 설정, "PEQ는 PCM 192 kHz/32bit까지", 출력 레벨 Low 2.6 Vrms(SE)/5.3 Vrms(BAL), High 5.6 Vrms/11.3 Vrms, 입력 USB-C·광(S/PDIF·ADAT 자동 감지)·동축·블루투스(QCC5125, LDAC 등), IR 리모컨, SEL 터치 키, 화면 밝기 3단계. 제품 사진 | 제조사 자료 |
| 제품 사진 `apps/web/src/assets/devices/topping/e50-ii.webp` | 위 제품 페이지의 "Built-in Preamp Function" 이미지 https://upload.toppingaudio.com/contents/2025/f7/ca/DnOAtlOISudwPPt6X9y9qJ87LA3hJN6rrggQEh4j.jpg 에서 본체만 잘라 배경을 투명하게 하고 정사각형 320px WebP로 만듦 (2026-12-07). 제품 페이지에 배경 없는 단독 사진이 없어서 고름 | 제조사 자료 |
| 실기기 테스트 | 없음 | — |

**근거 표기.** `<별칭>:<줄>`은 메인 세션이 받은 청크를 prettier로 정리한 사본(`topping-base/pretty`, 저장소 밖)의 줄 번호입니다. 사본은 원본 청크와 공백만 다릅니다. 모듈 번호는 번들 안의 번호입니다.

| 별칭 | 청크 | 이 문서에서 쓴 모듈 |
| --- | --- | --- |
| `1h15` | `1h15zbw-4eofh.js` | 99532 (장치 프로필, `e50ii` 961–1018), 59170 (프레임), 41306 (E50 II 명령 상수 1815–1868), 50212·49650 (공통 명령·프로토콜 종류), 24729 (PEQ 설정 형식·프리앰프 표), 99006 (미리 듣기 상태 1870–1975) |
| `1-w_` | `1-w_-6xack09z.js` | 88176 (WebHID 전송: 하트비트 760–861, 연결 `eP` 1016–1050, 끊기 `eH` 1052–1076, 송신 `eL` 1078–1105) |
| `1r5p` | `1r5pygj8nlcq_.js` | 재연결 감시 (985–1104) |
| `2zmg` | `2zmgxe1nan3sd.js` | 66778 (E50 store, 1–533), 57915 (E50 컨트롤러, 539–1199), 72775 (설정 블록 해석 `w` 1338–1438, 단일 프레임 해석 `M` 1440–1589, 볼륨 1281–1293, −/+ 단계 `r` 1610), 4039 (설정 블록 수집 1613–1673), 35691 (펌웨어 기준 1719) |
| `2xrl` | `2xrl8warxlfch.js` | 33235 (홈 화면: 제품 패널 `o0` 24348–24499, 볼륨 패널 `o5` 24551–24791, 밸런스 `o2` 24793–24870, 설정 탭 `o3` 24872–25379, 씬·기기 정보 `o4` 25385–25455, 전환 항목 창 `o6` 25456–25597, 홈 `o9` 25599–25819) |
| `06qg` | `06qgdiyomrj0c.js` | 상단 바 (E50 II `tP` 3428–3622) |
| `19s2` | `19s24k7smz1vh.js` | 70356 (PEQ 구성 선택 5–39) |
| `3er7` | `3er7i7q7qs1tw.js` | 79381 (장치 store: PEQ 잠금 `nD` 4943–4948, 설정 번호 `iR`·`ik` 5408–5419, 업로드 6826–6882, 이름 `tz` 6727–6750, 실시간 쓰기 9228–9276, 만들기 9424–9520, 지우기 9554–9582, 이름 바꾸기 9657–9700, 끊기 9751–9836, PEQ 켬 10812–10960, 좌우 모드 11010–11047, 구성 고르기 11328–11458, 미리 듣기 11810–12190, 저장 12257–12381), 이름 정리 `nt`·`nn` 3904–3933, 같은 이름 피하기 `eE` 4674–4689 |
| 번역 | `3ouun5bgtybqb.js` | 화면 문구 영어(모듈 9229)·한국어(모듈 4780). 메인 세션이 다시 뽑은 카탈로그 기준 |
| 편집기 | `1wiyw18q651v2.js` | `/peq`·`/device/peq` PEQ 편집 화면 (prettier 사본 `editor.js`) |

## 식별

- **USB:** VID `0x152A`(5418), PID `0x8750`(34640). 공식 웹앱의 PID 표는 `pidE50II`, `pidDX9D`, `pidDX1II`를 모두 `0x8750`으로 둡니다. E2x2(`0x8752`), E4x4(`0x8754`)만 PID가 다릅니다.
- **장치 선택 창:** 공식 웹앱은 VID `0x152A` 하나로 필터를 걸고, 고른 장치 중 usage page `0x01` 컬렉션에 16바이트(128비트) 입력·출력 리포트가 함께 있는 것만 씁니다. usage page `0x0C`(Consumer) 컬렉션은 건너뜁니다.
- **모델 판별 (product string, `HIDDevice.productName`):** 공식 웹앱은 곳에 따라 조금씩 다른 정규화를 씁니다.

  | 쓰는 곳 | 정규화 | E50 II 조건 |
  | --- | --- | --- |
  | 장치 프로필 선택 (`e50ii` 프로필, `1h15:964`) | NFKC → 대문자 → `Ⅱ`/`ⅱ`를 `II`로 → 공백·`-`·`_` 제거 | 결과가 `E50II`와 같거나 `E50II`로 끝남 |
  | 모델 코드 (화면, 지원 목록) | NFKC → 대문자 → `Ⅱ`→`II` → 영숫자 외 모두 제거 | `DX1II`/`DX12`가 아니고 `E50II`를 포함 |
  | 연결 흐름의 모델 분기 | 대문자 → `Ⅱ`→`II` → 공백·`-`·`_` 제거 | DX1·DX5·D900·DX9D가 아니고 `E50II` 또는 `E502`를 포함 |

  프로필은 `E502`를 받지 않으므로(그런 이름은 `legacy-8750` 프로필로 감) 실제 product string은 정규화 뒤 `E50II`로 끝나는 것으로 봅니다 (추정).
  정확한 product string(예: `E50 II`, `TOPPING E50 II`, `E50Ⅱ`)은 **미확인**입니다.
- **dacctl:** `product_names: ["E50II$"]` (프로필 규칙: 같거나 그것으로 끝남, [TOPPING HID](hid.md#모델-식별)). `E502`는 넣지 않았습니다.
  연결 흐름의 모델 분기만 `E502`를 받고 프로필은 받지 않아서, 그런 이름의 장치는 공식 앱에서도 E50 II 세션(하트비트 `0x7136` 등)을 받지 못하기 때문입니다.
  `E50 II Pro`처럼 뒤에 다른 말이 붙은 이름도 받지 않습니다.
- 프로필 검사 순서: UC5 → D10 III → **E50 II** → DX5 II → D900 → DX9 Discrete → `legacy-8750` → 표준.
- **USB 시리얼:** `HIDDevice.serialNumber`가 비어 있으면 공식 웹앱은 장치 식별(계정 연동, 기억한 장치 찾기)용으로 `0x7132`를 읽습니다 (`1h15:250–330`). 장치 상태와는 무관하고 dacctl은 보내지 않습니다.

## 전송 계층

- **출력:** `sendReport(0, 16바이트)`. 공식 웹앱의 공통 프레임(16바이트, `00 22 33 …`, [TOPPING HID](hid.md))에서 E50 II 프로필은 **앞의 `00`을 빼고 끝에 `00`을 붙여** 보냅니다 (`shifted-frame`).

  | 바이트 | 0 | 1 | 2 | 3 | 4 | 5–6 | 7–10 | 11–12 | 13 | 14 | 15 |
  | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
  | 값 | `22` | `33` | 종류 | 전체 프레임 수 | 프레임 번호 | 명령 (BE16) | 값 (BE32) | CRC (`00 00`) | `66` | `77` | `00` |

- **입력:** 공식 웹앱은 입력 리포트를 두 형태 모두 받습니다. 첫 두 바이트가 `22 33`이면 위 표 배치(꼬리 `66 77`은 13–14), 둘째·셋째 바이트가 `22 33`이면 앞에 한 바이트가 더 있는 배치(꼬리는 14–15)로 읽습니다. E50 II가 실제로 어느 쪽을 보내는지는 **미확인**입니다.
  공식 웹앱은 응답의 종류 바이트와 CRC를 보지 않고 명령, 프레임 수·번호, 값만 씁니다.
- **CRC:** E50 II의 모든 프레임에서 `00 00` (공식 웹앱은 DX1 II와 DX5 II 전원 켜기에만 CRC를 넣음).
- **종류 바이트:** 읽기 `0x10`, 쓰기 `0x20` (E50 II에 쓰는 것만. 정의 전체는 [TOPPING HID](hid.md)). 컨트롤러의 쓰기 프레임 생성 `2zmg:1592–1601`, 읽기 `2zmg:1299–1308`.
- **한 프레임짜리 요청의 프레임 수·번호는 `01 01`** (전체 1, 번호 1, `1-w_:1089–1090`의 기본값). 장치의 단일 프레임은 번호 0 또는 1 모두 받습니다 (`2zmg:1441`).
- **보내기:** 모든 송신은 한 줄로 차례대로 가고, 앞 `sendReport`가 끝나는 것만 기다립니다. 응답은 기다리지 않습니다 (`1-w_:1078–1105`). `sendReport`가 2.5초 안에 끝나지 않으면 장치가 끊긴 것으로 봅니다.

예 (공식 웹앱이 만드는 바이트, 실기기 미확인. dacctl 테스트 `e50_ii.rs`의 기대값):

| 내용 | 보내는 16바이트 |
| --- | --- |
| 연결 상태 `0x1101` = 1 | `22 33 20 01 01 11 01 00 00 00 01 00 00 66 77 00` |
| 설정 읽기 `0x710C` | `22 33 10 01 01 71 0C 00 00 00 00 00 00 66 77 00` |
| 미리 듣기 상태 읽기 `0x7133` | `22 33 10 01 01 71 33 00 00 00 00 00 00 66 77 00` |
| 하트비트 `0x7136` = 1 | `22 33 20 01 01 71 36 00 00 00 01 00 00 66 77 00` |
| 볼륨 −30 dB (`0x7102` = 60) | `22 33 20 01 01 71 02 00 00 00 3C 00 00 66 77 00` |
| 밸런스 L 1.5 dB (`0x7118` = −15) | `22 33 20 01 01 71 18 FF FF FF F1 00 00 66 77 00` |
| UAC 1.0 (`0x7109` = 1) | `22 33 20 01 01 71 09 00 00 00 01 00 00 66 77 00` |
| SEL 한 번 (`0x7126` = 1) | `22 33 20 01 01 71 26 00 00 00 01 00 00 66 77 00` |
| PEQ 끔 (`0x110E` = −1) | `22 33 20 01 01 11 0E FF FF FF FF 00 00 66 77 00` |
| 세션 끝 `0x1111` = 1 | `22 33 20 01 01 11 11 00 00 00 01 00 00 66 77 00` |

## 명령 목록

명령 번호는 16비트입니다. **`0x71xx` 번호의 뜻은 모델마다 다릅니다.** 예: `0x712E`는 E50 II에서 씬 C1 저장이지만 DX5 II·D900·DX9 Discrete 표에서는 펌웨어 업데이트입니다 (공식 웹앱의 모델별 상수 표).

### 세션·공통 (`0x11xx`, `0x12xx`)

| 명령 | 공식 이름 | E50 II에서의 쓰임 (공식 웹앱) | dacctl |
| --- | --- | --- | --- |
| `0x1101` | connectState | 연결 1단계, 값 1 (`1h15:966–972`) | 보냄 |
| `0x1120` | agreementConfig | 연결 2단계, 값 1 (`1h15:973–979`) | 보냄 |
| `0x1204` | mcuEqEnableState | 읽기 (연결 3단계, PEQ 켤 때). 값 bit0 = PEQ 켜짐 (`2zmg:1117–1121`) | 보냄 |
| `0x1206` | mcuEqCurrentConfig | 장치가 보내는 현재 PEQ 설정(0–2) (`2zmg:1122–1129`) | 받기만 |
| `0x110E` | switchMcuConfig | 쓰기: −1 = PEQ 끔, 0–2 = 그 설정을 켬. 장치도 같은 명령으로 알림 (`2zmg:1130–1133`) | 보냄 |
| `0x1106` | upload | 읽기(값 0): PEQ 설정 전체 | 보냄 |
| `0x110C`, `0x110D` | renameConfigIndex, renameConfigName | 이름 바꾸기 ([이름](#이름-바꾸기)) | **보냄** |
| `0x110B` | downloadSingleConfig | 새 설정 74프레임 ([만들기](#만들기)) | **보냄** (확인 뒤) |
| `0x1112` | eqUi | 설정별 L/R 모드 비트마스크 | 보내지 않음 ([L과 R](#l과-r-실시간-쓰기-지우기)) |
| `0x110A` | deleteConfig | E50 II에서는 공식 앱이 보내지 않음 (`3er7:9582`) | 보내지 않음 |
| `0x1111` | shutdownState | 사용자가 끊을 때 값 1 (`1h15:1010–1018`) | **보냄** ([끊기](#끊기)) |
| `0x9C01`–`0x9C04`, `0x9101`–`0x9B0A` | (PEQ 매개변수) | 프리앰프와 밴드별 매개변수 ([PEQ 쓰기](#peq-쓰기)) | Apply에서만 |
| `0x1119` | deviceE50Config | 장치가 보내면 공식 웹앱은 무시 | 무시 |

### E50 II 전용 (`0x71xx`, 공식 상수 표 `41306`, `1h15:1815–1868`)

"쓰기"는 공식 컨트롤러의 설정 함수 `eL`(`2zmg:861–961`), "동작"은 `eN`(`2zmg:969–1007`)입니다.

| 명령 | 공식 이름 | 방향과 값 | dacctl |
| --- | --- | --- | --- |
| `0x7101` | PowerOn | 1 켬, 0 대기 | 설정 `power` |
| `0x7102` | Volume | 0–149 ([볼륨](#볼륨)) | 설정 `volume` |
| `0x7103` | Mute | 0/1 | 설정 `mute` |
| `0x7104` | InputType | 0 USB, 1 광, 2 동축, 3 블루투스 | 설정 `input` |
| `0x7105` | OutputType | 0 RCA(SE), 1 TRS(BAL), 2 RCA+TRS | 설정 `output` |
| `0x7106` | AudioBluetooth | 공식 웹앱이 보내지 않음 | **금지** |
| `0x7107` | BluetoothAptx | aptX Adaptive 0/1 | 설정 `bluetooth_aptx` |
| `0x7108` | Remote | 리모컨 사용 0/1 | 설정 `remote_control` |
| `0x7109` | UacMode | 0 UAC 2.0, 1 UAC 1.0. **USB 재열거** | 설정 `uac_mode` (확인, 다시 연결) |
| `0x710A` | ScreenBrightness | 0–2 = L-1–L-3 (화면 값 1–3에서 1을 뺌) | 설정 `screen_brightness` |
| `0x710B` | FactoryReset | 1 전체(PEQ 포함), 0 PEQ 유지. **재시작** | **금지** |
| `0x710C` | GetSettings | 읽기 → 49프레임 ([설정 블록](#설정-블록-0x710c)) | 보냄 |
| `0x710D` | PcmFilter | 0–5 = F-1–F-6 | 설정 `digital_filter` |
| `0x710E` | LineMode | Decode Mode: 0 프리앰프(볼륨 조절), 1 DAC(0 dB 고정) | 설정 `line_out_mode` (DAC로 바꿀 때 확인) |
| `0x710F` | GetSampling | 샘플레이트 코드 0–16. 공식 앱은 복구 때만 읽음 | 받기만 (설정 블록 낱말 27도 씀) |
| `0x7110` | DisableController | 공식 웹앱이 보내지 않음 | **금지** |
| `0x7111`, `0x7112` | CallC1, CallC2 | 씬 불러오기, 값 1. USB 재열거 가능 | 동작 `scene_recall` |
| `0x7113` | BluetoothMode | 0 항상, 1 블루투스 입력일 때만, 2 끔 | 설정 `bluetooth_mode` |
| `0x7114` | ClearBluetoothPairing | 값 1. 페어링 기록 전부 삭제 | 동작 `bt_pairing_clear` (확인) |
| `0x7115` | AdatSampling | 0 AdA1(44.1/48 kHz), 1 AdA2(88.2/96), 2 AdA4(176.4/192) | 설정 `adat_rate` |
| `0x7116` | AdatChannel | 0–3 = 1+2, 3+4, 5+6, 7+8 (AdA2는 0–1, AdA4는 0만) | 설정 `adat_channel` |
| `0x7117` | DacVoltage | 출력 레벨 0 Low, 1 High | 설정 `gain` |
| `0x7118` | Balance | −95–95, 5 단위 (0.1 dB) | 설정 `balance` |
| `0x7119` | Polarity | 0 표준, 1 반전 | 설정 `polarity` |
| `0x711A` | DsdFilter | 0 F-1(37 kHz), 1 F-2(65 kHz) | 설정 `dsd_filter` |
| `0x711B` | DimScreenTimeout | 0(안 끔), 5, 10, 30, 60초 | 설정 `screen_timeout` |
| `0x711C` | ResidentDisplay | 0 볼륨(d-U), 1 샘플레이트(d-S) | 설정 `resident_display` |
| `0x711D` | AutoPowerTimeout | 0(안 함), 1, 5, 10분 | 설정 `auto_standby` |
| `0x711E` | RemoteLr | 리모컨 좌우: 0 입력/출력 전환, 1 이전/다음 곡 | 설정 `remote_lr_mode` |
| `0x711F` | RemoteMute | 리모컨 음소거: 0 음소거, 1 자동(USB·BT는 재생/일시정지) | 설정 `remote_mute_mode` |
| `0x7120`, `0x7121` | RemoteC1Action, RemoteC2Action | 동작 번호 0–16 ([키 동작 번호](#키-동작-번호)) | 설정 `remote_c1_action`, `remote_c2_action` |
| `0x7122`, `0x7123` | ExecuteRemoteC1/C2 | 공식 웹앱이 보내지 않음 | **금지** |
| `0x7124`, `0x7125` | KeyAction, KeyDoubleAction | SEL 한 번/두 번 누름 동작 0–16 | 설정 `key_action`, `key_double_action` |
| `0x7126`, `0x7127` | ExecuteKeyAction, ExecuteKeyDoubleAction | 값 1. SEL 누름 (공식 웹앱의 제품 그림 클릭) | 동작 `sel_press` |
| `0x7128`–`0x712D` | Input/Brightness/PcmFilter/DsdFilter/Peq/Output OptionMask | 키로 돌아가는 항목 비트마스크 ([전환 범위](#키로-돌아가는-항목-비트마스크)) | 설정 6개 (Mask) |
| `0x712E`, `0x712F` | SaveC1, SaveC2 | 씬 저장, 값 1 (플래시 쓰기) | 동작 `scene_save` (확인) |
| `0x7130` | SaveSystem | 공식 웹앱이 보내지 않음 | **금지** |
| `0x7131` | BluetoothState | 장치가 보냄: 블루투스 연결 0/1 | 받기만 (`bluetooth_connected`) |
| `0x7132` | UsbSerial | 읽기 → 여러 프레임 문자열 (장치 식별용) | 보내지 않음 |
| `0x7133` | PeqPreviewState | 3프레임 ([미리 듣기 상태](#미리-듣기-상태-0x7133)) | 읽기만 |
| `0x7134` | SystemStatus | 장치가 보냄: 0 보통, 1 장치 메뉴에서 설정 중 | 받기만 (동기화 조건, 잠금) |
| `0x7135` | ScreenState | 장치가 보냄: 0 화면 켜짐, 1 꺼짐 | 받기만 (동기화 조건) |
| `0x7136` | Heartbeat | 값 1, 매 1초 | 보냄 |

- **장치가 먼저 보내는 프레임:** 공식 컨트롤러는 위 단일 프레임 명령(그리고 `0x7131`, `0x7134`, `0x7135`, `0x710F`, `0x7133`, PEQ 셋)을 언제 와도 해석기 `M`(`2zmg:1440–1589`)으로 받아 화면에 반영합니다. 프레임 수 1, 번호 0 또는 1이어야 하고 범위 밖 값은 버립니다 (`2zmg:1071–1136`).
  **dacctl:** 같은 규칙으로 받습니다. 펌웨어가 V1.52 이상으로 확인되기 전에는 값을 기억만 하고 보여 주지 않습니다.

## 연결 절차

### 공식 웹앱

1. **전송 연결** (`1-w_:1016–1050`): 열려 있으면 닫기 → 80 ms → 열기 → 120 ms → 입력 리포트 수신 시작 → 프로필 순서(`1h15:966–987`):
   `0x1101` = 1 → 100 ms → `0x1120` = 1 → 100 ms → `0x1204` 읽기 → 250 ms. **보내기만 하고 응답을 기다리지 않습니다.**
2. **하트비트 자동 시작** (`1-w_:1049`, 760–861): 1000 ms 간격 (첫 `0x7136`은 1초 뒤).
3. **컨트롤러 활성화** (`activateE50iiController`, `2zmg:1064–1066`) → 세션 `syncing` → **동기화** `eC`(`2zmg:695–727`), 시도는 0 ms와 400 ms 뒤 두 번(`T`, `2zmg:539`). 시도마다 `ew`(`2zmg:629–642`):
   - `0x7134`·`0x7135` 대기를 15초로 등록합니다. 읽기 요청은 보내지 않고, **등록한 뒤 도착한 프레임만** 셉니다 (`eF`, `2zmg:729–743`).
   - `0x710C` 읽기 → 49프레임을 10초 안에 모읍니다 (`readTimeoutMs`, `2zmg:687–693`). 공식 해석기가 버리는 블록이면 그 시도는 곧바로 실패합니다 (`2zmg:1660–1669`).
   - MCU < `0x0152`이면 `blocked_low_version`으로 끝납니다 (`0x7134`/`0x7135`는 기다리지 않음, `2zmg:624–627`, 633–636).
   - 아니면 `0x7134`·`0x7135`가 둘 다 올 때까지 기다립니다 (등록 때부터 15초). 오면 `ready`.
   - 두 시도 모두 실패하면 `incomplete` (화면: "Failed to read device config" + "Retry", `2xrl:25877–25903`).
4. **ready 뒤** (`2zmg:704–716`, `3er7:8841–8846`): `0x7133` 읽기를 0, 500, 1500, 3500, 7000 ms에 보냅니다 (`L`, `2zmg:541`. 완전한 3프레임 응답이 오면 나머지는 취소). 350 ms 뒤 PEQ 설정이 없으면 `0x1106` 읽기 (10초 제한).
5. 장치가 연결 직후 몇 초 동안 상태를 쏟아내더라도(DX1 II 실기기처럼) 공식 앱은 막히지 않습니다: 프레임은 그때그때 해석되고, 블록이 10초, 상태 프레임이 15초 안에 오면 정상입니다.

### dacctl

공식 순서를 **응답을 기다리지 않고** 그대로 보냅니다 ([TOPPING HID](hid.md#응답과-짝짓기)의 `hid::Sequence`). 값은 어느 프레임이 가져오든 반영합니다.

| 순서 | 프레임 | 기다림 | 비고 |
| --- | --- | --- | --- |
| 1 | `0x1101` = 1 | 100 ms | `init_requests` |
| 2 | `0x1120` = 1 | 100 ms | 이하 `take_requests`로 하나씩 |
| 3 | `0x1204` 읽기 | 250 ms | |
| 4 | `0x710C` 읽기 | 0 | 이때부터 동기화 시도 1. `0x7134`·`0x7135`는 이 뒤에 온 것만 셈 |
| — | (블록 + `0x7134` + `0x7135`가 오면 ready) | | 블록이 공식 해석기를 통과하고 MCU ≥ `0x0152`일 때만 |
| 5 | `0x7133` 읽기 | 350 ms | ready 뒤 첫 요청과 함께 |
| 6 | `0x1106` 읽기 | 0 | 이번 연결에서 업로드 프레임이 아직 안 왔을 때만 |
| — | `0x7133` 읽기 | 0 | 응답이 없으면 ready 뒤 2, 3, 5, 8번째 하트비트에 (공식 0.5, 1.5, 3.5, 7초보다 늦지 않게) |

- **시계:** 코어에는 타이머가 없으므로 하트비트(1초)를 시계로 씁니다 (`take_requests` 호출 중 시퀀스나 쓰기가 보낸 요청 뒤가 아닌 것). 첫 하트비트는 요청 바로 뒤에 올 수도 있어서, 공식 기한(10초, 15초)은 하트비트 11번, 16번으로 셉니다 (공식보다 0–1초 늦음).
- **블록 10초·상태 15초:** 기한 안에 블록(공식 해석기 통과)과 두 상태 프레임이 다 오지 않으면 `0x710C`를 한 번 더 읽고(공식 400 ms 뒤 재시도. dacctl은 다음 하트비트와 함께), 또 실패하면 경고 "The E50 II did not send its settings and status as its official app expects…"를 띄우고 아무것도 쓰지 않습니다 (잠금 이유: 공식 문구 "Failed to read device config. Click refresh and try again."). 다시 읽기(Re-read)가 처음부터 다시 합니다.
  경고는 다음 입력 리포트와 함께 나갑니다 (코어는 입력이 있을 때만 알림을 돌려줌. 장치가 아무것도 보내지 않으면 잠금 이유만 바뀜).
- **ready 전에는 쓰지 않습니다:** 설정, EQ, 이름, 만들기, 동작 모두 잠금 이유 "Syncing device state..."(공식 `syncingDeviceState`)로 거절합니다. 블록을 읽기 전에는 `NotReady`.
- **연결 덤프 (가정):** E50 II도 `0x1101` 뒤 상태를 먼저 쏟아내고 읽기에는 그 뒤에 답한다면, 보낸 것은 모두 보내기만 하는 요청이라 "응답 없음"이 생기지 않습니다. 테스트 `reads_a_device_that_sends_its_state_first_with_nothing_unanswered`가 DX1 II식 덤프(276프레임, 4.4초, 지어낸 시나리오)로 확인합니다: 응답 없는 요청 0, `0x710C` 한 번, 덤프에 업로드가 있었으므로 `0x1106`은 다시 묻지 않음.
- 펌웨어 표시는 MCU 버전입니다 (`0x0156` → `1.56`, 공식 `F`는 `V1.56`, `2zmg:1719`). 공식 홈의 "Firmware version"은 `0x1202`를 읽는 공통 훅 값인데 E50 II 경로는 `0x1202`를 보내지 않습니다 (`2gqd:1458–1481`).

### 설정 블록 (`0x710C`)

- 응답은 명령 `0x710C`, 프레임 수 49(`0x31`)인 프레임 49개입니다. 번호 0으로 시작하면 0부터, 번호 1로 시작하면 1부터로 봅니다. 프레임은 번호 자리에 들어가므로 순서가 바뀌어도 되고, 첫 프레임이 다시 오면 처음부터 모읍니다 (`2zmg:1660–1669`). dacctl `BlockCollector`가 같습니다.
- 각 프레임의 값(BE32)을 **리틀 엔디언 32비트 낱말로 차례대로 이어 붙인 196바이트**가 설정 블록입니다. 숫자 칸은 부호 있는 32비트입니다.
- 공식 웹앱은 칸마다 아래 범위를 검사하고, 하나라도 벗어나면 블록 전체를 버립니다 (`2zmg:1338–1438`).

| 오프셋 | 낱말 | 칸 | 범위 | 뜻 |
| --- | --- | --- | --- | --- |
| 0 | 0 | powered | 0/1 | 전원 (0 대기) |
| 4–35 | 1–8 | 장치 이름 | 32바이트 | UTF-8, NUL로 끝남 (공식 화면에 쓰이지 않음) |
| 36 | 9 | volume | 0–149 | [볼륨](#볼륨) |
| 40 | 10 | muted | 0/1 | 음소거 |
| 44 | 11 | input | 0–3 | USB, 광, 동축, 블루투스 |
| 48 | 12 | output | 0–2 | RCA, TRS, RCA+TRS |
| 52 | 13 | eqEnabled | bit0, bit6, bit7만 | bit0 = PEQ 켜짐. bit6·bit7 뜻 미확인 |
| 56 | 14 | eqConfigIndex | 0–2 | 선택된 PEQ 설정 (PEQ가 꺼져도 남음) |
| 60 | 15 | bluetoothMode | 0–2 | 항상, 입력일 때만, 끔 |
| 64 | 16 | aptxAdaptive | 0/1 | |
| 68 | 17 | bluetoothConnected | 0/1 | |
| 72 | 18 | remoteEnabled | 0/1 | |
| 76 | 19 | uacMode | 0/1 | 0 UAC 2.0, 1 UAC 1.0 |
| 80 | 20 | screenBrightness | 0–2 | L-1–L-3 |
| 84 | 21 | adatRate | 0–2 | AdA1, AdA2, AdA4 |
| 88 | 22 | adatChannel | 0–3 | |
| 92 | 23 | pcmFilter | 0–5 | |
| 96 | 24 | dsdFilter | 0/1 | |
| 100 | 25 | decodeMode | 0/1 | 0 프리앰프, 1 DAC |
| 104 | 26 | autoPowerTimeout | 0, 1, 5, 10 | 분 |
| 108 | 27 | samplingCode | 0–16 | [샘플레이트 코드](#샘플레이트-코드) |
| 112 | 28 | peq | 0–3 | 0 PEQ 끔, n = 설정 n−1 |
| 116 | 29 | outputLevel | 0/1 | Low, High |
| 120 | 30 | xmosVersion | 부호 없음 | XMOS 펌웨어 버전 (공식 화면에 쓰이지 않음) |
| 124 | 31 | mcuVersion | 부호 없음 | 16진 자리로 표시: `0x0152` → V1.52 |
| 128 | 32 | bluetoothVersion | 부호 없음 | (공식 화면에 쓰이지 않음) |
| 132 | 33 | balance | −95–95, 5의 배수 | 0.1 dB |
| 136 | 34 | polarity | 0/1 | |
| 140 | 35 | dimScreenTimeout | 0, 5, 10, 30, 60 | 초 |
| 144 | 36 | residentDisplay | 0/1 | 볼륨, 샘플레이트 |
| 148 | 37 | remoteLrMode | 0/1 | |
| 152 | 38 | remoteMuteMode | 0/1 | |
| 156 | 39 | keyAction | 0–16 | SEL 한 번 |
| 160 | 40 | keyDoubleAction | 0–16 | SEL 두 번 |
| 164 | 41 | remoteC1Action | 0–16 | |
| 168 | 42 | remoteC2Action | 0–16 | |
| 172 | 43 | inputOptionMask | 1–15 | |
| 176 | 44 | brightnessOptionMask | 1–7 | |
| 180 | 45 | pcmFilterOptionMask | 1–63 | |
| 184 | 46 | dsdFilterOptionMask | 1–3 | |
| 188 | 47 | peqOptionMask | 1–15 | |
| 192 | 48 | outputOptionMask | 1–7 | |

- **PEQ 상태는 낱말 13·14에서 읽습니다.** 공식 컨트롤러는 블록을 반영할 때 `peq`(낱말 28)를 빼고, PEQ 켬/끔과 설정 번호를 `eqEnabled`(13) bit0과 `eqConfigIndex`(14)로 정합니다 (`eg`, `2zmg:622–628`; `ev` 666–684). 예전 문서의 "화면은 `peq`를 쓴다"는 틀렸습니다. dacctl도 13·14를 씁니다.

### 하트비트

- **명령:** `0x7136` = 1 (쓰기), **매 1000 ms**, 연결 직후 자동 시작 (`1h15:988–1009`, `startMode: auto`). 오류가 나도 끊지 않습니다. 프로필의 것이라 **펌웨어가 낮아 제어를 막을 때도** 보냅니다 (프로필 `isEnabled`는 이름만 봄).
- **복구 (공식):** 하트비트가 실패했거나 마지막 성공 뒤 4000 ms가 지났거나 숨긴 탭이 4초 뒤 다시 보이면 `recoverE50iiController`(`2zmg:1137–1197`): 쓰기 큐가 빌 때까지 기다림 → 설정 블록 다시 읽기(상태 프레임 대기 포함) → `0x710F` 읽기 → `0x7133` 읽기. 그동안 하트비트를 따로 1초마다 보내고 화면을 잠급니다.
- **dacctl:** `0x7136` = 1을 1000 ms마다 보냅니다 (`Driver::keepalive`, 러너가 초기 조회 뒤 시작). 복구는 구현하지 않았습니다 (미해결 항목).

### 끊기

- 사용자가 "연결 끊기"를 누를 때 공식 웹앱은 `0x1111` = 1(쓰기, `01 01`)을 보내고 최대 1.5초 기다린 뒤 장치를 닫습니다 (`1-w_:1052–1076`, `3er7:9751–9790`). 탭을 닫을 때와, 재연결 감시가 스스로 끊을 때(UAC·씬·초기화)는 보내지 않습니다 (`skipDeviceCommand`, `3er7:9826–9832`, `1r5p:1036–1041`).
- `0x1111`은 공식 상수 이름이 `shutdownState`지만 세션 끝 알림으로 봅니다 (추정). 장치가 이 명령으로 대기로 가는지는 **미확인**입니다.
- **dacctl (사용자 결정, 2026-12-08):** 공식 앱처럼 보냅니다. 웹 러너는 세션을 닫을 때 `Driver::close_requests`(E50 II: `0x1111` = 1)를 응답을 기다리지 않고 보내고, 모두 합쳐 500 ms가 지나면 포기하고 닫습니다 (오류 무시). 연결 끊기 버튼, 다른 장치로 바꿀 때, 장치가 사라졌을 때, 예상한 재연결로 장치가 빠졌을 때 모두 같은 닫기를 거치므로, 장치가 이미 없으면 보내기가 실패하고 그냥 닫힙니다.

## 잠금 (공식 화면의 비활성)

공식 홈 화면은 `fieldset` 하나로 막고(`2xrl:25678–25685`), 컨트롤러 `eE`(`2zmg:761–764`)와 PEQ store `nD`(`3er7:4943–4948`)가 요청을 거절합니다.
dacctl 웹앱은 대부분의 컨트롤이 같은 이유로 잠기면(동기화 중, 대기, 장치 메뉴 설정 중) 그 이유를 설정 위의 한 줄로, 몇 개만 잠기면(DAC 모드의 볼륨, High의 DSD 필터, 블루투스 끔의 aptX) 그 카드 안에 보여 줍니다 (공통 `sharedReason`). 이유는 모두 한국어가 있습니다.

| 조건 | 공식 | dacctl (`unavailable`, `set`, `action_unavailable`) |
| --- | --- | --- |
| 동기화 전 | 홈 대신 "Syncing device state..." | 모든 설정·동작 "Syncing device state..." |
| 동기화 실패 | "Failed to read device config…" + Retry | 모든 설정·동작 같은 문구 |
| MCU < V1.52 | "Device firmware update required" | 모든 설정·동작 "This firmware version does not support device controls…" |
| 장치 메뉴에서 설정 중 (`0x7134` = 1) | 화면 잠금, 오버레이 "Device settings in progress", 거절 문구 `runtimeE50iiSettingsLocked` | 모든 설정·동작·EQ "Exit the device system settings before making changes" |
| 대기 (`powered` = 0) | 화면 잠금, 오버레이의 "Power on" 버튼만 (`2xrl:25724–25737`) | 전원만 쓸 수 있음. 나머지 "Wake the device before changing settings" (`runtimeDx5iiStandbyLocked`) |
| DAC 모드 | 볼륨 잠금, 0.0 dB 표시, 음소거는 됨 (`2xrl:24572–24575`, `homeE50iiDacFixedNotice`) | `volume` 잠금(공식 문구), 값 0 |
| 출력 레벨 High | DSD 필터 비활성, F-1 표시 (`2xrl:25205–25213`, `2zmg:614`) | `dsd_filter` 잠금(공식 툴팁 문구), 값 0 |
| 블루투스 끔 | aptX Adaptive 스위치 비활성 (`2xrl:25058–25066`), 상태 "Off" | `bluetooth_aptx` 잠금, `bluetooth_connected` = 2 ("Off") |
| ADAT 모드 | 수신 채널 선택지: AdA4 → 1+2만, AdA2 → 1+2, 3+4 (`2xrl:25108–25135`) | `choice_unavailable` |

## 화면과 설정

dacctl의 묶음(`Driver::sections`)은 공식 홈 화면의 순서를 따릅니다: 제품 패널(SEL) → 볼륨 패널 → "입력 설정" 탭 → "출력 설정" 탭 → "디스플레이 설정" 탭 → "고급 설정" 탭 → "전환 항목" 창 → 씬. "입력 설정" 탭 안의 블루투스·광 입력 소묶음은 dacctl에서 따로 묶음이 됩니다. PEQ 구성은 dacctl의 EQ 패널에 있습니다. 기기 정보(모델, 펌웨어)는 dacctl 헤더에 있습니다.

| 묶음 (`key`) | 항목 | `SettingId` / `ActionId` | 명령, 블록 낱말 | 값 | 공식 화면 (en / ko) | 근거 |
| --- | --- | --- | --- | --- | --- | --- |
| SEL Touch Control (`sel_control`) | Press SEL | `sel_press` | `0x7126` / `0x7127` = 1 | 0 한 번, 1 두 번 | 제품 그림의 SEL 클릭 / 두 번 클릭 (`homeE50iiSelControl` "SEL touch control" / "SEL 터치 제어") | `2xrl:24464–24478`; `2zmg:410–418`, 986–1006 |
| Volume (`volume`) | Power | `power` | `0x7101`, 0 | 1 켬, 0 대기 | 전원 버튼 "Standby"/"Power on" | `2xrl:24643–24649`; `2zmg:864–865` |
| | Mute | `mute` | `0x7103`, 10 | 0/1 | "Mute"/"Unmute" | `2xrl:24650–24656`; `2zmg:866–867` |
| | Volume | `volume` | `0x7102`, 9 | 0.1 dB, −990–0, step 5 ([볼륨](#볼륨)) | − / 다이얼 / + | `2xrl:24659–24730`; `2zmg:1016–1036` |
| | Sample Rate | `sample_rate` (Status) | `0x710F`, 27 | Hz (코드 표) | 신호 표시 PCM/DSD | `2xrl:24731–24743`; `2zmg:1208–1259` |
| | Input | `input` | `0x7104`, 11 | 버튼 순서 USB(0), BT(3), OPT(1), COAX(2) | 입력 빠른 버튼 | `2xrl:24748–24758`; `2zmg:868–874` |
| Input Settings (`input_settings`) | USB Audio Mode | `uac_mode` | `0x7109`, 19 | 0 UAC 2.0, 1 UAC 1.0 | `homeE50iiUacMode` "USB audio mode" / "USB 오디오 모드" | `2xrl:25010–25022`; `2zmg:885–891` |
| Bluetooth (`bluetooth`) | Bluetooth Switch | `bluetooth_mode` | `0x7113`, 15 | 0 On, 1 On for Bluetooth input only, 2 Bluetooth off | "Bluetooth switch" / "Bluetooth 스위치" | `2xrl:25023–25057`; `2zmg:898–903` |
| | aptX Adaptive | `bluetooth_aptx` | `0x7107`, 16 | 0/1 | "aptX Adaptive" | `2xrl:25058–25066`; `2zmg:881–882` |
| | Bluetooth Status | `bluetooth_connected` (Status) | `0x7131`, 17 | 0 Disconnected, 1 Connected, 2 Off(블루투스 끔일 때 계산) | "Bluetooth status" / "Bluetooth 연결 상태" | `2xrl:25067–25072`; `2zmg:1582–1585` |
| | Bluetooth Pairing Records | `bt_pairing_clear` | `0x7114` = 1 | "Clear all" | "Bluetooth pairing records" / "Bluetooth 페어링 기록" | `2xrl:25073–25081`; `2zmg:980–985` |
| Optical Input (`optical_input`) | ADAT Sample-rate Mode | `adat_rate` | `0x7115`, 21 | 0 AdA1, 1 AdA2, 2 AdA4 | "ADAT sample-rate mode" / "ADAT 샘플레이트 모드" | `2xrl:25092–25107`; `2zmg:904–909` |
| | ADAT Receive Channel | `adat_channel` | `0x7116`, 22 | 0–3 = 1+2 … 7+8 | "ADAT receive channel" / "ADAT 수신 채널" | `2xrl:25108–25135`; `2zmg:910–911` |
| Output Settings (`output_settings`) | Output Port | `output` | `0x7105`, 12 | 0 RCA (SE), 1 TRS (BAL), 2 RCA + TRS | "Output port" / "출력 포트" | `2xrl:25138–25153`; `2zmg:875–880` |
| | Decode Mode | `line_out_mode` | `0x710E`, 25 | 0 Preamp Mode (Adjustable Volume), 1 DAC mode (fixed 0 dB) | `workMode` "Decode Mode" | `2xrl:25154–25166`; `2zmg:896–897` |
| | Output Level | `gain` | `0x7117`, 29 | 0 Low, 1 High | "Output Levels" / "출력 레벨" | `2xrl:25167–25179`; `2zmg:912–913` |
| | Channel Balance | `balance` | `0x7118`, 33 | −95–95, step 5 (0.1 dB; 음수 = L) | "Channel balance" / "좌우 밸런스" | `2xrl:24793–24870`; `2zmg:914–915` |
| | Polarity | `polarity` | `0x7119`, 34 | 0 Standard, 1 Inverted | "Polarity" / "극성" | `2xrl:25184–25196`; `2zmg:916–917` |
| | PCM Filter | `digital_filter` | `0x710D`, 23 | 0–5 = F-1–F-6 | "PCM Filter" | `2xrl:25197–25204`; `2zmg:894–895` |
| | DSD Filter | `dsd_filter` | `0x711A`, 24 | 0 F-1 37 kHz, 1 F-2 65 kHz | "DSD Filter" | `2xrl:25205–25213`; `2zmg:918–919` |
| (EQ 패널) | PEQ, PEQ Config | `eq_enabled`, `eq_preset` | `0x110E`, 13·14 | [PEQ 켬·끔과 고르기](#peq-켬끔과-설정-고르기) | "PEQ configuration": OFF / EQ1–EQ3 | `2xrl:25214–25221`; `19s2:5–39` |
| Display Settings (`display_settings`) | Screen Brightness | `screen_brightness` | `0x710A`, 20 | 0–2 (L-1–L-3) | "Brightness" / "밝기" | `2xrl:25242–25257`; `2zmg:892–893` |
| | Auto Screen-off Time | `screen_timeout` | `0x711B`, 35 | 5, 10, 30, 60초, 0 Never | "Auto screen-off" / "자동 화면 꺼짐 시간" | `2xrl:25258–25264` |
| | Resident Display | `resident_display` | `0x711C`, 36 | 0 Volume (d-U), 1 Sample rate (d-S) | "Resident display" / "상시 표시" | `2xrl:25265–25277` |
| Advanced Settings (`advanced_settings`) | Auto Standby | `auto_standby` | `0x711D`, 26 | 1, 5, 10분, 0 Never | "Auto standby" / "자동 대기" | `2xrl:25280–25286` |
| | Remote Control | `remote_control` | `0x7108`, 18 | 0/1 | "Remote control" / "리모컨" | `2xrl:25287–25293`; `2zmg:883–884` |
| | Remote Left/Right Buttons | `remote_lr_mode` | `0x711E`, 37 | 0 Switch input / output, 1 Previous / next track | "Remote left/right buttons" / "리모컨 좌우 버튼 기능" | `2xrl:25294–25307`; `2zmg:926–927` |
| | Remote Mute Button | `remote_mute_mode` | `0x711F`, 38 | 0 Mute, 1 Adaptive media / mute | "Remote mute button" / "리모컨 음소거 버튼" | `2xrl:25308–25332`; `2zmg:928–930` |
| | Remote C1, Remote C2 | `remote_c1_action`, `remote_c2_action` | `0x7120`/`0x7121`, 41/42 | [키 동작 번호](#키-동작-번호) | "Remote C1"/"Remote C2" | `2xrl:25333–25348`; `2zmg:931–934` |
| | SEL Single-click, SEL Double-click | `key_action`, `key_double_action` | `0x7124`/`0x7125`, 39/40 | [키 동작 번호](#키-동작-번호) | "SEL single-click"/"SEL double-click" | `2xrl:25349–25364`; `2zmg:935–938` |
| Cycle Range (`cycle_range`) | Input Cycle Range … PEQ Configuration Range | `input_options`, `brightness_options`, `pcm_filter_options`, `dsd_filter_options`, `output_options`, `peq_options` (Mask, 최소 1비트) | `0x7128`–`0x712D`, 43–48 | [비트마스크](#키로-돌아가는-항목-비트마스크) | "Cycle range" 창, "Keep at least one item in each cycle range" | `2xrl:25456–25597`; `2zmg:349–363`, 939–950 |
| Scenes (`scenes`) | Recall Scene C1/C2 | `scene_recall` | `0x7111`/`0x7112` = 1 | 0 C1, 1 C2 | "Recall scene" / "씬 불러오기" | `2xrl:25394–25414`; `2zmg:989–1003` |
| | Save Scene C1/C2 | `scene_save` | `0x712E`/`0x712F` = 1 | 0 C1, 1 C2 | "Save scene" / "씬 저장" + 확인 창 | `2xrl:25415–25427`, 25738–25762; `2zmg:1004` |

새 `SettingId`: `uac_mode`, `bluetooth_mode`, `bluetooth_aptx`, `bluetooth_connected`, `adat_rate`, `adat_channel`, `key_action`, `key_double_action`, `remote_c1_action`, `remote_c2_action`, `input_options`, `brightness_options`, `dsd_filter_options` (격차 보고서 3.2절의 이름). 새 `ActionId`: `sel_press`, `bt_pairing_clear`.
`power`, `line_out_mode`, `sample_rate`, `output_options`, `pcm_filter_options`, `peq_options`, `remote_lr_mode`, `remote_mute_mode`, 씬 동작은 DX1 II 작업에서 만든 것을 다시 씁니다.

### 쓰기

- **보통 설정** (공식 `eP`, `2zmg:765–780`): 쓰기 프레임 하나(`0x20`, `01 01`) → 같은 명령, 프레임 수 1, 번호 0 또는 1, 값이 같은 프레임을 **5초까지 기다림**. 오지 않으면 오류로 보지 않고 250 ms 뒤 설정 블록을 다시 읽으며, 그 읽기가 실패할 때만 700 ms, 다시 실패하면 1500 ms 뒤 또 읽습니다 (`ex`, `2zmg:842–850`).
  볼륨을 뺀 모든 컨트롤러 쓰기는 큐 하나로, 앞 쓰기의 기다림이 끝나야 다음이 나갑니다 (`2zmg:1037–1058`). 실기기 모드는 낙관적으로 화면을 바꾸지 않습니다 (볼륨, PEQ 구성 제외, `2zmg:142–148`).
  **dacctl (공식 앱을 따름, 2026-12-08 결정):** 같은 프레임을 보내고 되풀이를 5초 기다립니다 (프레임 번호와 프로토콜 종류는 비교하지 않음, `echoed`). 러너가 한 줄 큐라 직렬화도 같습니다.
  되풀이는 장치가 빠뜨릴 수 있는 응답(`ReplyMatch::Optional`)이라, 오지 않으면 러너는 Protocol log에 `no reply within 5000 ms` 한 줄(WARN)만 남기고 오류 알림 없이 넘어갑니다.
  드라이버는 그다음 `take_requests`에서 되풀이가 없었음을 보고 설정 블록을 다시 읽습니다(`reread`: `0x710C` 읽기, 블록의 첫 프레임을 10초 기다리고 두 번 더 시도, 공식 `ex`의 세 번).
  **그 읽기도 답이 없을 때만** 쓰기가 실패하고 알림이 뜹니다. 공식 앱은 250 ms 뒤에 읽기 시작하고 실패 사이에 700·1500 ms를 쉬는데, dacctl은 곧바로 읽고 시도 사이에 쉬지 않습니다.
  SEL 누름과 씬 저장·불러오기는 어차피 설정을 다시 읽으므로 한 번만 읽습니다 (공식 앱도 동시에 읽기를 하나로 합침, `requestSettings`). 쓴 값은 반영된 것으로 봅니다 (코어의 약속). 다시 읽은 블록이 실제 값을 알려 줍니다.
- **UAC 모드:** 되풀이를 기다리지 않고 보냅니다 (`ep`, `2zmg:885–891`).
- **PEQ 선택:** [PEQ 켬·끔과 설정 고르기](#peq-켬끔과-설정-고르기).

### 볼륨

- **값 ↔ dB** (`2zmg:1281–1293`): 0 → 0 dB, 1–100 → −값/2 dB (−0.5–−50 dB, 0.5 dB 단위), 101–149 → −(값−50) dB (−51–−99 dB, 1 dB 단위). −50.5 dB 칸은 없습니다.
- **dB → 값:** −99–0 dB로 자른 뒤 −50 dB 이상이면 `round(−2 × dB)`, 미만이면 `round(−dB + 50)`.
- **−/+ 한 단계** (`r`, `2zmg:1610`): −50 dB보다 크면 0.5 dB, 작으면 1 dB. 정확히 −50 dB에서 내리면 1 dB(→ −51), 올리면 0.5 dB(→ −49.5).
- **공식 쓰기** (`2zmg:782–812`, 1016–1036): 화면은 낙관적으로 바뀌고, 마지막 값 하나만 보냅니다. 앞 볼륨 쓰기가 끝난 뒤 100 ms가 지나야 다음을 보내고, 각 쓰기는 되풀이를 5초 기다립니다. 사용자가 바꾼 순간부터 1.3초, 그리고 쓰기가 끝날 때마다 다시 1.3초 동안 목표와 다른 장치 볼륨(보고, 설정 블록)을 버립니다.
- **dacctl:** `volume`은 0.1 dB 단위 Range(−990–0, step 5, `Unit::DB_TENTHS`), 보낼 때 공식 식으로 장치 값을 만듭니다 (−50.5 → −51 dB). `Driver::step`이 공식 −/+ 단계. 쓰기는 되풀이 5초 + 100 ms. 러너가 같은 키의 대기 쓰기를 마지막 값 하나로 합칩니다.
  쓴 뒤 하트비트 2번(1–2초) 동안 다른 볼륨 보고를 버리고, 쓴 값과 같은 보고는 받습니다. DAC 모드에서는 잠그고 0 dB로 보여 줍니다 (장치는 프리앰프 볼륨을 그대로 가짐). 웹앱은 10 dB 넘게 올리는 변경을 한 번 묻습니다 (공통 기능).

### 동작과 확인

| 동작 | 공식 순서 (`eN`, `2zmg:969–1007`) | dacctl 요청 | 확인 창 | 끊김 |
| --- | --- | --- | --- | --- |
| SEL 한 번/두 번 (`sel_press`) | 220 ms 기다려 두 번 클릭과 구분(`2xrl:24470–24477`) → `0x7126`/`0x7127` = 1, 되풀이 5초 → 배정된 동작이 "화면 끄기"(11)가 아니면 설정 블록 다시 읽기 | `0x712x` = 1 (되풀이 5초) → (화면 끄기가 아니면) `0x710C` 읽기, 보내기만 | 없음 (공식도 없음) | 배정된 동작이 씬이면 USB에서 빠질 수 있어 늘 감시: 5초 감시, 45초 다시 연결 (사용자 결정) |
| 블루투스 페어링 지우기 (`bt_pairing_clear`) | 확인 창(`2xrl:25763–25786`) → `0x7114` = 1, 되풀이 5초(`eI`) → 화면의 블루투스 연결 = 끊김 | `0x7114` = 1 (되풀이 5초), `bluetooth_connected` = 0 | **공식 문구** "Clear Bluetooth pairing records?" | 없음 |
| 씬 불러오기 (`scene_recall`) | 재연결 감시 `{reason: "scene-change", timeoutMs: 45000, disconnectWatchMs: 5000}` → `0x7111`/`0x7112` = 1, 되풀이 5초(실패해도 오류 아님) → 250/700/1500 ms 다시 읽기 일정 | `0x711x` = 1 (되풀이 5초, 뒤 250 ms) → `0x710C` 읽기, 보내기만 | 없음 (공식도 없음) | 5초 감시, 45초 다시 연결 (`1r5p:1085–1104`) |
| 씬 저장 (`scene_save`) | 확인 창(`2xrl:25738–25762`) → `0x712E`/`0x712F` = 1, 되풀이 5초 → 설정 블록 다시 읽기 | `0x712x` = 1 (되풀이 5초) → `0x710C` 읽기, 보내기만 | **공식 문구** "Save to {choice}" + 저장되지 않는 항목 | 없음 |
| UAC 전환 (`uac_mode`) | 확인 없이 `0x7109` = 값, 기다리지 않음 → 재연결 요청 `{reason: "uac-mode-change", timeoutMs: 45000}` → 곧바로 로컬로 끊고(`0x1111` 없음) 1.5초마다 다시 열기, 최대 45초 (`1r5p:1063–1072`, 993–1033) | `0x7109` = 값, 보내기만. `reconnect_after` → 5초 안에 빠지면 최대 45초 기다렸다가 다시 열고 처음부터 연결 | **dacctl 전용 확인** (사용자 결정) "Switch the USB audio mode?" | 예 |
| Decode Mode → DAC | 확인 없이 `0x710E` = 1 | 같음 (되풀이 5초) | **dacctl 전용 확인** "Switch to DAC mode (fixed 0 dB)?" (공식에 없음. 0 dB 고정 출력이라 안전 수칙으로 더함, 사용자 결정 2026-12-08: 유지) | 없음 |
| 출력 포트 (DAC 모드일 때 꺼져 있던 포트를 켜는 경우) | 확인 없이 `0x7105` = 값 | 같음 | **dacctl 전용 확인** "Turn on an output at 0 dB?" (공식에 없음. 같은 이유로 유지) | 없음 |

**dacctl 전용 확인 세 가지**(UAC 전환, DAC 모드, DAC 모드에서 출력 켜기)는 공식 앱에 없는 안전 추가입니다. 웹앱이 볼륨을 한 번에 10 dB 넘게 올릴 때 묻는 것과 같은 성격이고, 프레임과 순서는 바꾸지 않습니다.

- 씬에 들어가는 항목(공식 모의 구현 `2zmg:364–395`, 장치 동작은 미확인): 입력, UAC 모드, BT 모드, aptX, ADAT 모드·채널, 출력, Decode Mode, 출력 레벨, 볼륨, 밸런스, 극성, PCM·DSD 필터, PEQ 선택, 밝기, 화면 꺼짐, 상시 표시, 자동 대기. 씬에 UAC 모드가 있어서 불러오기가 재열거를 일으킬 수 있습니다.
- 공식 앱은 씬 작업 중 씬 버튼을 잠그고(`sceneActionPending`), 동작 중에는 공장 초기화 버튼을 잠급니다. dacctl의 러너는 한 번에 하나만 보냅니다.

### 샘플레이트 코드

`0x710F`와 설정 블록 낱말 27의 값 (`2zmg:1208–1259`): 0 없음, 1 44.1 kHz, 2 48, 3 88.2, 4 96, 5 176.4, 6 192, 7 352.8, 8 384, 9 705.6, 10 768 kHz (PCM), 11 2.8224 MHz, 12 5.6448, 13 11.2896, 14 22.5792, 15 45.1584, 16 49.152 MHz (DSD).
dacctl은 Hz로 보여 줍니다 (`Status::SampleRate`, 768 kHz 위는 DSD).

### 키 동작 번호

`0x7120`, `0x7121`, `0x7124`, `0x7125`의 값 (공식 목록 `V`, `2zmg:543`; 화면 이름 `2xrl:24932–24989`): 0 입력 전환, 1 밝기 전환, 2 필터 전환, 3 출력 포트 전환, 4 PEQ 구성 전환, 5 씬 C1, 6 씬 C2, 7 씬 전환, 8 상시 표시 전환, 9 극성 전환, 10 ADAT 수신 채널 전환, 11 화면 끄기, 12 음소거, 13 재생/일시정지, 14 이전 곡, 15 다음 곡(13–15는 USB·BT 입력에서만), 16 기능 없음.

### 키로 돌아가는 항목 비트마스크

| 명령 | 비트 (공식 창의 순서, `2xrl:25463–25531`; 입력 비트 `2zmg:16–21`) |
| --- | --- |
| `0x7128` 입력 | USB 1, BT 8, OPT 4, COAX 2 (화면 순서 USB, BT, OPT, COAX) |
| `0x7129` 밝기 | L-1 1, L-2 2, L-3 4 |
| `0x712A` PCM 필터 | F-n = bit n−1 (6비트) |
| `0x712B` DSD 필터 | F-1 1, F-2 2 |
| `0x712D` 출력 | SE 1, BAL 2, SE+BAL 4 |
| `0x712C` PEQ | OFF 1, EQ1 2, EQ2 4, EQ3 8 |

공식 창은 버튼마다 그 비트를 뒤집고, 결과가 0이면 보내지 않습니다 (`toggleCycleBit`). 쓰기는 새 마스크 하나, 되풀이 5초. dacctl은 Mask(`min_set` 1)로 같습니다.

### 앱별 메뉴 이름

| 공식 웹 (en) | 공식 웹 (ko) | dacctl (en / ko) |
| --- | --- | --- |
| SEL touch control | SEL 터치 제어 | SEL Touch Control / SEL 터치 제어 (묶음), Press SEL / SEL 누르기 |
| Standby / Power on | 대기 / 전원 켜기 | Power / 전원 |
| Input | 입력 | Input / 입력 |
| USB audio mode | USB 오디오 모드 | USB Audio Mode / USB 오디오 모드 |
| Bluetooth switch: On / On for Bluetooth input only / Bluetooth off | Bluetooth 스위치: 켜기 / Bluetooth 입력일 때만 켜기 / Bluetooth 끄기 | Bluetooth Switch / 블루투스 스위치 |
| Bluetooth status | Bluetooth 연결 상태 | Bluetooth Status / 블루투스 연결 상태 |
| Bluetooth pairing records: Clear all | Bluetooth 페어링 기록: 모두 삭제 | Bluetooth Pairing Records: Clear All / 블루투스 페어링 기록: 모두 삭제 |
| Optical input | 광 입력 | Optical Input / 광 입력 (묶음) |
| ADAT sample-rate mode, ADAT receive channel | ADAT 샘플레이트 모드, ADAT 수신 채널 | 같음 |
| Output port | 출력 포트 | Output Port / 출력 포트 |
| Decode Mode: Preamp Mode (Adjustable Volume) / DAC mode (fixed 0 dB) | Decode Mode: 프리앰프 모드(볼륨 조절 가능) / DAC 모드(0 dB 고정) | Decode Mode / 디코드 모드 |
| Output Levels: Low / High | 출력 레벨: 낮음 / 높음 | Output Level / 출력 레벨 |
| Channel balance | 좌우 밸런스 | Channel Balance / 채널 밸런스 |
| Polarity: Standard / Inverted | 극성: Standard / Inverted | Polarity: Standard / Inverted (극성: 정상 / 반전) |
| PCM Filter, DSD Filter | PCM 필터, DSD 필터 | PCM Filter / PCM 필터, DSD Filter / DSD 필터 |
| PEQ configuration: OFF / EQ1 / EQ2 / EQ3 | PEQ 구성 | PEQ (켬/끔) + PEQ Config: EQ1–EQ3 (EQ, EQ 프리셋), 이름은 "EQ2: Speakers" 꼴 (공식 상단 바처럼) |
| Brightness: Low (L-1) / Medium (L-2) / High (L-3) | 밝기 | Screen Brightness: Low / Medium / High (화면 밝기) |
| Auto screen-off, Resident display, Auto standby | 자동 화면 꺼짐 시간, 상시 표시, 자동 대기 | 같은 뜻 |
| Remote control, Remote left/right buttons, Remote mute button, Remote C1, Remote C2 | 리모컨, 리모컨 좌우 버튼 기능, 리모컨 음소거 버튼, 리모컨 C1, 리모컨 C2 | 같음 |
| SEL single-click, SEL double-click | SEL 한 번 클릭, SEL 두 번 클릭 | 같음 |
| Cycle range (Input cycle range, Brightness cycle range, PCM filter range, DSD filter range, Output-port range, PEQ configuration range) | 전환 항목 (입력 전환 범위 …) | Cycle Range / 전환 항목 |
| Scenes: Recall scene / Save scene | 씬: 씬 불러오기 / 씬 저장 | 같음 |

## PEQ

### 설정 (슬롯)

- **장치 설정 3개 (EQ1–EQ3).** 공식 웹앱의 E50 II 최대 구성 수는 3입니다 (`eD`, `3er7:4608–4622`). **지우기는 없습니다**: 공식 `deletePeqConfig`가 E50 II에서 `false`를 돌려주고 아무것도 보내지 않습니다 (`3er7:9578–9582`). 그래서 만들기는 되돌릴 수 없습니다.
- **이름은 장치에 저장됩니다** ([설정 형식](#설정-형식)의 이름 칸). 공식 상단 바는 이름이 "EQn"과 다르면 "EQn：이름"으로 보여 주고(`06qg:3476–3488`), 홈 "출력 설정" 탭은 "EQ1–EQ3"만 씁니다 (`2xrl:24888–24906`). dacctl의 EQ 패널은 상단 바처럼 "EQ2: Speakers"로 보여 줍니다.
- **장치 내장 프리셋은 없습니다.** 공식 웹앱의 다른 PEQ(클라우드·커뮤니티·로컬 라이브러리)는 서버나 브라우저 저장소에 있습니다.
- **설정 번호의 기준** (`iR`·`ik`, `3er7:5408–5419`): 공식 컨트롤러 경로(홈·상단 바에서 PEQ가 켜져 있을 때 다른 설정을 고르기, OFF)는 `0x110E`에 0–2를 그대로 씁니다.
  store 경로(PEQ 켜기, 꺼진 상태에서 설정 고르기, `selectPeqConfig`, 저장, 새 설정, 이름 바꾸기, 미리 듣기 복원)는 브라우저 저장값 `topping_e50_config_index_base_v1`이 `"one"`이면 **+1**을 보내고(`iR`),
  장치가 알린 번호는 1을 빼서 읽습니다(`ik`: 0 아래로 내려가지 않고, 아는 설정 수 안으로 자름). 그 값은 업로드 머리의 현재 번호 f로 정합니다: f = 0이면 `"zero"`, f = 설정 수면 `"one"`, 그 밖에는 그대로(기본 `"zero"`, `3er7:6875–6882`).
  같은 앱 안에서 두 규칙이 섞이므로 `"one"`일 때는 홈 선택과 store가 다른 설정을 가리킵니다. 설정 블록이 설정 번호를 0–2(`eqConfigIndex`)로 검사하므로 장치는 0부터로 보는 것이 자연스럽지만 (추정), 공식 앱이 `"one"`을 둔 근거는 알 수 없습니다.
  **dacctl은 공식 store를 그대로 따릅니다** (사용자 결정 2026-12-08): 업로드 머리로 같은 규칙을 정하고(기본 0부터, 브라우저에 남기지 않으므로 연결마다 다시 정함), store 경로에서는 +1을 보내고, 장치가 알린 번호(설정 블록 낱말 14, `0x1206`, `0x110E`, 업로드 머리)는 `ik`로 읽습니다. 홈 선택(PEQ가 켜져 있을 때 `eq_preset`)은 공식 컨트롤러처럼 그대로 보냅니다.
  "one"일 때 장치가 알리는 번호는 1–3만 받습니다 (공식 컨트롤러의 0–2를 하나 민 것). 테스트 `numbers_peq_configs_from_one_when_the_upload_header_says_so`가 두 경우를 확인합니다.

### PEQ 켬·끔과 설정 고르기

장치에는 "PEQ 켬/끔"과 "쓰는 설정"을 따로 정하는 명령이 없고, `0x110E` 하나가 둘을 함께 정합니다: −1은 끔, 0–2는 그 설정을 켬. 공식 홈·상단 바의 "PEQ configuration" 선택(`19s2:5–39`)은 경우에 따라 두 경로를 씁니다.

| 동작 | 공식 | dacctl |
| --- | --- | --- |
| OFF (켜져 있을 때) | 컨트롤러: `0x110E` = −1, 기다림 없음 (`2zmg:951–964`) | `eq_enabled` = 0: `0x110E` = `FF FF FF FF`, 기다림 없음 |
| EQn (켜져 있을 때, 다른 설정) | 컨트롤러: `0x110E` = n, 기다림 없음 | `eq_preset` = n: `0x110E` = n |
| EQn (꺼져 있을 때) | store `setPeqEnabled(true, {target: n})`: `0x110E` = n(`iR`) → 170 ms → `0x1204` 읽기 → 90 ms (`3er7:10892–10946`, 12182–12184) | `eq_preset` = n: `0x110E` = `iR(n)` (170 ms) → `0x1204` 읽기 (90 ms). PEQ가 켜짐 |
| (PEQ 스위치를 켤 때) | 같은 store 경로, 마지막 설정으로 | `eq_enabled` = 1: `0x110E` = `iR`(기억한 설정) (170 ms) → `0x1204` 읽기 (90 ms) |
| 같은 값 | 보내지 않음 (`e !== s`) | 보내지 않음 (빈 요청) |
| 장치가 알릴 때 | `0x110E` −1/0–2, `0x1204` bit0, `0x1206` 0–2 (5초 확인 창으로 늦은 보고를 거름, `2zmg:648–684`) | 같은 프레임을 바로 반영. 범위 밖은 버림 |

dacctl 웹앱의 EQ 패널은 설정 선택을 PEQ가 켜져 있을 때만 열어 둡니다 (공통 패널). 코어는 꺼져 있을 때의 선택도 공식처럼 처리합니다.

### 범위

| 항목 | 값 | 출처 |
| --- | --- | --- |
| 밴드 수 | **10** (장치 형식은 11밴드, 11번째는 화면에 없음) | `iq`(`3er7:5384–5386`), 제품 페이지 |
| 필터 종류 | 번호 1–5: 피킹, 로우 패스, 하이 패스, 로우 셸프, 하이 셸프 ([TOPPING HID](hid.md#필터-종류-번호-공식-peq-편집기로-확인)) | 공식 PEQ 편집기 |
| 주파수 | 20–20000 Hz, 정수 | 저장 `iH`(`3er7:5526–5605`) |
| 게인 | −12–+12 dB, 0.1 dB 단위 | 같음 |
| Q | 저장 0.1–20, **실시간 한 값 쓰기 0.1–15** (`3er7:9257`) | 같음 |
| 프리앰프 | −12–+12 dB, 0.1 dB 단위 ([프리앰프 값](#프리앰프-값)) | `1h15:2000–2004` |
| L/R | 설정마다 L+R 또는 L/R | 공식 웹앱, 제품 페이지 |
| 적용 범위 | PCM 192 kHz/32bit까지 (공식 화면 흉내도 DSD나 192 kHz 초과면 EQ 표시가 깜박임, `2xrl:24075–24077`) | 제품 페이지 |

### PEQ 읽기

- `0x1106` 읽기(값 0) → 장치가 여러 프레임을 보냅니다 (명령 `0x1106`).
  1. 메타데이터: 프레임 수 2인 프레임 두 개. 번호 0 = 설정 개수, 번호 1 = 현재 설정 번호.
  2. 설정마다: 프레임 수 70 이상(74 또는 78로 추정)인 프레임들, 번호 0부터. 값을 차례로 이으면 [설정 형식](#설정-형식)의 낱말 배열.
- 공식 웹앱은 설정 개수만큼(없으면 3) 모이면 해석하고, 10초 안에 다 오지 않으면 실패로 봅니다. 이름(앞뒤 공백 빼고 소문자)이 3개 이상이고 첫 이름과 같은 것이 3개 이상이면 잘못 섞인 응답으로 보고 버립니다 (`3er7:6826–6843`). dacctl도 같은 경우를 버립니다.

### 설정 형식

32비트 낱말 78개(E50 II에 쓸 때는 앞 74개). 바이트를 담는 칸은 낱말 안에서 리틀 엔디언입니다 (낱말 k의 bit 0–7이 바이트 4k).

| 낱말 | 내용 |
| --- | --- |
| 0–3 | 바이트 0–14: 이름 (NUL로 끝남), 바이트 15: 밴드 수 (0이면 11) |
| 4 | L 프리앰프 사용 (0/1) |
| 5 | L 프리앰프 값 ([프리앰프 값](#프리앰프-값)) |
| 6 | R 프리앰프 사용 (0/1) |
| 7 | R 프리앰프 값 |
| 8–40 | L 밴드 1–11, 밴드마다 3낱말: [플래그], [주파수 Hz], [Q×10000] |
| 41–73 | R 밴드 1–11, 같은 형식 |
| 74–77 | 0 (E50 II에는 보내지 않음) |

- 플래그 낱말: bit 0–7 = 사용(1), bit 8–15 = 필터 종류(1–5), bit 16–23 = 게인×10(부호 있는 8비트, −120–120).
- 공식 웹앱이 빈 밴드에 쓰는 기본값: 사용 안 함, 종류 1, 0 dB, 632 Hz, Q 0.707.

### 프리앰프 값

- 선형 배율이며 `0x02000000`(2^25)이 0 dB입니다. 공식 앱은 0.1 dB 단위의 값 표에서 고릅니다.
  표와 읽는 규칙은 다른 모델과 같아서 [TOPPING HID](hid.md#프리앰프-값)에 있습니다 (dacctl `peq::PREAMP_TABLE`).
- dacctl은 −12–0 dB만 씁니다 (양수 프리앰프는 쓰지 않음).

### PEQ 쓰기

E50 II는 공식 store에서 "런타임 매개변수 명령" 장치입니다 (`3er7:5380–5382`). 설정 전체를 한 덩어리로 보내지 않고 매개변수마다 명령 하나씩 씁니다.

- **명령 번호:** 프리앰프 `0x9C01` L 값, `0x9C02` L 사용, `0x9C03` R 값, `0x9C04` R 사용.
  밴드 n(1–11)은 `0x9n0k`꼴(`0x9000 | n << 8 | k`): k = 1 L 종류, 2 L 주파수, 3 L 게인, 4 L Q, 5 L 사용, 6 R 종류, 7 R 주파수, 8 R 게인, 9 R Q, `0x0A` R 사용.
- **값:** 종류 1–5(`iC`: 내림, 1–5로 자름), 주파수 Hz 정수(20–20000), 게인 `round(10 × dB)`(±12 dB, 음수는 32비트 2의 보수), Q `round(10000 × Q)`(0.1–20), 사용 0/1, 프리앰프는 표 값. 모두 쓰기(`0x20`), `01 01`, 응답을 기다리지 않음.
- **"장치에 저장" (`savePeqConfigToDevice`, `3er7:12257–12381`):**
  1. `0x110E` = 대상 설정(`iR`) → 60 ms. (이때 PEQ가 켜집니다.)
  2. `0x9C01`, `0x9C02`, `0x9C03`, `0x9C04`.
  3. 밴드 1–11마다 `k` = 1–10 열 프레임. 밴드 두 개마다 10 ms 쉼, 끝나고 20 ms (화면에 없는 11번째 밴드도 보냄).
  4. 30 ms 뒤, L과 R이 다르면 그 설정의 `0x1112` 비트를 켜고(같으면 끄고) 마스크가 바뀌었으면 `0x1112`를 씀. 35 ms.
  모두 115프레임 안팎입니다. 별도의 저장 명령(`0x110F`/`0x1110`)은 E50 II에 쓰지 않습니다 (`3er7:12342–12360`).
- **플래시 저장:** 매개변수 쓰기가 전원을 꺼도 남는지는 **미확인**입니다 (별도 저장 명령이 없으므로 남는 것으로 추정). dacctl은 명시적인 Apply에서만 보냅니다.

### 이름 바꾸기

공식 `renamePeqConfig`(`3er7:9657–9700`)와 `tz`(`3er7:6727–6750`):

1. 이름 정리 (`nt`, `3er7:3904–3922`): 앞뒤 공백 제거 → 제어 문자 제거 → 출력 가능한 ASCII(`0x20`–`0x7E`) 밖 문자 제거 → 14바이트까지 자름 (자른 뒤 끝 공백은 남음).
2. 같은 이름 피하기 (`eE`, `3er7:4674–4689`): 대소문자와 앞뒤 공백을 무시하고 다른 설정과 겹치면, 끝의 "(숫자)"를 뗀 이름에 "(1)", "(2)" …를 붙입니다(14바이트 안에서). 바꾸는 설정의 지금 이름과 같은 이름은 비교에서 뺍니다(`excludeName`). 정리한 이름이 비면 `devconfig{n+1}`.
3. `0x110C` = 설정 번호(`iR`) → 50 ms → `0x110D` 4프레임(프레임 수 4, 번호 0–3, 낱말마다 이름 4바이트 리틀 엔디언, 나머지 0) → 80 ms. 응답을 기다리지 않고 다시 읽지 않습니다 (E50 II 경로).

**dacctl:** 같은 정리와 프레임 (`rename_eq_preset`), 설정 번호는 `iR`.

### 만들기

공식 `createPeqConfig`(`3er7:9424–9520`):

- 설정이 3개 미만이고 업로드 중이 아닐 때만. 새 이름 `devconfig{개수+1}`(겹치면 `(k)`), 내용은 지금 설정(없으면 마지막 설정)의 복사.
- 78낱말 형식의 앞 74낱말을 `0x110B`로 보냄 (프레임 수 74, 번호 0–73, 10프레임마다 20 ms) → 120 ms → `0x110E` = 새 번호(`iR`) → 120 ms (PEQ가 켜짐) → 이름 쓰기([이름 바꾸기](#이름-바꾸기)의 3).
- 공식 편집기의 "Add Configuration" 버튼은 확인 없이 바로 만듭니다 (`editor.js:5333–5360`).

**dacctl (사용자 결정 2026-12-08):** 같은 프레임과 기다림 (`create_eq_preset`). 지울 수 없으므로 웹앱이 먼저 묻습니다 ("Create a new config on the device, a copy of the selected one, and switch to it?"). 3개면 공식 문구 "Local configs have reached the device limit (max 3)…"로 막습니다.

### L과 R, 실시간 쓰기, 지우기

이 기능들은 공통 API를 만드는 다른 작업이 맡습니다. dacctl의 E50 II는 아직 L/R이 같은 설정만 편집하고(다르면 이름만 보여 주고 쓰기를 거절), Apply에서만 쓰고, 지우기는 없습니다. 공식 사실:

- **L/R 모드 (`setDeviceEqUiMode`, `3er7:11010–11047`):** `0x1112`(eqUi) = 설정별 비트마스크(bit n = 설정 n이 L/R 따로, 번호는 화면 번호 그대로, `iR` 없음) 쓰기 하나. 마스크를 모르면 `runtimeDeviceConfigReadFailed`로 거절합니다. 저장 뒤에도 L≠R이면 그 비트를 켜고 바뀌었을 때만 씁니다 ([PEQ 쓰기](#peq-쓰기) 4). E50 II가 마스크를 언제 보고하는지는 **미확인**입니다.
  공식 편집기의 L+R ↔ L/R 전환 (`editor.js:5832`, 5850, 5895).
- **실시간 한 값 쓰기 (`setDevicePeqFilterType/Frequency/Gain/Q/BandEnabled`, `setDevicePreampGain`, `3er7:9228–9276`):** 밴드 매개변수 하나(`0x9n0k`) 뒤에 그 채널의 사용 프레임(k = 5 또는 `0x0A`, 지금 설정의 값)을 이어 보냅니다. 채널 L, R, LR(L 다음 R). 값의 자르기: 종류 1–5, 주파수 20–20000, 게인 ±12(`round(10×dB)`), **Q 0.1–15**. 프리앰프는 `0x9C01`/`0x9C03` 표 값 뒤에 `0x9C02`/`0x9C04`. 기다림 없음, 연결 확인만 함(`nD` 아님). 공식 편집기가 값을 바꿀 때 부릅니다 (`editor.js:5488–5529`).
- **지우기:** E50 II에서는 공식 앱이 보내지 않습니다 (`3er7:9578–9582`).

### 미리 듣기 상태 (`0x7133`)

- 공식 웹앱의 클라우드·오디션 PEQ "미리 듣기"용 메타데이터입니다. 3프레임(프레임 수 3, 번호 0–2, `1h15:1957–1975`):
  - 번호 0: bit 24–31 ≠ 0 = 미리 듣기 중, bit 16–23 = 출처(0 없음, 1 클라우드, 2 오디션), bit 8–15 = 미리 듣기 전 설정(255 없음).
  - 번호 1: 출처 id 해시 (FNV-1a 32), 번호 2: 설정 해시 (FNV-1a 32).
- 공식 앱은 연결 뒤 이 상태를 읽고([연결 절차](#공식-웹앱) 4), 미리 듣기를 시작할 때 3프레임을 쓰고 `0x110E` 없이 **지금 설정의 매개변수를 덮어씁니다** (`3er7:11896–12013`). 끝낼 때 상태를 지우고(→ 40 ms → 읽기) 다른 설정을 고른 경우에만 `0x110E`를 보냅니다 (`3er7:12107–12125`).
- **dacctl:** 클라우드 미리 듣기는 따라 하지 않습니다 (사용자 결정). 연결 때 공식 일정대로 **읽기만** 하고, 미리 듣기 중이면 한 번 알립니다 ("The E50 II is playing a PEQ preview from its official app…"): 그때 들리는 PEQ는 dacctl이 보여 주는 설정 값과 다를 수 있습니다.

### dacctl의 PEQ

- **`EqSpec`:** `bands` 10, `freq_hz` 20–20000(1), `gain_db` −12–12(0.1), `q` 0.1–20(0.0001), `preamp_db` −12–0(0.1), `presets` 없음,
  `device_presets: Some(DevicePresets { editable: &[0, 1, 2] })`, `sample_rate_hz` 48000(곡선 그리기용).
- **필터 종류:** 사용자는 아직 **피킹만** 고를 수 있습니다 (`peq::EDITABLE_FILTER_TYPES`). 장치에서 읽은 2–5번 종류의 밴드는 종류를 그대로 두고 게인·주파수·Q만 바꿀 수 있습니다.
- **보여 주기:** 쓰고 있는 설정의 밴드 1–10과 프리앰프를 EQ 하나로 보여 줍니다. 11번째 밴드는 보여 주지 않고 쓸 때 읽은 값을 그대로 다시 씁니다.
- **Apply:** 공식 저장 순서와 같은 프레임 115개 (`0x110E` = `iR`(설정)(60 ms) → `0x9C01`–`0x9C04` → 밴드 1–11의 `9n01`–`9n0A`, 밴드 두 개마다 10 ms, 끝에 20 ms). `0x1112`는 보내지 않습니다(L/R이 같은 설정만 쓰므로). PEQ가 꺼져 있으면 거절합니다 (저장이 PEQ를 켜므로).

## 타이밍과 견고성

- 연결 단계 사이 100 ms, 100 ms, 250 ms. 하트비트 1000 ms.
- 설정 읽기 제한 10초 × 2, 상태 프레임 15초, PEQ 읽기 10초, 쓰기 되풀이 5초 (공식). dacctl은 하트비트로 세어 11번, 16번.
- 여러 프레임 응답(설정 49프레임, PEQ)은 프레임 수와 번호로 모읍니다.
- 매개변수 쓰기는 밴드 두 개(20프레임)마다 10 ms, 새 설정(74프레임)은 10프레임마다 20 ms.
- 큐에 넣은 읽기(ready 뒤 `0x7133`, `0x1106`, 다시 읽기)는 러너가 다음 요청(보통 하트비트)을 보낸 뒤에 나갑니다 (공식 "0 ms", "350 ms"보다 최대 1초 늦음).

## 안전 수칙

dacctl의 E50 II 구현이 지키는 것 (`e50_ii.rs`, 테스트 `never_sends_forbidden_commands`):

- **공식 앱이 E50 II에 보내는 프레임만** 보냅니다. 금지 목록과 목록에 없는 번호는 보내지 않습니다.
- **모델을 정확히 판별한 뒤에만 `0x71xx`를 보냅니다.** 같은 PID의 다른 모델에서 같은 번호가 다른 뜻입니다.
- **조회 먼저:** 공식 동기화(블록 + 상태 프레임, 펌웨어 V1.52 이상)가 끝나기 전에는 아무것도 쓰지 않습니다. PEQ Apply는 읽은 설정 값(11번째 밴드, 이름 칸 포함)을 바탕으로 씁니다.
- **범위 검사:** 모든 설정은 공식 해석기의 범위(`Check`)와 같은 선택지·범위만 받습니다. EQ는 보내기 전에 `EqSpec`으로 검사합니다.
- **되돌릴 수 없거나 위험한 변경은 묻습니다:** 블루투스 페어링 지우기, 씬 저장(공식 확인 창), PEQ 설정 만들기(웹앱 확인), UAC 전환·DAC 모드·DAC 모드에서 출력 켜기(dacctl 확인).
- **플래시에 남는 쓰기(PEQ 매개변수, 씬 저장, 이름, 새 설정)는 명시적인 클릭에서만.**
- **장치 메뉴 설정 중(`0x7134` = 1)과 대기 중에는 쓰지 않습니다** (대기 중 전원만). 출력 레벨 High에서는 DSD 필터를 쓰지 않습니다.
- 실기기가 없으므로 `verified: false`입니다.

보내지 않는 명령과 이유:

| 명령 | 이유 |
| --- | --- |
| `0x710B` 공장 초기화 | 사용자 결정으로 제외. 공식 앱: 창에서 1(PEQ 포함)/0(PEQ 유지) → 되풀이 5초 → 곧바로 로컬로 끊고 60초 다시 연결 (`2zmg:971–979`) |
| 펌웨어 업데이트 | 제외. E50 II 상수 표에는 펌웨어 명령이 없고 업데이트는 `/firmware` 화면(사본 범위 밖). 다른 모델의 `0x712E`(펌웨어 업데이트)는 E50 II에서 씬 저장 |
| `0x7133` 쓰기 | 클라우드 미리 듣기는 따라 하지 않음 (사용자 결정). 읽기만 함 |
| `0x1112` eqUi, 실시간 매개변수 쓰기 | 공통 API 작업 범위 ([L과 R](#l과-r-실시간-쓰기-지우기)) |
| `0x110A` 설정 지우기 | 공식 앱이 E50 II에 보내지 않음 |
| `0x7132` USB 시리얼 | 장치 식별용, dacctl에 필요 없음 |
| `0x7106`, `0x7110`, `0x7122`, `0x7123`, `0x7130` | 공식 웹앱이 보내지 않음 (상수 표에만, `1h15:1820`, 1830, 1848–1849, 1862). 뜻 미확인 |
| `0x110F`/`0x1110` 저장, `0x9E01`, `0x111A`, `0x111B`, `0x1109`, `0x1207` | 공식 웹앱이 E50 II에 쓰지 않음 (다른 모델 경로) |

## 문서와 달랐던 점 (2026-12-08 공식 코드로 고침)

예전 판의 설명 중 공식 코드와 다른 것입니다 (격차 보고서 §1.1 2절을 코드로 확인).

1. `0x7134`/`0x7135`는 "15초까지 기다리는" 것이 아니라 **제어를 시작하는 필수 조건**입니다. 15초 안에 오지 않으면 그 시도는 실패하고, 400 ms 뒤 한 번 더, 또 실패하면 "동기화 실패" 화면입니다 (`2zmg:629–642`, 695–727).
2. 쓰기 확인이 없을 때 다시 읽기는 250 ms 뒤 한 번, **실패했을 때만** 700 ms, 1500 ms로 넘어갑니다 (`2zmg:842–850`).
3. 볼륨 무시 창은 사용자가 바꾼 순간과 **볼륨 쓰기가 끝날 때마다** 1.3초이고, 쓰기가 진행 중이거나 대기 중이면 시간과 상관없이 목표와 다른 값을 버립니다 (`2zmg:601–606`, 782–812). 100 ms 간격은 앞 쓰기가 끝난 뒤부터 잽니다.
4. "PEQ configuration" 선택은 PEQ가 켜져 있을 때와 OFF만 `0x110E` 하나를 보내고, 꺼진 상태에서 EQn을 고르면 store 경로로 `0x110E` → 170 ms → `0x1204` 읽기 → 90 ms입니다 (`19s2:5–39`, `3er7:12182–12184`).
5. 설정 번호: store 경로는 `iR`로 바꿔 보내고 `"one"` 기준이면 +1입니다 (`3er7:5416–5419`).
6. 미리 듣기 시작은 `0x110E` 없이 지금 설정의 매개변수를 덮어쓰고, 끝낼 때 다른 설정을 고른 경우에만 `0x110E`를 보냅니다 (`3er7:11896–12013`, 12107–12125).
7. Q 범위는 저장 0.1–20, 실시간 한 값 쓰기 0.1–15입니다 (`3er7:9257` 대 5532–5533).
8. 상단 바의 PEQ 선택은 장치 설정 이름을 "EQ1：이름" 꼴로 보여 줍니다 (`06qg:3476–3488`).
9. 씬 불러오기는 5초 동안 USB 끊김을 감시하고, 끊기면 최대 45초 다시 연결합니다. 끊김이 없으면 감시를 그만두고, 되풀이가 와도 안 와도 다시 읽기 일정을 돌립니다 (`2zmg:989–1003`, `1r5p:1085–1104`).
10. UAC 모드는 보내자마자 **스스로 연결을 끊고**(`0x1111` 없음) 1.5초 간격으로 다시 연결합니다. 확인 창은 없습니다 (`2zmg:885–891`, `1r5p:1063–1072`, 993–1033).
11. 공장 초기화는 되풀이(같은 값)를 5초 기다린 다음 곧바로 로컬로 끊고 60초 다시 연결합니다 (`2zmg:971–979`).
12. 설정 블록을 반영할 때 PEQ 상태는 `peq`(낱말 28)가 아니라 `eqEnabled`(13)·`eqConfigIndex`(14)에서 옵니다 (`2zmg:622–628`).
13. 하트비트는 펌웨어가 낮아 제어를 막아도 계속 갑니다 (프로필의 하트비트, `1h15:988–1009`).

## dacctl 구현

- **코어:** `crates/dacctl-core/src/devices/topping/e50_ii.rs` (`E50_II`, `E50IiDriver`). 공통 층 [TOPPING HID](hid.md)의 `hid.rs`(`Frame`, `Sequence`, `confirmed`, `send`)와 `peq.rs`(`PeqConfig`, `ConfigUpload`, `runtime_writes`, `PREAMP_TABLE`)를 씁니다.
  드라이버 안: 설정 블록 수집(`BlockCollector`, 공식 4039처럼 번호 자리에 넣음), 미리 듣기 상태 수집(`PreviewCollector`), 동기화(`Round`: 시도, 블록, 상태 프레임, ready, 실패), 하트비트 시계(`ticks`, 쓰기·동작이 보낸 요청 뒤의 호출은 세지 않음), 이름 정리(`clean_name`, `unique_name`, `name_words`, `rename_requests`, DX1 II 파일의 것과 같은 공식 함수를 E50 II 파일에 따로 둠).
- **공통 층에 더한 것:** `Driver::close_requests`(세션을 닫기 전에 보낼 요청)와 wasm `closeRequests`, 웹 `Session.close()`가 그것을 보냄(합쳐서 500 ms, 오류 무시).
  `ReplyMatch::Optional`(장치가 빠뜨릴 수 있는 응답)과 `Request::reply_optional`, wasm `replyOptional`: 웹 러너와 테스트 `Wire`는 그런 응답이 오지 않으면 한 줄 남기고 실패 없이 넘어감. 새 `SettingId` 13개, `ActionId` 2개 (`model.rs`).
- **식별:** `product_names: ["E50II$"]`, `name_filters: [APP_FILTER]` (`152A:8750`).
- **테스트:** `e50_ii.rs`의 모의 장치 `Sim`(지어낸 상태, 공식 해석기의 형식; 되풀이 한 번, 블록 뒤 상태 프레임, 미리 듣기 3프레임은 가정)과 `testing::Wire`(16 ms마다 한 프레임, 차례대로 답하는 장치)로:
  보내기만 하는 연결 순서와 바이트, DX1 II식 연결 덤프(가정)에서 응답 없는 요청 0, 상태 프레임이 없을 때 재시도와 실패, 블록이 늦을 때 재시도, 0·1부터·순서 바뀐 블록, 낮은 펌웨어, 버려지는 블록, 하트비트와 `0x1111`, 모든 설정의 쓰기 바이트와 되풀이 대기, 되풀이가 없을 때의 조용한 다시 읽기, 업로드 머리에 따른 설정 번호(0부터·1부터), 볼륨 양자화·단계·보호, DAC 모드 잠금과 확인, UAC 확인과 재연결, 잠금(메뉴, 대기, DSD, aptX, ADAT), 장치 보고, PEQ 선택 경로, Apply, 이름 바꾸기·만들기, 동작, 미리 듣기 읽기 일정과 경고, 묶음 순서, 금지 명령.
  웹 `apps/web/test/topping-e50-ii.test.ts`가 실제 wasm과 시뮬레이터로 세션을 확인합니다 (UAC 전환 뒤 재연결, 닫기의 `0x1111`과 500 ms 포기, 되풀이 없는 쓰기의 다시 읽기와 그 읽기도 답이 없을 때의 오류, 동기화 중·대기·장치 메뉴의 공통 잠금 이유 포함).
- **시뮬레이터:** `apps/web/src/mocks/topping-e50-ii.ts`의 `MockE50IiLink` (`?demo=topping.e50-ii`), 다른 TOPPING 모의 장치와 독립. 설정과 PEQ 설정 값, 씬 내용, SEL 동작의 결과, UAC 전환 때 USB에서 빠졌다가(37 ms) 3초 뒤 돌아오는 것은 지어낸 것입니다.

## 실기기 확인 기록

없음.

## 미해결 항목

1. **product string:** 실제 문자열 (`E50 II`, `TOPPING E50 II`, `E50Ⅱ` 등).
2. **입력 리포트 형태:** 응답이 `22 33 …`(밀린 형태)로 오는지, 앞에 바이트가 하나 더 있는지. HID 리포트 설명자와 인터페이스 구성.
3. **연결 때 장치가 상태를 먼저 쏟아내는지** (DX1 II처럼), 읽기에 언제 답하는지. dacctl은 어느 쪽이든 보내기만 하므로 동작하지만, 실제 순서는 Protocol log로 확인해야 합니다.
4. **SystemStatus·ScreenState(`0x7134`, `0x7135`):** 설정 읽기 뒤 실제로 오는지 (공식 앱은 온다고 전제). 오지 않으면 공식 앱도 dacctl도 제어하지 않습니다.
5. **쓰기 되풀이:** 모든 명령에 같은 명령·값으로 되풀이하는지, 몇 번(DX1 II는 두 번), 프레임 번호와 프로토콜 종류. 되풀이가 없으면 dacctl도 공식 앱처럼 쓰기마다 5초 기다린 뒤 조용히 설정을 다시 읽습니다.
6. **하트비트:** 없으면 장치가 어떻게 되는지, 되풀이하는지. 복구(4초)는 구현하지 않음.
7. **`0x1111`:** 세션 끝인지, 대기·전원 끔인지. dacctl은 사용자 결정으로 보냄.
8. **씬·SEL·UAC가 실제로 USB 재열거를 일으키는지**, 걸리는 시간. 씬에 실제로 저장되는 항목.
9. **설정 번호의 기준:** 업로드 머리의 현재 번호가 0부터인지, 공식 store 경로의 `"one"`(+1)이 실제로 쓰이는지. dacctl은 공식 store를 그대로 따름 (사용자 결정 2026-12-08). 실기기에서 머리의 값과, `"one"`일 때 store 경로가 맞는 설정을 고르는지 확인 필요.
10. **PEQ 응답 형식:** 설정마다 프레임 수(74 또는 78), 밴드 수 바이트 값.
11. **PEQ 저장:** 매개변수 쓰기가 전원을 꺼도 남는지.
12. **eqUi(`0x1112`) 마스크:** 장치가 언제 보내는지. 설정 블록 낱말 13의 bit6·bit7 뜻.
13. **밸런스 방향:** 음수 값이 오른쪽을 줄이는지.
14. **ADAT 모드를 바꿀 때 장치가 채널을 스스로 맞추고 보고하는지** (공식 앱은 채널을 보내지 않음).
15. **펌웨어 최소 버전:** 공식 웹앱의 차단 기준은 V1.52, 다운로드 페이지는 V1.56.
16. **11번째 밴드:** E50 II 펌웨어가 11번째 밴드를 소리에 반영하는지.
17. **미리 듣기가 남은 상태:** 공식 앱이 클라우드 PEQ 미리 듣기 중인 채로 끊기면 장치의 PEQ가 설정 값과 다른지 (dacctl은 읽어서 알림).
18. **TOPPING Home 모바일 앱:** E50 II 메뉴 이름 (분석하지 않음).
