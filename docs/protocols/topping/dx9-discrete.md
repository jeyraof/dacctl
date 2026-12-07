# TOPPING DX9 Discrete

데스크톱 DAC·헤드폰 앰프. 16바이트 프레임의 배치, 프로토콜 종류 바이트, 여러 프레임 값의 규칙은 [TOPPING HID](hid.md)를 따릅니다.
이 문서는 DX9 Discrete가 쓰는 명령, 값, 순서와 이 모델만의 규칙을 다룹니다.

> 동작을 사실관계(바이트 표, 순서, 규칙)로 기술합니다. 제조사 코드나 바이너리는 저장소에 넣지 않습니다.
> 실기기가 없어 **모든 내용이 공식 웹앱 정적 분석 기준이며 실기기 미확인**입니다. 모델은 `verified: false`로 둡니다.

## 요약

| 항목 | 값 |
| --- | --- |
| 전송 | USB HID, 리포트 ID 없음(WebHID `sendReport(0, …)`), 입력·출력 각 16바이트. 프레임은 "shifted-frame" 배치 ([TOPPING HID](hid.md)) |
| 식별 정보 | VID `0x152A` / PID `0x8750` (E50 II, DX5 II, DX1 II, D900과 같음). product string으로 구분: 정규화한 이름에 `DX9D` 또는 `DX9DISCRETE`가 들어 있으면 DX9 Discrete. 실제 product string은 미확인 |
| 공식 앱 프로필 | `dx9d` (명령 표는 DX9 Discrete 전용. 같은 명령 번호를 DX5 II·D900은 다른 뜻으로 씀) |
| 세션 | 연결: `connectState`(`0x1101`) = 2 → `agreementConfig`(`0x1120`) = 1. 하트비트 `0x7134` = 1을 5초마다. 연결 끊기: `shutdownState`(`0x1111`) = 1 (dacctl은 보내지 않음) |
| 설정 읽기 | `getSettings`(`0x710C`) 한 번에 56워드(56프레임) 설정 블록 |
| PEQ | 장치에 설정(config) 최대 10개, 이름도 장치에 저장. 설정마다 밴드 수(`filterNum`) 1 ~ 11, 좌우 채널 따로. 제품 페이지는 "10밴드" |
| 설정이 장치에 저장됨 | 예 (추정. 공장 초기화 안내 문구, 볼륨·PEQ 기억 설정으로 판단) |
| 최소 펌웨어 | V0.46 (TOPPING 다운로드 페이지, 2026-08-06 날짜) |
| 단계 | **L2 구현 (Unverified)** (2026-12-07): 헤드폰 게인, 밸런스, 극성, 입력, 크로스피드, 화면·조명·테마·언어, PEQ 켬/끔·설정 고르기·저장 (피킹만 편집), 하트비트. 시뮬레이터 `?demo=topping.dx9-discrete` ([dacctl 구현](#dacctl-구현)) |

## 출처와 검증 상태

| 출처 | 내용 | 신뢰도 |
| --- | --- | --- |
| TOPPING Home WEB 공식 웹앱 (https://home.toppingaudio.com, 빌드 `azkria2TtBhpB5E-6bgIZ`, 2026-12-07 분석) | 장치 프로필 `dx9d`, 명령 표, 프레임 생성·해석, 연결·하트비트·연결 끊기, 설정 블록 해석, 설정 화면과 값 표, PEQ 읽기·쓰기·슬롯·미리 듣기, 번역 문구 | 높음 (정적 분석, 실행하지 않음) |
| 위 웹앱의 번들 위치 | 프로필·전송: `1h15zbw-4eofh.js` 모듈 99532(프로필), 11010(DX9D 명령 표), 59170(프레임), 49650(프로토콜 종류), 50212(공통 `0x11xx`/`0x12xx` 명령), 24729(PEQ 설정 형식·프리앰프 표), 16748(VID/PID), 72911(모델 판별). 전송 대기열: `1-w_-6xack09z.js` 모듈 88176. DX9D 해석·상태: `3er7i7q7qs1tw.js` 모듈 45998(설정 블록·값 표), 68167(설정 상태와 쓰기), 26162(PEQ 쓰기), 큰 모듈의 프레임 분배·PEQ 동작. 화면: `2xrl8warxlfch.js`. 번역: `3ouun5bgtybqb.js` | — |
| TOPPING 제품 페이지 https://www.toppingaudio.com/product-item/dx9-discrete (2026-12-07) | 10밴드 PEQ, PEQ는 PCM 192 kHz/24bit까지, 입력 8종(USB/BT/OPT1/OPT2/COAX1/COAX2/AES/IIS), 출력(PRE·LINE OUT XLR/RCA, 헤드폰 6.35/4.4/XLR4), 12V 트리거, 장치 화면 메뉴 그림 | 제품 페이지 |
| TOPPING 다운로드 페이지 (2026-08-06 날짜, 메인 세션 확인) | 공식 웹앱 지원 모델과 최소 펌웨어 V0.46 | 제품 페이지 |
| 제품 사진 | 제품 페이지의 비교 이미지 http://upload.toppingaudio.com/contents/2025/01/ef/q1GZQIp7sGjjJO3zI960LDv6GOzKbasXM7kR9ucH.webp 의 은색 DX9 Discrete를 잘라 배경을 투명하게 함 (`apps/web/src/assets/devices/topping/dx9-discrete.webp`) | — |
| 실기기 테스트 | 없음 | — |

## 전송 계층

- 공식 웹앱은 장치 선택 창에 `{ vendorId: 0x152A }` 하나만 넣고, 고른 장치 중 usage page `0x01`(Generic Desktop) 컬렉션에 16바이트 입력·출력 리포트가 있는 것만 받습니다 (usage page `0x0C`는 제외).
- 보내기: `sendReport(0, 16바이트)`. DX9 Discrete 프로필은 shifted-frame 배치이고 CRC 자리는 항상 `00 00`입니다 (공식 웹앱이 DX9D에 CRC를 넣는 경로 없음). 배치는 [TOPPING HID](hid.md).
- 받기: 입력 리포트를 두 배치(shifted, full) 모두 해석합니다 ([TOPPING HID](hid.md)). 응답을 요청과 짝짓지 않고, 들어온 프레임의 명령 번호로 상태를 고칩니다.
- 모든 보내기는 한 줄 대기열로 하나씩 나갑니다. `sendReport`가 2.5초 안에 끝나지 않으면 공식 웹앱은 연결이 끊긴 것으로 처리합니다.

이 문서의 프레임 표기: `W` = writeNack(`0x20`), `R` = readNack(`0x10`). 따로 적지 않으면 totalFrameLen = 1, curFrame = 1입니다 (공식 웹앱의 기본값).
예: `W 0x7117 = 1`은 shifted 배치로 `22 33 20 01 01 71 17 00 00 00 01 00 00 66 77 00`입니다.

## 식별

- **USB:** VID `0x152A`, PID `0x8750`. PID가 E50 II·DX5 II·DX1 II·D900과 같아서 product string으로만 구분합니다 (공식 웹앱 모듈 16748: `pidDX9D` = `pidE50II` = `0x8750`).
- **공식 웹앱의 규칙** (모두 같은 결과):
  - 장치 프로필 선택: product string을 NFKC 정규화, 대문자, `Ⅱ`/`ⅱ` → `II`, 공백·`-`·`_` 제거한 뒤 `DX9D` 또는 `DX9DISCRETE`를 포함하면 `dx9d`.
  - 모델 코드: 영숫자가 아닌 문자를 모두 지운 이름으로 같은 검사. 판별 순서는 DX1 II(`DX1II`/`DX12`) → E50 II → DX5 II(`DX5II`/`DX52`/`DX5`) → DX9D → D900 → ….
  - 다른 곳에서는 소문자로 바꾸고 공백·`.`·`_`·`-`를 지운 이름이 `(topping)?dx9(discrete|d)`와 정확히 같으면 `dx9d`.
- **실제 product string:** 미확인. 위 규칙으로 보아 `DX9 Discrete`, `TOPPING DX9 Discrete`, `DX9D` 같은 형태로 추정합니다.
- **dacctl:** `product_names`는 `["DX9D", "DX9DISCRETE"]`이고, [TOPPING HID](hid.md#모델-식별)의 규칙대로 포함 여부로 맞춥니다. "TOPPING DX9"(Discrete 아님)는 맞지 않습니다.
- 공식 웹앱은 WebHID `serialNumber`가 비어 있을 때만 `R 0x7133`(`dx9dUsbSerial`)으로 시리얼을 읽습니다 (최대 16프레임, 프레임마다 4바이트를 리틀 엔디언으로 풀어 `00`에서 끝). 장치 기억용이라 dacctl에는 필요 없습니다.

## 세션

### 연결 (공식 웹앱 순서)

| 순서 | 프레임 | 대기 | 뜻 |
| --- | --- | --- | --- |
| 1 | (장치 열기) | 열기 전 80 ms, 연 뒤 120 ms | |
| 2 | `W 0x1101 = 2` (`connectState`) | 100 ms | 연결 알림. E50 II와 옛 `0x8750` 장치는 값 1, DX9D와 DX5 II는 2 |
| 3 | `W 0x1120 = 1` (`agreementConfig`) | 100 ms | 같은 명령을 공식 웹앱은 "PEQ 설정 다시 읽기"에도 씀 → 장치가 PEQ 설정 전체를 올려 보냄([PEQ 읽기](#읽기-업로드)). 연결 직후의 이 업로드를 웹앱은 `passive_connect_upload`라 부름 |
| 4 | 하트비트 시작 | | 아래 |

이어서 [초기 조회](#초기-조회)를 보냅니다.

### 하트비트

| 항목 | 값 |
| --- | --- |
| 프레임 | `W 0x7134 = 1` (`dx9dHeartbeat`) |
| 간격 | 5초. 연결하자마자 자동으로 시작(`startMode: auto`). 첫 하트비트는 5초 뒤 |
| 복구 | 하트비트 보내기가 실패했거나, 마지막 성공에서 15초 이상 지났으면(탭이 숨겨져 타이머가 멈췄던 경우 등) `R 0x710C`(getSettings) → `W 0x710F`(getSampling)로 상태를 다시 읽음 |
| 응답 | 미확인 (공식 웹앱은 하트비트 응답을 처리하지 않음) |
| 필요 여부 | **미확인.** 공식 웹앱은 연결 중 항상 보냄. 보내지 않으면 장치가 연결 상태를 끝내거나 상태 보고를 멈출 수 있다고 보고(추정) |
| dacctl | `Driver::keepalive`로 5초마다 같은 프레임을 보냄 (러너가 초기 조회 뒤 시작). 복구(다시 읽기)는 DX5 II처럼 아직 하지 않음 |

### 연결 끊기

| 항목 | 값 |
| --- | --- |
| 프레임 | `W 0x1111 = 1` (`shutdownState`) |
| 언제 | 사용자가 연결을 끊을 때, 다른 장치로 바꿀 때(새 장치를 열기 전에 이전 장치에). 최대 1.5초 기다린 뒤 장치를 닫음. 페이지를 닫을 때 보내는 경로는 찾지 못함 |
| 뜻 | **세션 종료로 추정, 전원 끄기 아님(추정).** 장치를 바꿀 때마다 보내는 명령이고, 전원은 따로 `powerOn`(`0x7101`)이 있음. DX5 II·E50 II도 같은 `0x1111`을 연결 끊기에 씀. 실기기 미확인 |
| dacctl | **보내지 않음** (모든 TOPPING 모델 공통, [TOPPING HID](hid.md#세션-연결-하트비트-연결-끊기)). dacctl의 연결 끊기는 공식 앱에서 탭을 닫는 것과 같음 |

## 초기 조회

공식 웹앱은 연결 절차 뒤 세 묶음을 같은 대기열에 넣습니다. 묶음 사이 순서는 비동기라 정해져 있지 않고, 각 묶음 안의 순서만 고정입니다.

**A. DX9D 상태** (앞 프레임을 보낸 뒤 다음을 보냄)

| 순서 | 프레임 | 응답 |
| --- | --- | --- |
| A1 | `R 0x710C = 0` (getSettings) | `0x710C` 56프레임 ([설정 블록](#설정-블록-getsettings)) |
| A2 | `W 0x710F = 0` (getSampling, writeNack으로 보냄) | `0x710F` 1프레임. 데이터 = [샘플레이트 번호](#샘플레이트-번호) |
| A3 | `R 0x7145 = 0` (classicVuCapability) | `0x7145` 1프레임 (totalFrameLen 1, curFrame 0). 하위 16비트 = 프로토콜 버전(1 이상), 비트 16·17이 모두 1이면 클래식 VU 바늘 지원, 비트 18 = 화면 상태 보고 지원. 비트 18이 1이면 웹앱이 `R 0x7146`(getScreenState)을 보냄 → `0x7147` 응답(데이터 0/1 = 화면 꺼짐/켜짐) |
| A4 | `R 0x7137 = 0` (peqPreviewState 읽기) | `0x7137` 3프레임 ([미리 듣기](#미리-듣기-peqpreviewstate)) |

**B. 기본 정보** (옛 E50 계열 공통 명령. DX9D가 답하는지 미확인)

`R 0x1201`(hardwareVersion) → `R 0x1202`(softwareVersion) → `R 0x1203`(deviceId) → `R 0x1204`(mcuEqEnableState) → `R 0x1206`(mcuEqCurrentConfig) → `R 0x1107`(sampling).
버전 응답은 데이터의 16진 숫자를 10진수로 읽어 100으로 나눕니다 (`0x0046` → "0.46"). `a`–`f`가 있으면 무효.

**C. PEQ 설정 읽기:** 연결 절차의 `agreementConfig`로 업로드가 이미 시작됐으면 건너뛰고, 아니면 `W 0x1120 = 1`을 다시 보냅니다.

- **호환성 확인:** 공식 웹앱은 올바른 56워드 설정 블록을 받기 전에는 제어 명령을 보내지 않고 화면을 잠급니다 ("확인이 끝날 때까지 제어 명령을 보내지 않습니다"). 8초 안에 못 받으면 "Web 제어를 지금 쓸 수 없음"을 띄우고 `R 0x710C`를 다시 보냅니다 (설정 프레임이 계속 오는 동안은 최대 30초까지 기다림).
- **dacctl의 순서** (`init_requests`, `take_requests`):
  1. `W 0x1101 = 2` → 100 ms → `W 0x1120 = 1`(장치가 PEQ 업로드를 시작) → 100 ms.
  2. `R 0x710C`: 첫 `0x710C` 프레임을 1초까지 기다리고 1번 더 보냅니다. 56프레임은 이어서 모읍니다.
  3. `W 0x710F = 0`: 응답을 기다리지 않습니다 (dacctl은 샘플레이트를 쓰지 않음).
  4. 그때까지 업로드 프레임이 하나도 오지 않았으면 `W 0x1120 = 1`을 다시 보내고 첫 `0x1106` 프레임을 2초까지 기다립니다 (공식 앱의 C).
  - 2번의 첫 프레임이 와야 3·4번이 나갑니다. 설정 블록에 답하지 않는 장치(지원하지 않는 펌웨어)에는 더 보내지 않습니다.
  - A3, A4, B는 보내지 않습니다 (dacctl이 쓰는 정보가 아님. A4 미리 듣기 상태는 [미해결](#미해결-항목)).
  - 업로드 프레임(`0x1106`)과 설정 프레임(`0x710C`)은 명령 번호로 나눠 모읍니다.
  - 올바른 설정 블록을 받기 전에는 어떤 쓰기도 거부합니다 (`NotReady`). 받은 블록이 공식 검사에 맞지 않으면 경고를 한 번 띄웁니다.

### 샘플레이트 번호

`getSampling` 응답과 설정 블록 워드 27의 값입니다.

| 번호 | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 | 12 | 13 | 14 | 15 | 16 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Hz | 없음 | 44100 | 48000 | 88200 | 96000 | 176400 | 192000 | 352800 | 384000 | 705600 | 768000 | 2822400 | 5644800 | 11289600 | 22579200 | 45158400 | 49152000 |

768000보다 크면 공식 웹앱은 DSD로 표시합니다.

## 설정 블록 (getSettings)

`R 0x710C`에 장치가 `0x710C` 프레임 56개로 답합니다 (totalFrameLen 56). 프레임마다 데이터 4바이트가 워드 하나입니다.

- **curFrame:** 공식 웹앱은 0 ~ 55와 1 ~ 56 두 방식을 모두 받습니다 (첫 프레임의 curFrame이 0이 아니면 1부터 센다고 봄). 빠진 프레임이 있으면 버립니다.
- **검사:** 공식 웹앱은 아래를 모두 만족할 때만 받아들입니다. 워드 0 ∈ {0, 1}, 워드 10 ∈ {0, 1}, 워드 11 < 8, 워드 12 < 11, 워드 9 ≤ 198, 워드 32 ∈ {0, 1}, 워드 54 ∈ {0, 1}, 워드 55 ≤ 9.
- 전원이 꺼진 블록(워드 0 = 0)은 장치를 깨우는 중이면 무시합니다.

| 워드 | 내용 | 값 |
| --- | --- | --- |
| 0 | 전원 | 0 대기, 1 켜짐 |
| 1 – 8 | 미사용 (공식 웹앱이 읽지 않음) | |
| 9 | 볼륨 (감쇠 단계 수) | [볼륨](#볼륨) |
| 10 | 음소거 | 0/1 |
| 11 | 입력 | [입력 표](#입력과-출력) 번호 |
| 12 | 출력 | [출력 표](#입력과-출력) 번호 |
| 13 | 헤드폰 게인 | 0 Low, 1 High |
| 14 | 홈 화면 | 0 Normal, 1 VU, 2 FFT |
| 15 | 테마 | [테마 표](#표시-설정) 번호 |
| 16 | 전원 트리거 | 0 Signal, 1 12V, 2 Off |
| 17 | 채널 밸런스 | 부호 있는 32비트, −95 ~ 95 (0.1 dB 단위, 5 단위) |
| 18 | 미사용 | |
| 19 | 변환 모드 | 0 Preamp, 1 DAC |
| 20 | 블루투스 | 0 끔, 1 켬 |
| 21 | 블루투스 aptX | 0/1 |
| 22 | 리모컨 | 0 끔, 1 켬 |
| 23 | 노브 짧게 누르기 기능 | [버튼 기능 표](#버튼-기능) 번호 |
| 24 | UAC | 0 UAC 1.0, 1 UAC 2.0 |
| 25 | 화면 밝기 | 0 Low, 1 Medium, 2 High, 3 Auto |
| 26 | 장치 언어 | 0 English, 1 中文 |
| 27 | 샘플레이트 | [번호](#샘플레이트-번호) |
| 28 | 입력 전환 방식 | 0 Auto, 1 Manual |
| 29 | IIS 위상 | 0 Standard, 1 Inverted |
| 30 | 입력 옵션 | 비트마스크 (비트 n = 입력 n이 전환 목록에 있음) |
| 31 | 출력 옵션 | 비트마스크 (비트 n = 출력 n) |
| 32 | 볼륨 단계 | 0 = 0.5 dB, 1 = 1 dB |
| 33 | 극성 | 0 Standard, 1 Inverted |
| 34 | 볼륨 기억 | 0 Follow Input, 1 Follow Output, 2 Off |
| 35 | PEQ 기억 | 0 Follow Input, 1 Follow Output, 2 Off |
| 36 | IIS DSD 채널 | 0 Standard, 1 Swap |
| 37 | DSD MUTE (IIS) | 0 Off, 1 Active high, 2 Active low |
| 38 | Classic VU 0 dB 레벨 | 0 +4 dBu, 1 +10 dBu |
| 39 | VU Bar (레벨 미터) | 0 Off, 1 All on, 2 Normal, 3 FFT |
| 40 | 리모컨 버튼 A 기능 | [버튼 기능 표](#버튼-기능) 번호 |
| 41 | 리모컨 버튼 B 기능 | 같음 |
| 42 | 크로스피드 종류 | 0 convolution, 1 simple, 2 off |
| 43 | 크로스피드 convolution 선택 | 0 Small Room, 1 Studio Room |
| 44 | 크로스피드 simple 선택 | 0 Improved, 1 Default, 2 ChuMoy, 3 JanMeier |
| 45 | XMOS 버전 | 16진 숫자를 10진수로 읽어 ÷100 (`0x0102` → "1.02") |
| 46 | MCU 펌웨어 버전 | 같음. 공식 웹앱이 "펌웨어 버전"으로 보여 줌 (V0.46 = `0x46`, 추정) |
| 47 | 블루투스 버전 | 같음 |
| 48 | VU 스타일 | 0 Classic, 1 Blue |
| 49 | 화면 (Screen) | 0 Normal, 1 Inverted |
| 50 | 트리거 출력 상태 | 0/1 (읽기만. 공식 화면에 없음) |
| 51 | 앰비언트 조명 (LED) | 0 Low, 1 Medium, 2 High, 3 Off |
| 52 | 미사용 | |
| 53 | DSD 바이패스 | 0/1 |
| 54 | PEQ 켬 | 0/1 |
| 55 | 선택된 PEQ 설정 번호 | 0 ~ 9 |

## 장치가 먼저 보내는 프레임

공식 웹앱은 요청하지 않은 프레임도 명령 번호로 받아 상태를 고칩니다. 장치에서 노브·리모컨으로 바꾼 값, 쓰기의 결과로 오는 것으로 보입니다 (추정, 실기기 미확인).

| 명령 | 데이터 |
| --- | --- |
| `0x7101` powerOn | 0 대기, 1 켜짐 |
| `0x7102` volume | 감쇠 단계 수 ([볼륨](#볼륨)) |
| `0x7103` mute | 0/1 |
| `0x711E` volumeStep | 0/1. 바뀌면 마지막 볼륨 값을 새 단계로 다시 해석 |
| 그 밖의 설정 명령 | 아래 [설정 필드](#설정-필드)의 값. 범위 밖이면 무시 |
| `0x7132` peqState | 0/1 |
| `0x710F` getSampling | 샘플레이트 번호 |
| `0x7130` vuData | 2프레임(curFrame 0 ~ 1 또는 1 ~ 2). 워드를 리틀 엔디언 바이트로 풀어 부호 있는 16비트 4개: 왼쪽, 오른쪽, 왼쪽 피크, 오른쪽 피크 (dB, −60 ~ 0) |
| `0x7131` fftData | 15프레임(curFrame 0 ~ 14). 60바이트를 부호 있는 8비트로: 왼쪽 30밴드, 오른쪽 30밴드 (dB) |
| `0x7144` classicVuPointer | 하위 16비트 왼쪽 %, 상위 16비트 오른쪽 % (210 이하) |
| `0x7147` reportScreenState | totalFrameLen 1, curFrame 0. 0 화면 꺼짐, 1 켜짐 |
| `0x1106` upload | PEQ 설정 업로드 ([PEQ 읽기](#읽기-업로드)) |

- VU·FFT 프레임이 언제, 얼마나 자주 오는지는 미확인입니다. dacctl은 이 프레임을 무시하되, 응답 짝짓기를 방해하지 않게 명령 번호로 거릅니다.

## 설정 필드

공식 웹앱의 DX9 Discrete 화면에 있는 모든 설정입니다. 쓰기는 모두 `W <명령> = <값>`입니다.
공식 웹앱은 장치 전원이 켜져 있고 설정 블록을 받은 뒤에만 보내며, 보낸 뒤 응답을 기다리지 않습니다.

"dacctl" 칸: **구현** L2에서 노출, **보류** 이번에는 노출하지 않음 (모든 TOPPING 모델 공통 결정 포함, [노출하지 않는 설정](#노출하지-않는-설정)), **금지** 보내지 않음.

### 음량과 출력

| 설정 (공식 영어 이름) | 명령 | 값 | 워드 | `SettingId` | dacctl |
| --- | --- | --- | --- | --- | --- |
| 볼륨 (DX9 Discrete volume) | `0x7102` | 감쇠 단계 수 ([볼륨](#볼륨)) | 9 | `Volume` (기존) | 보류 |
| 음소거 (Mute) | `0x7103` | 0/1 | 10 | `Mute` (기존) | 보류 |
| 게인 (Gain) | `0x7117` (headphoneGain) | 0 Low, 1 High | 13 | `Gain` (기존) | 구현 |
| 채널 밸런스 (Channel balance) | `0x7116` | −95 ~ 95, 5 단위 (0.1 dB, 즉 ±9.5 dB, 0.5 dB 단계). 음수 = 왼쪽("L x.x dB"). 음수는 32비트 2의 보수 (`−30` → `FF FF FF E2`) | 17 | `Balance` (기존), 범위 −95 ~ 95 / 5, `Unit::DB_TENTHS` | 구현 |
| 극성 (Polarity) | `0x711D` | 0 Standard, 1 Inverted | 33 | `Polarity` (기존) | 구현 |
| 볼륨 단계 (Volume Step) | `0x711E` | 0 = 0.5 dB, 1 = 1 dB | 32 | `VolumeStep` (제안) | 보류 |
| 변환 모드 (Conversion mode) | `0x710E` (lineMode) | 0 Preamp, 1 DAC | 19 | `LineOutMode` (제안) | **보류** ([안전](#안전-수칙)) |
| 출력 (Output) | `0x7105` | [출력 표](#입력과-출력) 번호 | 12 | `Output` (기존) | 보류 |
| 출력 옵션 (Output options) | `0x711C` | 비트마스크 1 ~ 2047, 최소 한 개. 현재 출력이 빠지면 공식 웹앱은 남은 첫 출력으로 바꿈 | 31 | — (여러 선택 컨트롤 필요) | 보류 |
| 크로스피드 (Crossfeed) | `0x712B` 종류, `0x712C` convolution, `0x712D` simple | [크로스피드](#크로스피드) | 42 – 44 | `Crossfeed` (기존) | 구현 |
| DSD 바이패스 (DSD bypass) | `0x713F` | 0/1 | 53 | `DsdBypass` (제안) | **보류** (뜻 미확인) |

### 입력

| 설정 (공식 영어 이름) | 명령 | 값 | 워드 | `SettingId` | dacctl |
| --- | --- | --- | --- | --- | --- |
| 입력 소스 (Input source) | `0x7104` | [입력 표](#입력과-출력) 번호 | 11 | `Input` (기존) | 구현 |
| 입력 전환 방식 (Input switching mode) | `0x711A` (inputMode) | 0 Auto, 1 Manual | 28 | `InputSwitchMode` (제안) | 보류 |
| 입력 옵션 (Input options) | `0x711B` | 비트마스크 1 ~ 255, 최소 한 개 | 30 | — (여러 선택 컨트롤 필요) | 보류 |
| UAC | `0x7109` | 0 UAC 1.0, 1 UAC 2.0 | 24 | — | **금지** (USB 재열거) |
| 블루투스 모드 (Bluetooth mode) | `0x7106` (audioBluetooth) | 0 Off, 1 On | 20 | `BluetoothInput` (제안) | 보류 |
| 블루투스 aptX (Bluetooth aptX) | `0x7107` | 0/1. 블루투스가 꺼져 있으면 공식 화면에서 비활성 | 21 | `BluetoothAptx` (제안) | 보류 |
| IIS 위상 (IIS phase) | `0x7128` | 0 Standard, 1 Inverted | 29 | `I2sPhase` (제안) | 보류 |
| IIS DSD 채널 (IIS DSD channel) | `0x7129` | 0 Standard, 1 Swap | 36 | `I2sDsdChannel` (제안) | 보류 |
| DSD MUTE | `0x712A` | 0 Off, 1 Active high, 2 Active low | 37 | `I2sDsdMute` (제안) | 보류 |

### 표시 설정

| 설정 (공식 영어 이름) | 명령 | 값 | 워드 | `SettingId` | dacctl |
| --- | --- | --- | --- | --- | --- |
| 테마 (Theme) | `0x7114` | 0 Aurora, 1 Orange, 2 Peru, 3 Bean Green, 4 Dark Khaki, 5 Rose Brown, 6 Blue, 7 Fantasy Purple, 8 White | 15 | `ThemeColor` (기존) | 구현 |
| 홈 화면 (Home screen) | `0x7113` (homePage) | 0 Normal, 1 VU, 2 FFT | 14 | `HomeScreen` (기존) | 구현 |
| 언어 (Language) | `0x7119` | 0 English, 1 中文 | 26 | `DeviceLanguage` (기존) | 구현 |
| 화면 밝기 (Screen Brightness) | `0x710A` | 0 Low, 1 Medium, 2 High, 3 Auto | 25 | `ScreenBrightness` (기존) | 구현 |
| VU 스타일 (VU style) | `0x713A` | 0 Classic, 1 Blue | 48 | `VuMeterStyle` (제안) | 보류 |
| Classic VU 0dB 레벨 (Classic VU 0dB Level) | `0x711F` (vuMeterLevel) | 0 +4 dBu, 1 +10 dBu | 38 | `VuMeterReference` (제안) | 보류 |
| VU Bar | `0x7120` (vuMode) | 0 Off, 1 All on, 2 Normal, 3 FFT | 39 | `LevelMeter` (제안) | 보류 |
| 화면 (Screen) | `0x713B` (screenMode) | 0 Normal, 1 Inverted (중국어 화면은 "置换", 바꿈) | 49 | `ScreenSwap` (제안, 뜻 미확인) | 보류 |
| 앰비언트 조명 (Ambient light) | `0x7127` (ledBrightness) | 0 Low, 1 Medium, 2 High, 3 Off | 51 | `AmbientLight` (기존) | 구현 |

### 고급 설정

| 설정 (공식 영어 이름) | 명령 | 값 | 워드 | `SettingId` | dacctl |
| --- | --- | --- | --- | --- | --- |
| 전원 트리거 (Power Trigger) | `0x7115` | 0 Signal, 1 12V, 2 Off | 16 | `PowerTrigger` (제안) | 보류 |
| 볼륨 기억 (Volume Memory) | `0x7121` | 0 Follow Input, 1 Follow Output, 2 Off | 34 | `VolumeMemory` (제안) | 보류 |
| PEQ 기억 (PEQ Memory) | `0x7122` | 같음 | 35 | `EqMemory` (제안) | 보류 |
| 리모컨 (Remote) | `0x7108` | 0/1 | 22 | `RemoteControl` (제안) | 보류 |
| 노브 짧게 누르기 기능 (Knob Short-Press Function) | `0x7118` (multifunctionKey) | [버튼 기능 표](#버튼-기능) | 23 | `KnobFunction` (제안) | 보류 |
| 버튼 A (Button A) | `0x7123` | 같음. 리모컨이 꺼져 있으면 공식 화면에서 비활성 | 40 | `RemoteButtonA` (제안) | 보류 |
| 버튼 B (Button B) | `0x7124` | 같음 | 41 | `RemoteButtonB` (제안) | 보류 |
| 공장 초기화 (Factory Reset) | `0x710B` | 1 = PEQ 설정까지, 0 = 그 밖의 설정만 | — | — | **금지** |

### 전원과 장면

| 설정 (공식 영어 이름) | 명령 | 값 | `SettingId` | dacctl |
| --- | --- | --- | --- | --- |
| 전원 / 대기 (Power on / Put DX9 Discrete in standby) | `0x7101` | 1 켬, 0 대기. 켤 때 공식 웹앱은 250, 800, 1600, 3000 ms 뒤에 getSettings를 다시 보냄 | — | **금지** (전원 끄기) |
| 장면 불러오기 C1 / C2 (Recall scene) | `0x7111` / `0x7112` = 0 | 공식 웹앱은 보낸 뒤 장치가 5초 안에 끊겼다가 45초 안에 다시 붙는 것을 대비함 (장면에 UAC 모드 등이 들어 있어 USB 재열거 가능, 추정) | — | **금지** |
| 장면 저장 C1 / C2 (Save scene) | `0x7135` / `0x7136` = 0 | 현재 설정을 장면에 저장(전원·음소거 제외). 플래시 쓰기 | — | **보류** (명시적 저장만, dacctl은 보내지 않음) |

### 볼륨

- 장치 값은 **현재 볼륨 단계로 센 감쇠 단계 수**입니다. 0 = 0 dB.
  - 0.5 dB 단계(워드 32 = 0): 0 ~ 198 → 0 ~ −99 dB.
  - 1 dB 단계(워드 32 = 1): 0 ~ 99 → 0 ~ −99 dB.
- 공식 웹앱은 내부에서 0.5 dB 단위 값 `raw`(0 = −99 dB, 198 = 0 dB, dB = −(198 − raw) × 0.5)를 씁니다.
  보낼 때 `round((198 − raw) / 단계)`(단계 = 1 또는 2), 받을 때 `raw = 198 − 값 × 단계`. 1 dB 단계에서 `raw`가 홀수면 1을 더합니다 (0.5 dB 큰 쪽으로).
- 공식 웹앱은 볼륨 쓰기를 50 ms 간격 이상으로 묶어 마지막 값만 보냅니다.
- 변환 모드가 DAC이고 출력이 라인(`line_all`, `line_rca`, `line_xlr`)이면 공식 화면은 볼륨을 잠급니다 ("DAC" 표시). 전원이 꺼져 있어도 잠급니다.
- 예: −30.0 dB, 0.5 dB 단계 → `W 0x7102 = 60` (`22 33 20 01 01 71 02 00 00 00 3C 00 00 66 77 00`). 1 dB 단계면 `= 30`.
- **dacctl:** 노출하지 않습니다 (모든 TOPPING 모델 공통 보류, [노출하지 않는 설정](#노출하지-않는-설정)). 나중에 노출한다면 0.1 dB 단위 −990 ~ 0, 5 단위(`Unit::DB_TENTHS`)로 두고 1 dB 단계일 때는 공식 웹앱처럼 맞춰 보내며, 볼륨 단계를 모르면 쓰지 않습니다.

### 입력과 출력

| 번호 | 입력 (`0x7104`) | 공식 이름 | dacctl 이름 |
| --- | --- | --- | --- |
| 0 | `usb` | USB | USB |
| 1 | `opt1` | Optical1 | Optical 1 |
| 2 | `opt2` | Optical2 | Optical 2 |
| 3 | `coax1` | Coaxial1 | Coaxial 1 |
| 4 | `coax2` | Coaxial2 | Coaxial 2 |
| 5 | `aes` | AES | AES |
| 6 | `iis` | IIS | IIS |
| 7 | `bt` | Bluetooth | Bluetooth |

한국어 화면: USB 오디오, 광 1, 광 2, 동축 1, 동축 2, AES 입력, IIS 입력, 블루투스 (`core-text.ts`. 키는 D900과 같음: `usb`, `optical_1`, `optical_2`, `coaxial_1`, `coaxial_2`, `aes`, `iis`, `bluetooth`).

| 번호 | 출력 (`0x7105`) | 공식 이름 |
| --- | --- | --- |
| 0 | `all` | All |
| 1 | `line_all` | All line outputs |
| 2 | `pre_all` | All preamp outputs |
| 3 | `hp_all` | All headphone outputs |
| 4 | `line_rca` | Line RCA |
| 5 | `line_xlr` | Line XLR |
| 6 | `pre_rca` | Preamp RCA |
| 7 | `pre_xlr` | Preamp XLR |
| 8 | `hp_635` | Headphone 6.35 |
| 9 | `hp_44` | Headphone 4.4 |
| 10 | `hp_xlr4` | Headphone XLR-4 |

- 공식 화면의 개요 패널은 입력·출력 옵션(전환 목록)에 없는 입력·출력 버튼을 비활성으로 둡니다 (설정 패널의 목록은 막지 않음).
  **dacctl은 입력 옵션 마스크(워드 30, 장치가 보내는 `0x711B`)에 없는 입력 쓰기를 거부합니다** (`NotAllowed`. 그런 입력을 골랐을 때의 장치 동작은 미확인).
- 공식 웹앱의 기본 출력 옵션은 `all`, `line_all`, `pre_all`, `hp_all`입니다 (설정 블록 전의 화면 기본값, 장치 사실 아님).

### 크로스피드

공식 화면은 세 명령을 하나의 목록으로 보여 줍니다. 고르면 종류를 먼저, 그다음 선택 값을 보냅니다.

| 공식 목록 | 보내는 프레임 | dacctl `crossfeed` 값 |
| --- | --- | --- |
| OFF | `W 0x712B = 2` | 0 |
| C1: Small Room | `W 0x712B = 0` → `W 0x712C = 0` | 1 |
| C2: Studio Room | `W 0x712B = 0` → `W 0x712C = 1` | 2 |
| S1: Improved | `W 0x712B = 1` → `W 0x712D = 0` | 3 |
| S2: Default | `W 0x712B = 1` → `W 0x712D = 1` | 4 |
| S3: ChuMoy | `W 0x712B = 1` → `W 0x712D = 2` | 5 |
| S4: JanMeier | `W 0x712B = 1` → `W 0x712D = 3` | 6 |

- 크로스피드는 44.1 kHz와 48 kHz에서만 동작합니다 (공식 문구 "Crossfeed is temporarily inactive; only 44.1 kHz and 48 kHz are supported"). 다른 샘플레이트에서도 공식 웹앱은 보내고 안내만 띄웁니다.

### 버튼 기능

노브(`0x7118`), 리모컨 버튼 A(`0x7123`)·B(`0x7124`)가 같은 표를 씁니다.

| 번호 | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 공식 이름 | Mute | Input select | Output select | Gain | Home select | Brightness | Dim screen | On/Off trigger | PEQ | PEQ configuration | Crossfeed type | Crossfeed configuration |

### 메뉴 이름 표

공식 Android 앱은 없어서 장치 화면 메뉴(제품 페이지 그림)를 함께 적습니다. dacctl 칸: 구현한 설정은 코어의 영어 이름 / 웹앱의 한국어(굵게), 나머지는 제안입니다.

| 공식 웹 (영어) | 공식 웹 (한국어) | 장치 화면 메뉴 | dacctl (영어 / 한국어) |
| --- | --- | --- | --- |
| DX9 Discrete volume | DX9 Discrete 볼륨 | (볼륨 숫자) | Volume / 볼륨 |
| Gain | 게인 | Gain | **Headphone Gain / 헤드폰 게인** |
| Channel balance | 채널 밸런스 | Channel balance | **Channel Balance / 채널 밸런스** |
| Polarity | 극성 | Polarity | **Polarity / 극성** (Standard → 정상, Inverted → 반전) |
| Volume Step | 볼륨 단계 | — | Volume Step / 볼륨 단계 |
| Conversion mode (Preamp / DAC) | 변환 모드 (프리앰프 / DAC) | — | Line Output Mode / 라인 출력 모드 |
| Output | 출력 | Output select | Output / 출력 |
| Output options | 출력 옵션 | Output option | — |
| Crossfeed | 크로스피드 | Crossfeed (DSP config) | **Crossfeed / 크로스피드** |
| DSD bypass | DSD 바이패스 | DSD bypass | DSD Bypass / DSD 바이패스 |
| Input source | 입력 소스 | Input select | **Input / 입력** |
| Input switching mode | 입력 전환 방식 | — | Input Switching / 입력 전환 방식 |
| Input options | 입력 옵션 | Input option | — |
| UAC | UAC | UAC | — (금지) |
| Bluetooth mode | Bluetooth 모드 | Bluetooth | Bluetooth / 블루투스 |
| Bluetooth aptX | Bluetooth aptX | Bluetooth aptX | Bluetooth aptX / 블루투스 aptX |
| IIS phase | IIS 위상 | IIS phase | I2S Phase / I2S 위상 |
| IIS DSD channel | IIS DSD 채널 | IIS DSD channel | I2S DSD Channel / I2S DSD 채널 |
| DSD MUTE | DSD MUTE | DSD MUTE | I2S DSD Mute / I2S DSD 음소거 |
| Theme | 테마 | — | **Theme / 장치 테마 색상** |
| Home screen | 홈 화면 | — | **Home Screen / 기본 화면** (Normal, VU Meter, Spectrum) |
| Language | 언어 | Language | **Language / 장치 언어** |
| Screen Brightness | 화면 밝기 | — | **Screen Brightness / 화면 밝기** |
| VU style | VU 스타일 | — | VU Meter Style / VU 미터 스타일 |
| Classic VU 0dB Level | Classic VU 0dB 레벨 | Classic VU 0dB | VU Meter Reference / VU 미터 기준 레벨 |
| VU Bar | VU Bar | Level meter | Level Meter / 레벨 미터 |
| Screen (Normal / Inverted) | 화면 (보통 / 반전) | Screen | Screen Swap / 화면 바꿈 (뜻 미확인) |
| Ambient light | 앰비언트 조명 | LED | **Ambient Light / 앰비언트 조명** |
| Power Trigger | 전원 트리거 | On/Off trigger | Power Trigger / 전원 트리거 |
| Volume Memory | 볼륨 메모리 | Vol memory | Volume Memory / 볼륨 기억 |
| PEQ Memory | PEQ 메모리 | PEQ memory | EQ Memory / EQ 기억 |
| Remote | 원격 | Remote | Remote Control / 리모컨 |
| Knob Short-Press Function | 노브 짧게 누르기 기능 | Knob press | Knob Function / 노브 기능 |
| Button A / Button B | 버튼 A / 버튼 B | Button A / Button B | Remote Button A / B / 리모컨 버튼 A / B |
| PEQ configuration | PEQ 설정 | PEQ config | **PEQ Config / EQ 프리셋** (EQ1 – EQ10) |
| (PEQ 켬/끔) | — | PEQ | **PEQ / EQ** |
| Factory Reset | 공장 초기화 | Factory reset | — (금지) |

## `SettingId`

L2에서 쓰는 id는 모두 이미 있는 것입니다: `EqEnabled`(`0x7132`), `EqPreset`(`0x110E`, [PEQ](#peq)), `Input`, `Gain`, `Balance`, `Polarity`,
`Crossfeed`, `HomeScreen`, `ScreenBrightness`, `AmbientLight`, `ThemeColor`, `DeviceLanguage`. 이번에는 새 id를 더하지 않았습니다.

보류한 설정을 나중에 노출할 때 쓸 수 있는 id 제안입니다 (아직 코어에 없음). 제조사와 상관없는 뜻으로 정했습니다.

| `SettingId` (키) | 영어 이름 | 한국어 | 종류 | 뜻 |
| --- | --- | --- | --- | --- |
| `VolumeStep` (`volume_step`) | Volume Step | 볼륨 단계 | Choice: 0.5 dB / 1 dB | 노브 한 칸의 볼륨 변화 |
| `InputSwitchMode` (`input_switch_mode`) | Input Switching | 입력 전환 방식 | Choice: Auto / Manual | 신호 감지로 입력을 자동 전환할지 |
| `BluetoothInput` (`bluetooth_input`) | Bluetooth | 블루투스 | Toggle | 블루투스 수신(입력) 켬 |
| `BluetoothAptx` (`bluetooth_aptx`) | Bluetooth aptX | 블루투스 aptX | Toggle | aptX 코덱 허용 |
| `I2sPhase` (`i2s_phase`) | I2S Phase | I2S 위상 | Choice: Standard / Inverted | I2S(IIS) 입력의 위상 |
| `I2sDsdChannel` (`i2s_dsd_channel`) | I2S DSD Channel | I2S DSD 채널 | Choice: Standard / Swap | I2S DSD 좌우 채널 배치 |
| `I2sDsdMute` (`i2s_dsd_mute`) | I2S DSD Mute | I2S DSD 음소거 | Choice: Off / Active high / Active low | I2S DSD 음소거 신호의 극성 |
| `VuMeterStyle` (`vu_meter_style`) | VU Meter Style | VU 미터 스타일 | Choice (모델별) | VU 미터 그림 |
| `VuMeterReference` (`vu_meter_reference`) | VU Meter Reference | VU 미터 기준 레벨 | Choice (모델별) | VU 미터 0 dB에 해당하는 출력 레벨 |
| `LevelMeter` (`level_meter`) | Level Meter | 레벨 미터 | Choice (모델별) | 화면의 레벨 막대 표시 방식 |
| `ScreenSwap` (`screen_swap`) | Screen Swap | 화면 바꿈 | Toggle | 두 화면의 내용 바꿈 (뜻 미확인) |
| `PowerTrigger` (`power_trigger`) | Power Trigger | 전원 트리거 | Choice (모델별) | 12V 트리거로 전원을 켜고 끄는 조건 |
| `VolumeMemory` (`volume_memory`) | Volume Memory | 볼륨 기억 | Choice: Follow Input / Follow Output / Off | 볼륨을 입력별·출력별로 기억할지 |
| `EqMemory` (`eq_memory`) | EQ Memory | EQ 기억 | 같음 | EQ 선택을 입력별·출력별로 기억할지 |
| `RemoteControl` (`remote_control`) | Remote Control | 리모컨 | Toggle | 적외선 리모컨 받기 |
| `KnobFunction` (`knob_function`) | Knob Function | 노브 기능 | Choice (모델별) | 노브를 짧게 누를 때의 동작 |
| `RemoteButtonA` (`remote_button_a`) | Remote Button A | 리모컨 버튼 A | Choice (모델별) | 리모컨 버튼 A의 동작 |
| `RemoteButtonB` (`remote_button_b`) | Remote Button B | 리모컨 버튼 B | Choice (모델별) | 리모컨 버튼 B의 동작 |
| `LineOutMode` (`line_out_mode`) | Line Output Mode | 라인 출력 모드 | Choice (모델별) | 출력이 고정 레벨(DAC)인지 가변(프리앰프)인지. 기존 `DacMode`(DAC 칩 동작 방식)와 뜻이 다름 |
| `DsdBypass` (`dsd_bypass`) | DSD Bypass | DSD 바이패스 | Toggle | DSD를 DSP 없이 그대로 처리 (뜻 추정) |

## PEQ

### 개요

| 항목 | 값 | 출처 |
| --- | --- | --- |
| 설정(config) 수 | 최대 10 (슬롯 0 ~ 9). 최소 1개는 남아야 지울 수 있음 | 공식 웹앱 |
| 이름 | 장치에 저장 (설정마다 15바이트). 공식 웹앱의 이름 바꾸기는 출력 가능한 ASCII 14바이트까지 | 공식 웹앱 |
| 밴드 수 | 설정마다 `filterNum` 1 ~ 11 (0이면 11). 공식 웹앱은 DX9D 최대값을 11로 두고 새 설정을 11밴드로 만듦. 제품 페이지는 "Ten-Band" | 공식 웹앱 / 제품 페이지 (불일치, [미해결](#미해결-항목)) |
| 채널 | 좌우 따로 (밴드, 프리앰프, 채널 켬이 L/R 각각) | 공식 웹앱 |
| 필터 종류 | 1–5. 1은 피킹. 2–5의 뜻은 공식 앱 안에서 두 해석이 갈림 ([TOPPING HID](hid.md#필터-종류-번호-공식-peq-편집기로-확인)). 이 문서의 L1 판은 헤드룸 계산의 해석(2 로우 셸프, 3 하이 셸프, 4 로우 패스, 5 하이 패스)을 적었으나, dacctl은 공통 문서대로 다른 해석(2 로우 패스, 3 하이 패스, 4 로우 셸프, 5 하이 셸프)으로 보여 주고 피킹만 편집합니다 | 공식 웹앱 (미해결) |
| 주파수 | 20 ~ 20000 Hz, 1 Hz 단위 (반올림) | 공식 웹앱 |
| 게인 | −12 ~ +12 dB, 0.1 dB 단위 (`round(게인 × 10)`) | 공식 웹앱 |
| Q | 0.1 ~ 15, 0.0001 단위 (`round(Q × 10000)`). DX9D 쓰기 경로가 15로 자름 (공통 편집 화면은 20까지 받음) | 공식 웹앱 |
| 프리앰프 | −12 ~ +12 dB, 0.1 dB 단위. 선형 이득 값으로 보냄 ([프리앰프 표](#부록-프리앰프-표)) | 공식 웹앱 |
| 새 밴드 기본값 | 꺼짐, 피킹, 632 Hz, 0 dB, Q 0.707 | 공식 웹앱 |
| 동작 범위 | PCM 192 kHz/24bit까지 | 제품 페이지 |
| EQ 켬/끔 | `W 0x7132 = 0/1` (peqState). 상태는 설정 블록 워드 54 | 공식 웹앱 |
| 선택된 설정 | `W 0x110E = 슬롯` (switchMcuConfig). 상태는 설정 블록 워드 55 | 공식 웹앱 |
| 계수 | 장치가 계산 (호스트는 주파수·게인·Q를 보냄) | 공식 웹앱 |

### 설정 형식

PEQ 설정 하나는 32비트 워드 74개입니다 (업로드에서는 뒤에 0 워드 4개를 붙여 78개).

| 워드 | 내용 |
| --- | --- |
| 0 – 3 | 16바이트: 0 ~ 14 이름(UTF-8, `00`에서 끝), 15 `filterNum`. 워드 k = 바이트 4k \| 4k+1 ≪ 8 \| 4k+2 ≪ 16 \| 4k+3 ≪ 24 (리틀 엔디언으로 묶음). 이름이 비면 공식 웹앱은 "Config"로 표시 |
| 4 | 왼쪽 채널 켬 (하위 바이트 1 = 켬) |
| 5 | 왼쪽 프리앰프 (선형 이득) |
| 6 | 오른쪽 채널 켬 |
| 7 | 오른쪽 프리앰프 |
| 8 + 3t (t = 0 ~ 10) | 왼쪽 밴드 t: 첫 워드 = 바이트 0 켬(1), 바이트 1 필터 종류, 바이트 2 게인 × 10 (부호 있는 8비트), 바이트 3 = 0. 둘째 워드 = 주파수(Hz). 셋째 워드 = Q × 10000 |
| 41 + 3t (t = 0 ~ 10) | 오른쪽 밴드 t, 같은 형식 |
| 74 – 77 | 업로드에서만, 0 |

프리앰프 값을 읽을 때 공식 웹앱은 표와 정확히 같은 값을 찾고, 없으면 사이에 든 표 값의 dB로 내림합니다. `0x016A77E5`는 따로 −3 dB로 읽습니다 (장치 기본 설정에 있는 값으로 추정).

### 읽기 (업로드)

`W 0x1120 = 1`(agreementConfig)을 보내면 장치가 `0x1106`(upload) 프레임으로 모든 설정을 보냅니다.

| 프레임 | totalFrameLen | curFrame | 데이터 |
| --- | --- | --- | --- |
| 개수 | 2 | 0 | 설정 수 (0 ~ 10. 범위 밖이면 무시) |
| 메타 | 2 | 1 | 뜻 미확인 (DX9D 경로에서 쓰지 않음) |
| 설정 n의 워드 k | 78 | k (0 ~ 77) | 워드 값. 설정마다 78프레임씩 차례로 |

- 공식 웹앱의 DX9D 수집 규칙: 개수 프레임에서 새로 시작, 메타 프레임 다음에 `78 × 개수`개의 프레임이 curFrame 순서대로 와야 함. 순서가 어긋나면 모두 버림. 개수가 0이면 메타 프레임에서 끝.
- 마지막 설정의 78번째 프레임을 받으면 바로 반영하고, 10초 안에 끝나지 않으면 실패로 처리합니다. 받은 설정 수가 이미 알던 수보다 적으면(지우는 중이 아니면) 버립니다.
- 선택된 슬롯과 켬 상태는 업로드가 아니라 설정 블록(워드 55, 54)에서 읽습니다.
- **dacctl:** 공통 수집기(`peq::ConfigUpload`)를 그대로 씁니다. 공식 DX9D 수집기보다 너그러워서(개수 99까지, 메타 프레임 없이도 받음, 빠진 프레임이 있는 설정만 "모름"으로 둠) 바꾸지 않았습니다.
  메타 프레임(공통 수집기는 "쓰고 있는 번호"로 읽음)은 쓰지 않고, 쓰고 있는 설정은 설정 블록 워드 55와 장치가 보내는 `0x1206`에서 정합니다.

### 쓰기: 값 하나씩 (라이브 명령)

밴드와 프리앰프 값은 명령 번호에 주소를 넣은 `W` 프레임으로 씁니다. 현재 선택된 설정에 들어갑니다.

| 명령 | 내용 | 데이터 |
| --- | --- | --- |
| `0x9000 \| 밴드 ≪ 8 \| p` (밴드 1 ~ 11 → `0x9101` ~ `0x9B0A`) | p = 1 왼쪽 종류, 2 왼쪽 주파수, 3 왼쪽 게인, 4 왼쪽 Q, 5 왼쪽 켬, 6 ~ 10 오른쪽 같은 순서 | 종류 1 ~ 5, 주파수 Hz, 게인 × 10 (32비트 2의 보수), Q × 10000, 켬 0/1 |
| `0x9C01` | 왼쪽 프리앰프 | 선형 이득 ([표](#부록-프리앰프-표)) |
| `0x9C02` | 왼쪽 채널 켬 | 0/1 |
| `0x9C03` | 오른쪽 프리앰프 | 선형 이득 |
| `0x9C04` | 오른쪽 채널 켬 | 0/1 |

- 공식 웹앱의 값 하나 쓰기(밴드 편집): 고른 채널(L, R 또는 둘 다)마다 그 값을 쓰고, 켬(p = 5/10)이 아닌 값이면 이어서 그 밴드의 켬 값을 다시 씁니다. 프리앰프도 값 다음에 채널 켬을 씁니다.
- 예 (shifted 배치): 밴드 1 왼쪽 1000 Hz `22 33 20 01 01 91 02 00 00 03 E8 00 00 66 77 00`, 게인 −3.5 dB `22 33 20 01 01 91 03 FF FF FF DD 00 00 66 77 00`, Q 1.41 `22 33 20 01 01 91 04 00 00 37 14 00 00 66 77 00`, 왼쪽 프리앰프 −3.0 dB `22 33 20 01 01 9C 01 01 6A 77 C4 00 00 66 77 00`.

### 쓰기: 설정 전체 ("장치에 저장")

공식 웹앱의 DX9D `savePeqConfigToDevice`(편집기의 저장, 커뮤니티 프리셋을 장치 설정에 덮어쓰기)는 아래 순서입니다. 별도의 저장 명령은 없습니다.

1. 저장할 슬롯이 현재 슬롯과 다르면 `W 0x110E = 슬롯` → 60 ms.
2. `0x9C01`(왼쪽 프리앰프) → `0x9C02`(왼쪽 켬) → `0x9C03`(오른쪽 프리앰프) → `0x9C04`(오른쪽 켬).
3. 밴드 1 ~ 11마다 왼쪽 종류·주파수·게인·Q·켬, 오른쪽 종류·주파수·게인·Q·켬 (`0x9101` … `0x910A`, `0x9201` … `0x9B0A`). 밴드 명령 20개마다 10 ms 쉼. 모두 114프레임.
   값은 보내기 전에 자름: 종류 1 ~ 5(내림), 주파수 20 ~ 20000(반올림), 게인 −12 ~ +12, Q 0.1 ~ 15.
4. 20 ms → 30 ms.
5. 좌우가 다르고 L/R 마스크를 알면 `W 0x1112 = 마스크 | 1 ≪ 슬롯`(eqUi, 그 슬롯을 L/R 따로 모드로) → 35 ms. DX9D가 이 마스크를 보고하는지는 미확인 ([L/R](#lr-따로-모드)).

커뮤니티 프리셋을 적용할 때 공식 웹앱은 (새로 만들 때) 설정 만들기 → 위 전체 쓰기 → 이름 바꾸기 → 그 슬롯 선택 → 업로드로 다시 읽기 순서로 합니다. 덮어쓸 때는 전체 쓰기 → 선택 → 다시 읽기.

**dacctl의 Apply:** 지금 쓰고 있는 설정에 2–4번을 보냅니다. 슬롯이 같으므로 1번(`0x110E`)은 없고, 5번(`0x1112`)은 보내지 않습니다 (좌우를 같게 씀).
114프레임, 모두 writeNack `01 01`, 응답을 기다리지 않음. 쉼: 밴드 값 20개마다(전체에서 24, 44, 64, 84, 104번째 프레임 뒤) 10 ms, 마지막 프레임 뒤 50 ms (4번의 20 ms + 30 ms).
프레임은 공통 `peq::runtime_writes`(DX5 II와 같은 값과 순서)가 만들고, DX9D 파일이 쉼만 공식 DX9D 쓰기처럼 바꿉니다. Apply 뒤 다시 읽지 않습니다 (공식 앱의 덮어쓰기는 다시 읽음).
PEQ가 꺼져 있어도 Apply를 받습니다 (공식 DX9D 저장 경로는 PEQ 스위치를 보지 않음).

### 슬롯 선택과 켬/끔

- **슬롯 선택** (EQ가 켜져 있을 때): `W 0x110E = 슬롯` → 240 ms → `R 0x1206`(mcuEqCurrentConfig) → `R 0x1204`(mcuEqEnableState) → 120 ms.
- **켬:** 켜면서 슬롯이 현재와 다르면 `W 0x110E = 슬롯` → 60 ms. 그다음 `W 0x7132 = 1`. 끄기는 `W 0x7132 = 0`.
  공식 웹앱은 250 ms 뒤 `R 0x710C`로 설정 블록을 다시 읽어 워드 54를 확인합니다 (1.6초 안).
- 공식 빠른 메뉴는 "Off"와 설정 이름들을 보여 주고, 버튼에는 `EQ<슬롯 + 1>`을 표시합니다.
- **dacctl:** `eq_preset`(EQ1 – EQ10)은 슬롯 선택 순서 그대로(240 ms, `R 0x1206`, `R 0x1204`, 120 ms) 보냅니다. 장치에 없는 번호는 거부합니다.
  `eq_enabled`는 `W 0x7132`(250 ms) → `R 0x710C`(응답을 기다리지 않음)로, 공식 앱의 확인 읽기를 따릅니다. 켤 때 슬롯을 바꾸지 않습니다 (지금 설정으로 켬).
  장치가 보내는 `0x1206`은 쓰고 있는 설정, `0x1204`의 비트 0과 `0x7132`는 PEQ 스위치로 반영합니다.

### 만들기, 지우기, 이름 바꾸기

| 동작 | 프레임 | 뒤 처리 |
| --- | --- | --- |
| 만들기 (10개 미만일 때) | `W 0x110B`(downloadSingleConfig) 74프레임: totalFrameLen 74, curFrame 0 ~ 73, 데이터 = [설정 형식](#설정-형식)의 워드. 10프레임마다 20 ms, 끝나고 120 ms | 장치가 끝에 추가 (번호 = 이전 개수). 다시 읽어 개수와 이름 확인 → `W 0x110E = 새 번호` → 120 ms. 새 설정은 현재 설정을 복사하거나 11밴드 기본값 |
| 지우기 (2개 이상일 때) | `W 0x110A = 슬롯`(deleteConfig) → 140 ms → `W 0x1120 = 1` | 다시 읽은 개수가 하나 줄었는지 확인 |
| 이름 바꾸기 | `W 0x110C = 슬롯`(renameConfigIndex) → 50 ms → `W 0x110D`(renameConfigName) 4프레임: totalFrameLen 4, curFrame 0 ~ 3 → 80 ms | 다시 읽어 확인 |

- 이름 프레임: 출력 가능한 ASCII만 남기고 14바이트로 자른 이름을 16바이트(나머지 0)에 넣고, 4바이트씩 워드로 묶습니다. 워드 = b0 \| b1 ≪ 8 \| b2 ≪ 16 \| b3 ≪ 24 이고 프레임에는 빅 엔디언으로 들어가므로, 프레임 데이터 바이트는 글자 순서가 4개씩 뒤집힙니다. 예: "Rock" → 첫 프레임 데이터 `6B 63 6F 52`.

### 미리 듣기 (peqPreviewState)

공식 웹앱의 "미리 듣기"(클라우드·커뮤니티 프리셋을 저장하지 않고 들어 보기)는 `0x7137` 3프레임으로 장치에 임시 상태를 알립니다.

| 프레임 (totalFrameLen 3) | 데이터 |
| --- | --- |
| curFrame 0 | 켬 ≪ 24 \| 출처 ≪ 16 \| 미리 듣기 전 슬롯 ≪ 8 (없으면 255). 출처: 0 none, 1 cloud, 2 audition |
| curFrame 1 | 출처 id 해시 (켰을 때만, FNV-1a 32비트) |
| curFrame 2 | 설정 해시 (켰을 때만, FNV-1a 32비트) |

- 켜기: 3프레임 쓰기 → 60 ms → [전체 쓰기](#쓰기-설정-전체-장치에-저장)(슬롯 바꾸지 않음) → 3프레임 다시 → 40 ms → `R 0x7137`.
- 끄기: 켬 = 0, 출처 none, 이전 슬롯으로 3프레임 → 40 ms → `R 0x7137` → 필요하면 `W 0x110E = 슬롯` → 90 ms.
- 장치는 `R 0x7137`에 같은 3프레임으로 답합니다. 미리 듣기 중의 밴드 쓰기는 저장되지 않는 것으로 추정합니다 (미리 듣기의 목적).
- dacctl은 미리 듣기 프레임을 쓰지도 읽지도 않습니다 (`0x7137` 쓰기 금지). 공식 웹앱이 미리 듣기를 켠 채 남긴 장치에서 dacctl이 저장하면 어떻게 되는지는 미확인입니다 ([미해결](#미해결-항목)).

### L/R 따로 모드

- 장치는 밴드·프리앰프·채널 켬을 좌우 따로 저장합니다. 공식 웹앱은 슬롯마다 "L/R 함께(LR) / 따로(SEPARATE)" 비트 마스크(`0x1112`, eqUi)를 두지만, DX9D가 이 마스크를 보고하는지는 미확인입니다.
- dacctl의 EQ 모델(`Eq`)은 채널이 하나이므로 좌우에 같은 값을 씁니다. 읽은 설정의 좌우가 다르면(또는 한쪽이 꺼져 있으면) EQ를 보여 주지 않고 경고를 한 번 띄우며, Apply를 거부합니다 (오른쪽 값을 잃지 않게).

### 플래시에 저장되는 쓰기 (추정)

| 쓰기 | 저장 | 근거 |
| --- | --- | --- |
| 밴드·프리앰프 값 (`0x9xxx`, 미리 듣기가 아닐 때) | 저장으로 추정 | 공식 웹앱이 이 쓰기만으로 "장치에 저장"을 끝내고, 다시 읽어 확인함 |
| 만들기 `0x110B`, 지우기 `0x110A`, 이름 `0x110C`/`0x110D` | 저장 | 장치의 설정 목록이 바뀜 |
| 슬롯 선택 `0x110E`, 켬 `0x7132` | 저장으로 추정 (PEQ 기억 설정에 따라 입력·출력별) | 설정 블록에 남음 |
| 장면 저장 `0x7135`/`0x7136`, 공장 초기화 `0x710B` | 저장 | 문구 |

dacctl은 밴드·프리앰프 값을 **Apply를 누를 때만** [전체 쓰기](#쓰기-설정-전체-장치에-저장) 순서로 보냅니다. 드래그 중에 값 하나씩 보내지 않습니다 (공식 편집기가 실시간으로 보내는지는 편집기 번들이 없어 미확인).

### dacctl의 EQ

DX5 II와 같은 공통 코드(`peq.rs`)를 씁니다 ([TOPPING HID](hid.md#필터-종류-번호-공식-peq-편집기로-확인), [DX5 II](dx5-ii.md#peq)).

- **`EqSpec`:** 밴드 11칸, 주파수 20 ~ 20000 / 1 Hz, 게인 −12 ~ 12 / 0.1 dB, Q 0.1 ~ **15** / 0.0001 (DX9D 쓰기 경로의 한계), 프리앰프 −12 ~ 0 / 0.1 dB.
  양수 프리앰프는 쓰지 않습니다 (공식 표가 +7.8 dB부터 한 칸 어긋나고 클리핑 위험, DX5 II와 같음).
- **밴드 수:** 장치가 설정에 적은 `filterNum`을 따릅니다. DX5 II처럼 11밴드 설정만 보여 주고 편집합니다. 다른 수(제품 페이지의 10 등)면 이름만 보여 주고 경고합니다 ([미해결](#미해결-항목) 1번).
- **필터 종류:** 피킹만 고를 수 있고, 장치에서 읽은 2–5번 밴드는 종류를 그대로 쓰며 게인·주파수·Q만 바꿀 수 있습니다. 손대지 않은 꺼진 밴드는 그대로 씁니다 (`PeqConfig::with_eq`).
- **프리셋:** 장치가 슬롯 0 ~ 9를 저장하므로 `device_presets`(모두 편집 가능), 이름은 "EQ1" ~ "EQ10" (장치의 설정 이름은 보여 주지 않음).
- **read-modify-write:** 업로드로 읽은 설정에만 쓰고, 오른쪽 채널도 왼쪽과 같게 씁니다. 프리앰프는 [부록의 표](#부록-프리앰프-표)(공통 `PREAMP_TABLE`) 값입니다.
- 만들기·지우기·이름 바꾸기, 미리 듣기, `0x1112`는 보내지 않습니다.

## dacctl 구현

`crates/dacctl-core/src/devices/topping/dx9_discrete.rs` (`topping.dx9-discrete`, `verified: false`). 공통 프레임·여러 프레임 값·PEQ는 `hid.rs`, `peq.rs`를 씁니다.
시뮬레이터는 `apps/web/src/mocks/topping.ts`의 `MockDx9DiscreteLink`(시뮬레이션 DX5 II에 DX9D 설정 블록과 명령을 더한 것, 값은 지어낸 것)이고 `?demo=topping.dx9-discrete`로 엽니다.

| 설정 (`SettingId`) | 명령 | 워드 | dacctl 이름과 선택지 |
| --- | --- | --- | --- |
| `eq_enabled` | `0x7132` (+ `R 0x710C` 확인) | 54 | PEQ |
| `eq_preset` | `0x110E` (+ `R 0x1206`, `R 0x1204`) | 55 | PEQ Config: EQ1 – EQ10 |
| `input` | `0x7104` | 11 | Input: USB, Optical 1, Optical 2, Coaxial 1, Coaxial 2, AES, IIS, Bluetooth. 입력 옵션 마스크에 없는 입력은 거부 |
| `gain` | `0x7117` | 13 | Headphone Gain: Low, High |
| `balance` | `0x7116` | 17 | Channel Balance: −95 ~ 95, 5 단위 (0.1 dB) |
| `polarity` | `0x711D` | 33 | Polarity: Standard, Inverted |
| `crossfeed` | `0x712B` + `0x712C`/`0x712D` | 42 – 44 | Crossfeed: Off, C1 · Small Room, C2 · Studio Room, S1 · Improved, S2 · Default, S3 · ChuMoy, S4 · JanMeier ([크로스피드](#크로스피드)) |
| `home_screen` | `0x7113` | 14 | Home Screen: Normal, VU Meter, Spectrum |
| `screen_brightness` | `0x710A` | 25 | Screen Brightness: Low, Medium, High, Auto |
| `ambient_light` | `0x7127` | 51 | Ambient Light: Low, Medium, High, Off |
| `theme_color` | `0x7114` | 15 | Theme: Aurora, Orange, Peru, Bean Green, Dark Khaki, Rose Brown, Blue, Fantasy Purple, White |
| `device_language` | `0x7119` | 26 | Language: English, Chinese |

- 펌웨어 표시는 설정 블록 워드 46(MCU)입니다 (`0x46` → "0.46").
- 크로스피드 두 명령의 조합은 하나로 정해집니다: 종류 2 → Off, 종류 0 → C1/C2(워드 43), 종류 1 → S1–S4(워드 44). 장치가 어느 한 명령을 보내도 다시 계산합니다.

### 노출하지 않는 설정

이번 단계에서 일부러 뺀 것입니다 (메인 세션 결정, 모든 TOPPING 모델 공통 포함).

| 설정 | 이유 |
| --- | --- |
| 볼륨 (`0x7102`) | 값의 뜻이 볼륨 단계에 따라 바뀌고 DAC 모드 라인 출력에서는 잠김. 큰 값을 잘못 보낼 위험을 두지 않음 (공통) |
| 출력 고르기 (`0x7105`) | 고정 최대 레벨 출력이 켜질 수 있음 (공통) |
| 변환 모드 (`0x710E`, 프리앰프/DAC) | DAC 모드는 라인 출력을 최대 고정 레벨로 만들어 소리가 갑자기 커질 수 있음 (공통) |
| DSD 바이패스 (`0x713F`) | 뜻 미확인. 볼륨·DSP를 건너뛸 수 있음 |
| 장면 불러오기·저장 (`0x7111`, `0x7112`, `0x7135`, `0x7136`), 대기 (`0x7101`) | 금지 (USB 재열거 가능, 플래시, 전원) |
| 리모컨·노브 기능 (`0x7108`, `0x7118`, `0x7123`, `0x7124`) | 이번에는 보류 |
| 블루투스·aptX (`0x7106`, `0x7107`), I²S 옵션 (`0x7128`–`0x712A`) | 이번에는 보류 |
| VU 세부 (`0x713A`, `0x711F`, `0x7120`), 화면 (`0x713B`) | 이번에는 보류 |
| 전원 트리거 (`0x7115`), 볼륨·PEQ 기억 (`0x7121`, `0x7122`) | 이번에는 보류 |
| 입력·출력 옵션 마스크 (`0x711B`, `0x711C`), 입력 전환 방식 (`0x711A`), 볼륨 단계 (`0x711E`), 음소거 (`0x7103`) | 이번에는 보류 (마스크는 여러 선택 컨트롤도 필요) |
| UAC (`0x7109`), 공장 초기화 (`0x710B`), 펌웨어 (`0x712E`) | 금지 |

## 보내면 안 되는 명령

| 명령 | 이유 |
| --- | --- |
| `0x712E` firmwareUpdate | 펌웨어 업데이트. DX9D 펌웨어 쓰기는 공식 웹앱이 로컬 도우미 프로그램(`127.0.0.1`의 `dx9d-dfu/start` 등)으로 함. 절대 금지 |
| `0x710B` factoryReset | 공장 초기화 (값 1 = PEQ 설정까지 지움) |
| `0x7139` bluetoothClearPairing, `0x7138` bluetoothState | 블루투스 페어링. DX9D 화면은 쓰지 않음 |
| `0x7109` uacMode | UAC 1.0/2.0 전환. USB 장치가 다시 열거됨 |
| `0x7101` powerOn = 0 | 대기(전원 끄기). 켜기(= 1)도 dacctl에는 필요 없음 |
| `0x7111` / `0x7112` callC1 / callC2 | 장면 불러오기. 공식 웹앱이 연결이 끊겼다 다시 붙는 것을 대비함 |
| `0x7135` / `0x7136` saveC1 / saveC2 | 장면 저장 (플래시). 사용자가 명시적으로 저장할 때만, dacctl은 보내지 않음 |
| `0x1111` shutdownState | 세션 종료로 추정하지만 장치에서 하는 일을 모름 (모든 TOPPING 모델 공통, [TOPPING HID](hid.md#세션-연결-하트비트-연결-끊기)) |
| `0x7137` peqPreviewState 쓰기 | 공식 앱의 미리 듣기. dacctl은 쓰지 않음 |
| `0x7102` volume, `0x7105` outputType, `0x710E` lineMode, `0x713F` dsdBypass | 노출하지 않는 설정 ([아래](#노출하지-않는-설정)). 보내지 않음 |
| `0x7110` disableController, `0x7125`/`0x7126` executeRemoteA/BKey, `0x710D` pcmFilter, `0x713C` triggerOut, `0x713D` multifunctionDoubleKey, `0x713E` remoteMuteMode, `0x7140` pcmOptionMask, `0x7141` crossfeedOptionMask | DX9D 화면이 쓰지 않음 (명령 표에만 있음). 용도 미확인 |
| `0x7127`, `0x7128`, `0x7129`, `0x712A`, `0x713A`, `0x713B`, `0x713F` | DX9D에서는 각각 앰비언트 조명, IIS 위상, IIS DSD 채널, DSD MUTE, VU 스타일, 화면, DSD 바이패스. 같은 번호가 DX5 II(deviceName, spdifMode, crossfeedMemory, dcDetectSensitivity, dimScreenTimeout, dimScreenType, peqOptionMask)나 D900에서는 다른 뜻이므로 **DX9D 뜻으로만** 보냄 |
| `0x1106` upload에 값 쓰기, `0x9E01` configSwitch, `0x1206` 쓰기 | 다른 모델(D900, DX5 II)의 경로. DX9D 공식 경로에 없음 |
| `0x1112` eqUi | 공식 웹앱은 좌우가 다른 설정을 저장할 때만 보냄. dacctl은 좌우를 같게 쓰므로 보내지 않음 |
| 그 밖의 문서에 없는 명령 | 금지 |

## 타이밍과 견고성

- 공식 웹앱은 응답을 기다리거나 다시 보내지 않습니다. 대기열로 하나씩 보내고, 들어오는 프레임으로 상태를 고칩니다. 예외: 설정 블록이 8초 안에 오지 않으면 다시 요청, 전원을 켠 뒤 getSettings 4번, EQ 켬/끔 뒤 250 ms에 확인 읽기.
- 명령 사이 대기: 연결 100 ms × 2, 슬롯 선택 뒤 240 ms(선택) / 60 ms(켬·저장 전), 전체 쓰기 중 밴드 20개마다 10 ms, 만들기 10프레임마다 20 ms.
- **dacctl:**
  - 쓰기는 응답을 기다리지 않고, 보낸 값을 바로 상태로 둡니다 (DX5 II와 같음). 장치가 같은 명령으로 보내는 값은 그대로 반영합니다. 공식 목록 밖의 값(범위 밖 번호)은 무시합니다.
    쓰기 에코가 오는지와 늦은 에코가 새 값을 되돌리는지는 미확인입니다 ([안내서의 함정](../../adding-a-device.md#지금까지-만난-함정)).
  - 설정 블록의 56프레임(`hid::Words`, 0부터 또는 1부터, TL 56만), 업로드의 `78 × n`프레임(`peq::ConfigUpload`)을 명령 번호로 모읍니다. 빠지면 사이드바의 다시 읽기로 다시 받습니다.
  - 하트비트는 `Driver::keepalive`(5초)로 보냅니다. 연결 끊기 명령은 보내지 않습니다.
  - 장치가 대기에서 켜지면(`0x7101` = 1) 다음 요청 뒤에 `R 0x710C`와 `W 0x710F`를 다시 보냅니다. 대기 중에는 쓰기를 거부합니다.

## 안전 수칙

L2 구현이 지키는 것입니다 (코어 테스트 `never_sends_forbidden_commands`가 금지 명령을 확인). 실기기가 없어 모델은 `verified: false`입니다.

- **공식 웹앱이 보내는 프레임만** 보냅니다. 위 [보내면 안 되는 명령](#보내면-안-되는-명령)은 보내지 않습니다: 펌웨어, 공장 초기화, 블루투스 페어링, UAC·USB 모드 전환, 대기(전원), 장면 불러오기.
- **읽은 뒤 쓰기.** 올바른 설정 블록을 받기 전에는 아무 설정도 쓰지 않습니다 (공식 웹앱도 같음). PEQ는 업로드로 현재 설정을 읽은 뒤에만 씁니다.
- **플래시 쓰기는 명시적 Apply에서만:** PEQ 전체 쓰기. 만들기·지우기·이름 바꾸기, 장면 저장은 보내지 않습니다.
- **계산 값은 범위를 검사:** 게인 ±12 dB, Q 0.1 ~ 15, 주파수 20 ~ 20000, 프리앰프 −12 ~ 0 dB (표 범위), 밸런스 ±95 (5 단위). 범위 밖이면 보내지 않습니다.
- **소리 크기가 튈 수 있는 설정은 보류:** 변환 모드를 DAC로 바꾸면 라인 출력이 고정(최대) 레벨이 되어, 뒤에 파워 앰프가 있으면 매우 크게 날 수 있습니다 (추정: 공식 화면은 DAC 모드에서 라인 출력의 볼륨을 잠그고 "DAC"로 표시). DSD 바이패스도 볼륨·DSP를 건너뛰는지 확인될 때까지 보류합니다.
- 처음 실기기로 시험할 때는 소리와 무관하고 되돌리기 쉬운 설정(테마, 화면 밝기, 앰비언트 조명)부터 합니다.

## 미해결 항목

1. **PEQ 밴드 수:** 제품 페이지는 10밴드, 공식 웹앱은 설정마다 `filterNum` 1 ~ 11을 받고 새 설정을 11밴드로 만듦. 장치의 기본 설정이 보고하는 `filterNum`과 11번째 밴드가 실제로 동작하는지.
   dacctl은 11밴드 설정만 편집하므로, 장치 설정이 10밴드라고 보고하면 PEQ는 읽기만 됩니다 (경고). 그러면 그 경우를 받도록 바꿔야 합니다.
2. **product string:** 실제 USB product string과 serialNumber가 비어 있는지.
3. **하트비트:** 응답이 있는지, 보내지 않으면 장치가 어떻게 되는지 (연결 표시가 꺼지는지, 상태 보고를 멈추는지).
4. **`shutdownState`(`0x1111`):** 세션만 끝내는지, 전원을 끄는지.
5. **쓰기 에코:** 설정을 쓰면 장치가 같은 명령 프레임으로 새 값을 보내는지.
6. **기본 정보 읽기**(`0x1201` ~ `0x1207`, `0x1107`): DX9D가 답하는지.
7. **플래시 저장:** `0x9xxx` 값 쓰기가 전원을 껐다 켜도 남는지, 슬롯 선택·켬이 남는지. 미리 듣기 중의 쓰기가 남지 않는지.
8. **`0x1112` L/R 마스크:** DX9D가 보고하는지, 장치 동작에 영향이 있는지.
9. **업로드 메타 프레임**(totalFrameLen 2, curFrame 1)의 뜻.
10. **화면(Screen) Normal/Inverted**(`0x713B`)가 두 화면을 바꾸는 것인지 뒤집는 것인지.
11. **DSD 바이패스**(`0x713F`)의 정확한 동작 (볼륨·PEQ·크로스피드를 건너뛰는지).
12. **VU·FFT 프레임**(`0x7130`, `0x7131`, `0x7144`)이 저절로 오는지, 얼마나 자주 오는지.
13. **설정 블록 curFrame**이 0부터인지 1부터인지 (공식 웹앱은 둘 다 받음).
14. **공식 PEQ 편집기:** 편집 중에 값 하나씩 실시간으로 보내는지 (편집기 경로 `/peq`의 번들을 받지 못함).
15. **미리 듣기 상태에서의 저장:** 공식 웹앱이 미리 듣기(`0x7137`)를 켠 채 남긴 장치에 dacctl이 Apply하면 저장되는지, 임시값으로 남는지.
16. **필터 종류 번호 2–5** ([TOPPING HID](hid.md#필터-종류-번호-공식-peq-편집기로-확인)).
17. **입력 옵션 밖의 입력:** 전환 목록에 없는 입력을 `0x7104`로 고르면 장치가 어떻게 하는지 (dacctl은 거부).

## 부록: 프리앰프 표

공식 웹앱은 프리앰프 dB를 −12 ~ +12로 자르고 `round(|dB| × 10)`번째 표 값을 보냅니다 (`0x9C01`/`0x9C03`, 설정 형식의 워드 5/7). `0x02000000` = 0 dB(×1.0)입니다.
값은 `round(2²⁵ × 10^(dB/20))`에 가깝지만 같지 않고, 표에 중복이 있어 일부 값은 이름보다 0.1 dB 작습니다: +7.8 ~ +12.0 dB, −4.9 dB, −10.4 ~ −12.0 dB.
공식 웹앱과 같은 바이트를 보내려면 이 표를 그대로 씁니다. 다시 읽으면 중복된 값은 앞 칸으로 읽힙니다 (+7.8 → +7.7, −4.9 → −4.8, −10.4 → −10.3).

양수 (0.0 ~ +12.0 dB):

| dB | +0.0 | +0.1 | +0.2 | +0.3 | +0.4 | +0.5 | +0.6 | +0.7 | +0.8 | +0.9 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| +0 | `02000000` | `0205EDAE` | `020BECED` | `0211FE21` | `02182129` | `021E5668` | `02249E23` | `022AF859` | `02316590` | `0237E5A7` |
| +1 | `023E7924` | `02452007` | `024BDAB5` | `0252A94F` | `02598C19` | `02608355` | `02678F25` | `026EAFEE` | `0275E5AF` | `027D30F0` |
| +2 | `028491F2` | `028C0895` | `0293955F` | `029B3892` | `02A2F273` | `02ABA12B` | `02B2AB25` | `02BAAA9F` | `02C2C1B1` | `02CAF0BF` |
| +3 | `02D3380C` | `02DB97DD` | `02E41094` | `02ECA276` | `02F54DA4` | `02FC1615` | `0306F177` | `030FEAA2` | `0318FE69` | `03222D2F` |
| +4 | `032B7718` | `0334DC87` | `033E5DE1` | `0347FB48` | `0351B541` | `035B8C32` | `0365801B` | `036F91A3` | `0379C0EB` | `03840E7B` |
| +5 | `038E7A95` | `0399057D` | `03A3AFB7` | `03AE79AA` | `03B96377` | `03C46DA4` | `03CF9873` | `03DAE46C` | `03E651F3` | `03F1E14B` |
| +6 | `03FD92FB` | `04096744` | `04155E8D` | `0421797C` | `042DB834` | `043A1B3A` | `0446A2F4` | `04534FC6` | `04602235` | `046D1AA8` |
| +7 | `047A39A3` | `04877F6B` | `0494EC84` | `04A28177` | `04B03EA7` | `04BE249A` | `04CC33B5` | `04DA6CA0` | `04DA6CA0` | `04E8CF7C` |
| +8 | `04F75D35` | `050615EB` | `0514FA48` | `05240AD0` | `0533480A` | `0542B25B` | `05524A8C` | `056210BE` | `057205DD` | `05822A2C` |
| +9 | `05927E73` | `05A302F7` | `05B3B8A1` | `05C49FB6` | `05D5B8FD` | `05E704DD` | `05F883FD` | `060A3704` | `061C1E9A` | `062E3B25` |
| +10 | `06408D6D` | `065315F8` | `0665D590` | `0678CC9A` | `068BFBDF` | `069F6427` | `06B305D9` | `06C6E1BD` | `06DAF87A` | `06EF4ADB` |
| +11 | `0703D966` | `0718A4E3` | `072DAE1C` | `0742F598` | `07587C41` | `076E429E` | `07844998` | `079A91B8` | `07B11C08` | `07C7E931` |
| +12 | `07DEF9DB` | | | | | | | | | |

음수 (−0.0 ~ −12.0 dB):

| dB | −0.0 | −0.1 | −0.2 | −0.3 | −0.4 | −0.5 | −0.6 | −0.7 | −0.8 | −0.9 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| −0 | `02000000` | `01FA239E` | `01F45868` | `01EE9E1B` | `01E8F4B6` | `01E35BD5` | `01DDD377` | `01D85B39` | `01D2F2F9` | `01CD9AB6` |
| −1 | `01C851EB` | `01C318B9` | `01BDEEDC` | `01B8D413` | `01B3C85C` | `01AECB53` | `01A9DCD7` | `01A4FCE7` | `01A02B40` | `019B67C2` |
| −2 | `0196B228` | `01920A52` | `018D703F` | `0188E38A` | `01846434` | `017FF21B` | `017B8CFB` | `017734B5` | `0172E924` | `016EAA4B` |
| −3 | `016A77C4` | `0166518F` | `0162378A` | `015E2995` | `015A276B` | `0156310D` | `0152465A` | `014E670E` | `014A9329` | `0146CA68` |
| −4 | `01430CCB` | `013F5A10` | `013BB256` | `0138151A` | `0134829C` | `0130FA9C` | `012D7CD4` | `012A0967` | `01269FF0` | `01269FF0` |
| −5 | `011FEB28` | `011C9F72` | `01195D4E` | `011624DD` | `0112F5BA` | `010FD007` | `010CB380` | `0109A027` | `010695B7` | `01039431` |
| −6 | `01009B95` | `00FDAB9F` | `00FAC42E` | `00F7E564` | `00F50EFD` | `00F240D9` | `00EF7AF6` | `00ECBD33` | `00EA0770` | `00E75989` |
| −7 | `00E4B3A2` | `00E21576` | `00DF7EE4` | `00DCF00E` | `00DA6890` | `00D7E889` | `00D56FDA` | `00D2FE60` | `00D0941C` | `00CE30EC` |
| −8 | `00CBD4AE` | `00C97F62` | `00C730E7` | `00C4E91C` | `00C2A821` | `00C06DB5` | `00BE39D5` | `00BC0C62` | `00B9E55C` | `00B7C47E` |
| −9 | `00B5AA0C` | `00B395A2` | `00B18761` | `00AF7F27` | `00AD7CF5` | `00AB8088` | `00A98A00` | `00A7991B` | `00A5ADFB` | `00A3C87D` |
| −10 | `00A1E881` | `00A00E06` | `009E390C` | `009C6972` | `009C6972` | `009A9F16` | `0098D9F9` | `009719F7` | `00955F35` | `0093A98E` |
| −11 | `0091F8C2` | `00904D12` | `008EA63B` | `008D041C` | `008B66F9` | `0089CE6C` | `00883A96` | `0086AB58` | `008520AF` | `00839A9D` |
| −12 | `00821900` | | | | | | | | | |

같은 표를 DX5 II도 씁니다 (공식 웹앱 모듈 24729, [TOPPING HID](hid.md#프리앰프-값)). dacctl은 음수 쪽(공통 `peq::PREAMP_TABLE`)만 씁니다.

## 실기기 확인 기록

없음.
