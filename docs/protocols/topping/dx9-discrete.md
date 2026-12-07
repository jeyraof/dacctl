# TOPPING DX9 Discrete

데스크톱 DAC·헤드폰 앰프. 16바이트 프레임의 배치, 프로토콜 종류 바이트, 여러 프레임 값의 규칙은 [TOPPING HID](hid.md)를 따릅니다.
이 문서는 DX9 Discrete가 쓰는 명령, 값, 순서와 이 모델만의 규칙을 다룹니다.

> 동작을 사실관계(바이트 표, 순서, 규칙)로 기술합니다. 제조사 코드나 바이너리는 저장소에 넣지 않습니다.
> 실기기가 없어 **모든 내용이 공식 웹앱 정적 분석 기준이며 실기기 미확인**입니다. 모델은 `verified: false`로 둡니다.
> 공식 코드가 기준입니다. 이 문서의 예전 판과 다른 곳은 공식 코드를 따라 고쳤습니다 ([예전 판에서 고친 것](#예전-판에서-고친-것)).

## 요약

| 항목 | 값 |
| --- | --- |
| 전송 | USB HID, 리포트 ID 없음(WebHID `sendReport(0, …)`), 입력·출력 각 16바이트. 프레임은 "shifted-frame" 배치 ([TOPPING HID](hid.md)) |
| 식별 정보 | VID `0x152A` / PID `0x8750` (E50 II, DX5 II, DX1 II, D900과 같음). product string으로 구분: 정규화한 이름에 `DX9D` 또는 `DX9DISCRETE`가 들어 있으면 DX9 Discrete. 실제 product string은 미확인 |
| 공식 앱 프로필 | `dx9d` (명령 표는 DX9 Discrete 전용. 같은 명령 번호를 DX5 II·D900은 다른 뜻으로 씀) |
| 세션 | 연결: `0x1101` = 2 → `0x1120` = 1, 모두 보내기만. 하트비트 `0x7134` = 1을 5초마다. 연결 끊기: `0x1111` = 1 |
| 설정 읽기 | `0x710C` 한 번에 56워드(56프레임) 설정 블록. 올바른 블록이 오기 전에는 아무것도 쓰지 않음 |
| PEQ | 장치에 설정(config) 최대 10개, 이름도 장치에 저장. 설정마다 밴드 수 1–11, 좌우 채널 따로. 공식 PEQ 편집기는 앞의 10밴드까지 보여 줌 |
| 최소 펌웨어 | V0.46 (TOPPING 다운로드 페이지, 2026-08-06 날짜) |
| 단계 | **L2 구현 (Unverified)** (2026-12-08): 공식 홈 화면의 기능 전부(공장 초기화·펌웨어 빼고)와 PEQ 이름 바꾸기·만들기, 밴드 수가 11이 아닌 설정 편집, 필터 종류 5가지. 시뮬레이터 `?demo=topping.dx9-discrete` ([dacctl 구현](#dacctl-구현)) |

## 출처와 검증 상태

| 출처 | 내용 | 신뢰도 |
| --- | --- | --- |
| TOPPING Home WEB 공식 웹앱 (https://home.toppingaudio.com, 빌드 `azkria2TtBhpB5E-6bgIZ`, 2026-12-07·08 분석) | 장치 프로필, 명령 표, 프레임 생성·해석, 연결·하트비트·연결 끊기, 설정 블록 해석, 홈 화면(순서·탭·조건), 설정 쓰기, 볼륨·전원·장면, PEQ 읽기·쓰기·만들기·지우기·이름 바꾸기·미리 듣기, PEQ 편집기, 번역 문구 | 높음 (정적 분석, 실행하지 않음) |
| TOPPING 제품 페이지 https://www.toppingaudio.com/product-item/dx9-discrete (2026-12-07) | 10밴드 PEQ, PEQ는 PCM 192 kHz/24bit까지, 입력 8종, 출력(PRE·LINE OUT XLR/RCA, 헤드폰 6.35/4.4/XLR4), 12V 트리거, 장치 화면 메뉴 그림 | 제품 페이지 |
| TOPPING 다운로드 페이지 (2026-08-06 날짜, 메인 세션 확인) | 공식 웹앱 지원 모델과 최소 펌웨어 V0.46 | 제품 페이지 |
| 제품 사진 | 제품 페이지의 비교 이미지 http://upload.toppingaudio.com/contents/2025/01/ef/q1GZQIp7sGjjJO3zI960LDv6GOzKbasXM7kR9ucH.webp 의 은색 DX9 Discrete를 잘라 배경을 투명하게 함 (`apps/web/src/assets/devices/topping/dx9-discrete.webp`) | — |
| 실기기 테스트 | 없음 | — |

### 인용 표기

공식 번들을 prettier로 정리한 사본의 `청크:줄`입니다 (저장소 밖, 메인 세션의 분석용 사본). 청크 이름은 앞 네 글자로 줄입니다.

| 약칭 | 청크 | 이 모델에 쓰는 모듈 |
| --- | --- | --- |
| `1h15` | `1h15zbw-4eofh.js` | 99532 프로필(`dx9d` 1020–1072), 11010 DX9D 명령 표(1420–1501), 59170 프레임, 50212 공통 명령, 24729 PEQ 설정 형식·프리앰프 표·DX9D 업로드 수집기(1979–2199) |
| `3er7` | `3er7i7q7qs1tw.js` | 45998 설정 블록·값 표·보고 해석(3843–4338), 41719 이름 정리(3904–3934), 26162 DX9D PEQ 쓰기(4340–4449), 18873 이름 만들기(4674–4688), 79381 큰 스토어(연결 8216–8233, 프레임 분배 8336–8590, PEQ 컨트롤러 `nH` 8855–9122), 68167 DX9D 설정 상태와 쓰기(13850–14377) |
| `2xrl` | `2xrl8warxlfch.js` | 33235 홈 화면: `ra` 16977–17080, 볼륨 패널 `n1` 15578–15925, 장면 `n7` 16852–16918, 장치 정보 `re` 16919–16945, 설정 탭 `n9` 16125–16424, `n8` 16426–16850 |
| `06qg` | `06qgdiyomrj0c.js` | DX9D 상단 바 `ts` 2449–2760 |
| `1-w_` | `1-w_-6xack09z.js` | 88176 HID 전송: 연결 `eP` 1016–1050, 연결 끊기 `eH` 1051–1077, 보내기 `eL` 1078–1105 |
| `editor` | `1wiyw18q651v2.js` (`/peq`·`/device/peq` PEQ 편집기, 정리본 `editor.js`) | 밴드 수 `tL` 2952, 슬롯 `tP` 2958, 빈 밴드 `tF` 3003, 보이는 밴드 `tT` 3020, 종류 `tH`/`tB` 3035–3062, 좌우 비교 `tQ` 3075, 저장 합치기 `t7` 3284, 밴드 더하기 `o3` 6011 |

사본 위치: `topping-base/pretty/`(번들), `dx1-parity/pretty/editor.js`(편집기). 번역 문구는 `3ouun5bgtybqb.js`의 모듈 9229(en), 4780(ko)를 풀어 확인했습니다.

## 전송 계층

- 공식 웹앱은 장치 선택 창에 `{ vendorId: 0x152A }` 하나만 넣고, 고른 장치 중 usage page `0x01`(Generic Desktop) 컬렉션에 16바이트 입력·출력 리포트가 있는 것만 받습니다 (usage page `0x0C`는 제외).
- 보내기: `sendReport(0, 16바이트)`. DX9 Discrete 프로필은 shifted-frame 배치이고 CRC 자리는 항상 `00 00`입니다 (`1h15:1023`). 배치는 [TOPPING HID](hid.md).
- 받기: 입력 리포트를 두 배치(shifted, full) 모두 해석합니다 ([TOPPING HID](hid.md)). 응답을 요청과 짝짓지 않고, 들어온 프레임의 명령 번호로 상태를 고칩니다 (`3er7:8336–8590`).
- 모든 보내기는 한 줄 대기열로 하나씩 나갑니다. `sendReport`가 2.5초 안에 끝나지 않으면 공식 웹앱은 연결이 끊긴 것으로 처리합니다 (`1-w_:1078–1105`).
- 프로토콜 종류: 프로필 기본이 writeNack(`0x20`)이고, 설정 상태의 보내기 함수는 `0x710C`(설정 읽기)와 `0x7146`(화면 상태)만 readNack(`0x10`)으로 보냅니다 (`3er7:8222–8225`). 연결 때의 읽기와 PEQ 읽기도 readNack입니다.

이 문서의 프레임 표기: `W` = writeNack(`0x20`), `R` = readNack(`0x10`). 따로 적지 않으면 totalFrameLen = 1, curFrame = 1입니다 (공식 웹앱의 기본값).
예: `W 0x7117 = 1`은 shifted 배치로 `22 33 20 01 01 71 17 00 00 00 01 00 00 66 77 00`입니다.

## 식별

- **USB:** VID `0x152A`, PID `0x8750`. PID가 E50 II·DX5 II·DX1 II·D900과 같아서 product string으로만 구분합니다 (공식 웹앱 모듈 16748: `pidDX9D` = `pidE50II` = `0x8750`).
- **공식 웹앱의 규칙** (모두 같은 결과):
  - 장치 프로필 선택: product string을 NFKC 정규화, 대문자, `Ⅱ`/`ⅱ` → `II`, 공백·`-`·`_` 제거한 뒤 `DX9D` 또는 `DX9DISCRETE`를 포함하면 `dx9d` (`1h15:1022`).
  - 모델 코드: 영숫자가 아닌 문자를 모두 지운 이름으로 같은 검사. 판별 순서는 DX1 II(`DX1II`/`DX12`) → E50 II → DX5 II(`DX5II`/`DX52`/`DX5`) → DX9D → D900 → ….
  - 다른 곳에서는 소문자로 바꾸고 공백·`.`·`_`·`-`를 지운 이름이 `(topping)?dx9(discrete|d)`와 정확히 같으면 `dx9d`.
- **실제 product string:** 미확인. 위 규칙으로 보아 `DX9 Discrete`, `TOPPING DX9 Discrete`, `DX9D` 같은 형태로 추정합니다.
- **dacctl:** `product_names`는 `["DX9D", "DX9DISCRETE"]`이고, [TOPPING HID](hid.md#모델-식별)의 규칙대로 포함 여부로 맞춥니다. "TOPPING DX9"(Discrete 아님)는 맞지 않습니다.
- 공식 웹앱은 WebHID `serialNumber`가 비어 있을 때만, 연결 순서 전에 장치를 따로 열어 `R 0x7133`(`dx9dUsbSerial`)으로 시리얼을 읽고(최대 16프레임, 1.8초) 닫습니다 (`1h15:250–253`, `1h15:415–430`). 장치 기억용이라 dacctl은 보내지 않습니다.

## 세션

### 연결 (공식 웹앱)

| 순서 | 프레임 | 대기 | 출처 |
| --- | --- | --- | --- |
| 1 | (다른 장치가 열려 있으면 그 장치에 연결 끊기 명령, 닫기, 120 ms) 닫기 → 80 ms → 열기 → 120 ms | | `1-w_:1016–1025` |
| 2 | `W 0x1101 = 2` (`connectState`) | 100 ms | `1h15:1025–1031` |
| 3 | `W 0x1120 = 1` (`agreementConfig`). 장치가 PEQ 설정을 올려 보냄([업로드](#읽기-업로드)) | 100 ms | `1h15:1032–1038` |
| 4 | 하트비트 자동 시작 (첫 번째는 5초 뒤) | | `1-w_:1049`, `1h15:1040–1054` |
| 5 | 스토어의 DX9D 분기: 묶음 A, B, C를 같은 대기열에 넣음 (아래) | | `3er7:8216–8233` |

- 2·3번은 `sendReport`가 끝나는 것만 기다리고 **응답을 기다리지 않습니다** (`1-w_:1048`, `1-w_:1078–1105`).
- **묶음 A** (앞 보내기가 끝나면 다음): `R 0x710C` → `W 0x710F` → `R 0x7145`(classicVuCapability) → `R 0x7137`(PEQ 미리 듣기 상태). `0x7145`의 답에 비트 18이 있으면 `R 0x7146` (`3er7:8226–8232`, `3er7:8343–8358`).
- **묶음 B** `requestBasicInfo`: `R 0x1201` → `R 0x1202` → `R 0x1203` → `R 0x1204` → `R 0x1206` → `R 0x1107` (`3er7:11074–11118`).
- **묶음 C:** 그때 PEQ 업로드가 이미 진행 중이 아니면 `W 0x1120 = 1` (`refreshPeqConfigs`, `3er7:8218`, `3er7:8233`, `3er7:8897–8907`).
- 세 묶음은 같은 HID 대기열에 번갈아 들어가므로 묶음 사이 순서는 고정이 아닙니다. 모두 보내기만 합니다.
- **호환성 확인:** 보내기 함수를 등록할 때 8초 타이머가 시작되고, 올바른 56워드 블록이 오기 전에는 화면 전체를 잠급니다("Checking firmware compatibility", "…확인이 끝날 때까지 제어 명령을 보내지 않습니다"). 8초 안에 블록이 없으면 "unknown"("Web control is currently unavailable")으로 바꾸고 `R 0x710C`를 다시 보내며, 블록이 올 때까지 8초마다 되풀이합니다. 마지막 설정 프레임이 3초 안에 왔고 시작에서 30초가 지나지 않았으면 다시 보내지 않고 기다립니다 (`3er7:13970–13979`). "Check again"도 같은 읽기를 보냅니다 (`3er7:14088–14095`). 펌웨어 버전은 보지 않습니다.

### 연결 (dacctl)

공식 앱처럼 **모든 요청을 보내기만 하고**, 값은 어느 프레임이 가져오든 반영합니다 (`hid::Sequence`, [TOPPING HID](hid.md#응답과-짝짓기)).

| 순서 | 프레임 | 대기 | 비고 |
| --- | --- | --- | --- |
| 1 | `W 0x1101 = 2` | 100 ms | `init_requests` |
| 2 | `W 0x1120 = 1` | 100 ms | 이후 `take_requests`가 하나씩 내줌 |
| 3 | `R 0x710C` | — | 묶음 A의 1번 |
| 4 | `W 0x710F = 0` | — | 묶음 A의 2번 |
| 5 | 업로드 프레임이 하나도 오지 않았고 진행 중도 아니면 `W 0x1120 = 1` | — | 묶음 C (판단은 이 차례가 왔을 때) |

- **보내지 않는 것:** 묶음 A의 `R 0x7145`·`R 0x7137`(·`R 0x7146`), 묶음 B 전부, `R 0x7133`. 답이 dacctl이 보여 주지 않는 기능(장치 화면 흉내와 화면 꺼짐 표시, PEQ 미리 듣기)에만 쓰이거나 설정 블록과 겹칩니다(`0x1204`·`0x1206`은 워드 54·55, 버전은 워드 45–47). [노출하지 않는 것](#노출하지-않는-것).
- **8초 다시 읽기:** 코어에는 시계가 없어서 하트비트(5초)를 셉니다. 올바른 블록이 오기 전에는 **두 번째 하트비트마다**(약 10초) `R 0x710C`를 다시 보내고, 바로 앞 하트비트 뒤에 설정 프레임이 왔으면 6번째 하트비트(약 30초)까지는 기다립니다 (`RECHECK_TICKS`, `RECHECK_EXTEND_TICKS`). 하트비트인지는 `take_requests` 호출이 드라이버가 내준 요청이나 `set`·`act`·EQ 호출이 돌려준 요청 뒤가 아닌 것으로 압니다.
- 올바른 블록 전에는 모든 설정·동작이 잠기고(이유: 공식 문구 "Reading the device communication capabilities. No control commands will be sent until this check finishes.") 쓰기는 `NotReady`입니다. 받은 블록이 공식 검사에 맞지 않으면 경고를 한 번 띄웁니다 (V0.46 안내).
- **장치가 연결 직후 상태를 먼저 쏟아내는 경우** (실제 DX1 II는 `0x1101`마다 4.6초, [DX1 II](dx1-ii.md#연결-덤프-실기기-확인)): DX9 Discrete가 그러는지는 미확인입니다. 그래도 보내기만 하므로 "응답 없음"이 생기지 않고 순서도 밀리지 않습니다. 쏟아내는 동안 받은 읽기를 버리는 장치라도 다시 읽기가 블록을 가져옵니다. 코어 테스트 `connects_to_a_device_that_sends_its_state_first`, `reads_again_when_a_device_dropped_the_read_while_it_sent_its_state`가 이 두 경우를 시뮬레이션으로 확인합니다 (가정: DX1 II처럼 286프레임을 보낸 뒤 차례로 답함).

### 하트비트

| 항목 | 값 |
| --- | --- |
| 프레임 | `W 0x7134 = 1` (`dx9dHeartbeat`), `disconnectOnError: false` (`1h15:1040–1054`) |
| 간격 | 5초. 연결하자마자 자동으로 시작(`startMode: auto`). 첫 하트비트는 5초 뒤 |
| 복구 | 하트비트 보내기가 실패했거나, 마지막 성공에서 15초 이상 지났거나, 탭이 15초 이상 숨겨졌다 보이면 `R 0x710C` → `W 0x710F` (`1h15:1055–1063`, `1-w_:812–852`) |
| 응답 | 공식 웹앱은 하트비트 응답을 처리하지 않음. 장치 응답은 미확인 |
| dacctl | `Driver::keepalive`로 5초마다 같은 프레임. 복구 읽기는 하지 않음 (코어에 시계가 없음. [노출하지 않는 것](#노출하지-않는-것)) |

### 연결 끊기

| 항목 | 값 |
| --- | --- |
| 프레임 | `W 0x1111 = 1` (`shutdownState`, 프로필의 `disconnectCommand`, `1h15:1065–1071`) |
| 언제 | 사용자가 연결을 끊을 때(장치 권한도 지움, `3er7:9786–9791`)와 다른 장치로 바꿀 때(새 장치를 열기 전에 이전 장치에). 보내고 최대 1.5초 기다린 뒤 장치를 닫음 (`1-w_:1051–1077`). 페이지를 닫을 때는 보내지 않음 |
| 뜻 | 세션 종료로 추정, 전원 끄기 아님(추정). 장치를 바꿀 때마다 보내는 명령이고, 전원은 따로 `0x7101`이 있음. 실기기 미확인 |
| dacctl | **보냅니다** (사용자 결정, 2026-12-07/08). `Driver::close_requests`가 이 프레임을 돌려주고, 웹 러너는 장치를 닫기 전에 보냅니다(응답을 기다리지 않음, 모두 합쳐 500 ms까지, 오류는 무시). dacctl이 장치를 닫는 때: 연결 끊기, 다른 장치로 바꾸기, 장치를 잃었을 때, 예상한 재연결로 장치가 빠졌을 때(그때는 보내기가 실패하고 무시됨). 페이지를 닫을 때는 보내지 않음 |

## 초기 조회에서 받는 것

### 샘플레이트 번호

`0x710F`(getSampling) 응답·보고와 설정 블록 워드 27의 값입니다 (`3er7:3880`, `3er7:3885–3888`).

| 번호 | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 | 12 | 13 | 14 | 15 | 16 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Hz | 없음 | 44100 | 48000 | 88200 | 96000 | 176400 | 192000 | 352800 | 384000 | 705600 | 768000 | 2822400 | 5644800 | 11289600 | 22579200 | 45158400 | 49152000 |

- 768000보다 크면 공식 웹앱은 DSD로 표시합니다 (`3er7:8379–8388`).
- `0x710F` 프레임: 없음(0)이나 모르는 번호는 0으로 둡니다(`t ?? 0`). 설정 블록: 없음이나 모르는 번호면 바꾸지 않습니다 (`3er7:8530–8538`).
- **dacctl:** `sample_rate` (읽기만, `Status::SampleRate`, Hz, 0 = 신호 없음). 공식 화면처럼 볼륨 패널에 둡니다.

### 설정 블록 (getSettings)

`R 0x710C`에 장치가 `0x710C` 프레임 56개로 답합니다 (totalFrameLen 56). 프레임마다 데이터 4바이트가 워드 하나입니다.

- **curFrame:** 공식 웹앱은 0–55와 1–56 두 방식을 모두 받습니다 (첫 프레임의 curFrame이 0이 아니면 1부터, `3er7:3986–4018`). 순서가 어긋나면 처음부터 다시 받습니다. PEQ 켬/끔 확인 읽기 뒤에는 curFrame 0부터 다시 모읍니다 (`3er7:6389–6395`).
- **검사** (`3er7:4058–4059`): 워드 0 ∈ {0, 1}, 워드 10 ∈ {0, 1}, 워드 11 < 8, 워드 12 < 11, 워드 9 ≤ 198, 워드 32 ∈ {0, 1}, 워드 54 ∈ {0, 1}, 워드 55 ≤ 9. 하나라도 어기면 블록 전체를 무시합니다.
- **값 읽기** (`3er7:4058–4113`): 두 값인 설정은 0이 아니면 켬(1)으로 읽고, 목록인 설정은 목록 밖 값을 **기본값**으로 읽습니다(아래 표의 "블록의 기본값"). 장치가 따로 보내는 같은 명령의 프레임은 목록 밖이면 **무시**합니다 (`3er7:4115–4333`).
- 깨우는 중에 전원 꺼짐 블록이 오면 무시합니다 (`3er7:8466`).

| 워드 | 내용 | 값 | 블록의 기본값 |
| --- | --- | --- | --- |
| 0 | 전원 | 0 대기, 1 켜짐 | (검사) |
| 1 – 8 | 미사용 (공식 웹앱이 읽지 않음) | | |
| 9 | 볼륨 (감쇠 단계 수) | [볼륨](#볼륨) | (검사) |
| 10 | 음소거 | 0/1 | (검사) |
| 11 | 입력 | [입력 표](#입력과-출력) 번호 | (검사) |
| 12 | 출력 | [출력 표](#입력과-출력) 번호 | (검사) |
| 13 | 게인 | 0 Low, 1 High | 0이 아니면 High |
| 14 | 홈 화면 | 0 Normal, 1 VU, 2 FFT | Normal |
| 15 | 테마 | [테마](#display-settings-탭) 0–8 | Aurora |
| 16 | 전원 트리거 | 0 Signal, 1 12V, 2 Off | Signal |
| 17 | 채널 밸런스 | 부호 있는 32비트, ±95로 자르고 5 단위로 반올림 (0.1 dB) | — |
| 18 | 미사용 | | |
| 19 | 변환 모드 | 0 Preamp, 1 DAC | 0이 아니면 DAC |
| 20 | 블루투스 | 0 끔, 1 켬 | 0이 아니면 켬 |
| 21 | 블루투스 aptX | 0/1 | 0이 아니면 켬 |
| 22 | 리모컨 | 0 끔, 1 켬 | 0이 아니면 켬 |
| 23 | 노브 짧게 누르기 기능 | [버튼 기능](#버튼-기능) 0–11 | 1 Input select |
| 24 | UAC | 0 UAC 1.0, 1 UAC 2.0 | 0이 아니면 2.0 |
| 25 | 화면 밝기 | 0 Low, 1 Medium, 2 High, 3 Auto | Medium |
| 26 | 장치 언어 | 0 English, 1 中文 | English |
| 27 | 샘플레이트 | [번호](#샘플레이트-번호) | (바꾸지 않음) |
| 28 | 입력 전환 방식 | 0 Auto, 1 Manual | 0이 아니면 Manual |
| 29 | IIS 위상 | 0 Standard, 1 Inverted | 0이 아니면 Inverted |
| 30 | 입력 옵션 | 비트 n = 입력 n (8비트) | 비트가 없으면 USB만 |
| 31 | 출력 옵션 | 비트 n = 출력 n (11비트) | 비트가 없으면 All만 |
| 32 | 볼륨 단계 | 0 = 0.5 dB, 1 = 1 dB | (검사) |
| 33 | 극성 | 0 Standard, 1 Inverted | 0이 아니면 Inverted |
| 34 | 볼륨 기억 | 0 Follow Input, 1 Follow Output, 2 Off | Follow Output |
| 35 | PEQ 기억 | 같음 | Follow Output |
| 36 | IIS DSD 채널 | 0 Standard, 1 Swap | 0이 아니면 Swap |
| 37 | DSD MUTE (IIS) | 0 Off, 1 Active high, 2 Active low | Off |
| 38 | Classic VU 0 dB 레벨 | 0 +4 dBu, 1 +10 dBu | +4 dBu |
| 39 | VU Bar (레벨 미터) | 0 Off, 1 All on, 2 Normal, 3 FFT | All on |
| 40 | 리모컨 버튼 A 기능 | [버튼 기능](#버튼-기능) | 2 Output select |
| 41 | 리모컨 버튼 B 기능 | 같음 | 7 On/Off trigger |
| 42 | 크로스피드 종류 | 0 convolution, 1 simple, 2 off | off |
| 43 | 크로스피드 convolution 선택 | 0 Small Room, 1 Studio Room | Small Room |
| 44 | 크로스피드 simple 선택 | 0 Improved, 1 Default, 2 ChuMoy, 3 JanMeier | Improved |
| 45 | XMOS 버전 | 16진 숫자를 10진수로 읽어 ÷100 (`0x0102` → "1.02") | |
| 46 | MCU 펌웨어 버전 | 같음. 공식 웹앱이 "Firmware version"으로 보여 줌 (`2xrl:16935–16941`) | |
| 47 | 블루투스 버전 | 같음 | |
| 48 | VU 스타일 | 0 Classic, 1 Blue | Classic |
| 49 | 화면 (Screen) | 0 Normal, 1 Inverted | 0이 아니면 Inverted |
| 50 | 트리거 출력 상태 | 0/1 (읽기만. 공식 화면에 없음) | |
| 51 | 앰비언트 조명 (LED) | 0 Low, 1 Medium, 2 High, 3 Off | Medium |
| 52 | 미사용 | | |
| 53 | DSD 바이패스 | 0/1 | 0이 아니면 켬 |
| 54 | PEQ 켬 | 0/1 | (검사) |
| 55 | 선택된 PEQ 설정 번호 | 0 – 9 | (검사) |

**dacctl:** 위 규칙 그대로 읽습니다 (`FIELDS`의 `Read::Flag`/`List`/`Balance`/`Mask`, `field_value`). 장치가 따로 보내는 프레임은 목록 안의 값만 받습니다. 밸런스 프레임은 ±95 안일 때만, 입력·출력 옵션 프레임은 비트 수 안일 때만 받습니다.

### 장치가 먼저 보내는 프레임

공식 웹앱은 요청하지 않은 프레임도 명령 번호로 받아 상태를 고칩니다 (`3er7:8336–8590`). 장치에서 노브·리모컨으로 바꾼 값과 쓰기의 결과로 오는 것으로 보입니다 (추정, 실기기 미확인).

| 명령 | 공식 처리 | dacctl |
| --- | --- | --- |
| `0x7101` powerOn | 0이 아니면 켜짐. 깨우는 중이거나 깨운 뒤 2초 동안은 대기 보고 무시. 켜질 때 화면 상태 지원이면 `R 0x7146` (`3er7:8407–8413`, `3er7:14214–14224`) | `power`. 깨우는 중과 깨운 뒤 다음 하트비트까지 대기 보고 무시. 다시 읽지 않음 |
| `0x7102` volume | 마지막 값을 기억하고(`ns`) 볼륨 단계로 읽음. 볼륨을 쓴 뒤 1.8초 동안은 쓴 값과 같은 것만 받음 (`3er7:8389–8395`, `3er7:14283–14290`) | `volume`. 쓴 뒤에는 같은 값이 오거나 하트비트가 지날 때까지 다른 값을 버림 |
| `0x7103` mute | 0이 아니면 음소거 (`3er7:8414`) | `mute` |
| `0x711E` volumeStep | 0이 아니면 1 dB. 바뀌면 마지막 볼륨 값을 새 단계로 다시 읽음 (`3er7:8396–8406`) | `volume_step`, 같음 |
| `0x710F` getSampling | 샘플레이트 번호, 모르면 0 (`3er7:8379–8388`) | `sample_rate` |
| `0x7132` peqState | 0이 아니면 켬 (켬/끔 전환 중에는 목표와 다른 값 무시) | `eq_enabled` |
| `0x1204`, `0x1206` | 비트 0 = PEQ 켬, 쓰고 있는 설정 번호(설정 수 안으로 자름, `3er7:5408–5414`) | `eq_enabled`, `eq_preset` |
| 그 밖의 설정 명령 | 목록 밖이면 무시 (`45998.d`, `3er7:4115–4333`) | 같음 |
| `0x1106` upload | PEQ 설정 ([업로드](#읽기-업로드)) | 같음 |
| `0x7130` vuData, `0x7131` fftData, `0x7144` classicVuPointer, `0x7145`, `0x7147` | 장치 화면 흉내(레벨, FFT, 바늘, 화면 꺼짐) (`3er7:8338–8378`) | 무시 ([노출하지 않는 것](#노출하지-않는-것)) |
| `0x7137` peqPreviewState | 미리 듣기 상태 | 무시 |
| `0x9E01` | 무시 (`3er7:8567`) | 무시 |

## 공식 홈 화면과 dacctl의 묶음

공식 DX9 Discrete 홈 화면(`ra`, `2xrl:16977–17080`)은 위에서부터 제품 패널(장치 화면 흉내), 볼륨 패널, 입력·출력 개요, 장면과 장치 정보, 설정 탭 넷(왼쪽 "Input Settings / Output Settings", 오른쪽 "Display Settings / Advanced Settings") 순서입니다.
상단 바(`06qg:2449–2760`)에도 입력, 출력, PEQ, 크로스피드, 게인, 볼륨 알약이 있지만 같은 기능을 다시 보여 주는 것입니다.

dacctl은 이 순서를 `Driver::sections`로 따릅니다. PEQ 켬/끔과 설정 고르기는 EQ 패널에 있습니다. 개요 패널의 입력과 출력은 각 탭의 첫 줄과 같은 것이라 탭에 둡니다.

| dacctl 묶음 (키) | 공식 자리 | 설정·동작 (공식 순서) |
| --- | --- | --- |
| Volume (`volume`) | 볼륨 패널 `n1` (`2xrl:15578–15925`) | 전원, 음소거, 볼륨, 샘플레이트, 크로스피드, 게인 (빠른 PEQ는 EQ 패널) |
| Scenes (`scenes`) | 장면 패널 `n7` (`2xrl:16852–16918`) | 장면 불러오기 C1/C2, 장면 저장 C1/C2 |
| Input Settings (`input_settings`) | 탭 `n9` "Input Settings" (`2xrl:16158–16309`) | 입력 소스, 입력 전환 방식(이 둘은 "Input Switching" 소제목 아래), 입력 옵션, UAC, 블루투스 모드, 블루투스 aptX, IIS 위상, IIS DSD 채널, DSD MUTE |
| Output Settings (`output_settings`) | 탭 `n9` "Output Settings" (`2xrl:16310–16422`) | 출력, 출력 옵션, (게인은 볼륨 묶음), 극성, 채널 밸런스, 볼륨 단계, 변환 모드 |
| Display Settings (`display_settings`) | 탭 `n8` "Display Settings" (`2xrl:16510–16688`) | 테마, 홈 화면, 언어, 화면 밝기, VU 스타일, Classic VU 0dB 레벨, VU Bar, 화면, 앰비언트 조명 |
| Advanced Settings (`advanced_settings`) | 탭 `n8` "Advanced Settings" (`2xrl:16689–16848`) | 전원 트리거, DSD 바이패스, 볼륨 메모리, PEQ 메모리, 원격, 노브 짧게 누르기 기능, 버튼 A, 버튼 B (공장 초기화 빼고) |

장치 정보 패널(`re`, `2xrl:16919–16945`)의 모델 이름과 펌웨어 버전(워드 46)은 dacctl 머리글에 있습니다.

## 설정

### 쓰기의 공통 규칙 (공식 `updateSettings`, `3er7:14230–14282`)

- 장치가 켜져 있을 때만 보냅니다 (`powered`). 화면은 전원이 꺼졌거나 전환 중이거나 호환성 확인 전이면 통째로 잠깁니다 (`2xrl:17047–17051`).
- 프레임 하나 `W <명령> = <값>`. 목록 값은 목록 안 번호, 켬/끔은 0/1, DSD MUTE만 `["off", "high", "low"]`의 번호입니다 (`3er7:14274`). 응답을 기다리지 않고, 장치가 같은 명령으로 보내는 값이나 다음 설정 블록이 덮어씁니다.
- 한 번에 여러 값을 바꾸면 정해진 순서로 보냅니다: inputSwitchMode, gain, uacMode, aptxEnabled, workMode, theme, homePage, powerTrigger, channelBalanceRaw, volumeStep, polarity, volumeMemory, peqMemory, brightness, language, iisPhase, iisDsdChannel, iisMute, vuLevel, meterMode, vuStyle, screenMode, ambientLight, dsdBypass, knobFunction, remoteAFunction, remoteBFunction, crossfeedType, crossfeedConvolution, crossfeedSimple, remoteEnabled, peqEnabled, 그다음 볼륨, PEQ 설정, 블루투스 모드, 입력, 출력, 입력 옵션, 출력 옵션 (`3er7:14238–14276`).
  화면에서 한 번에 둘을 바꾸는 것은 크로스피드뿐입니다 (종류 → 선택, [크로스피드](#크로스피드)).
- **dacctl:** 같은 프레임을 보냅니다 (`W`, `01 01`, CRC `00 00`, 대기 없음, 응답을 기다리지 않음). 보낸 값을 바로 상태로 두고, 장치가 보내는 값을 그대로 반영합니다. 올바른 설정 블록 전에는 `NotReady`, 대기 중에는 전원 말고 모두 거부합니다.

### 볼륨 패널

| 설정 (공식 영어 / 한국어) | 명령 | 값 | 워드 | dacctl | 출처 |
| --- | --- | --- | --- | --- | --- |
| 전원 버튼 "Put DX9 Discrete in standby" / "Power on" | `0x7101` powerOn | 1 켬, 0 대기 | 0 | `power` (Toggle). [전원과 대기](#전원과-대기) | `2xrl:15716–15729`, `3er7:14185–14213` |
| 음소거 "Mute" / "Unmute" | `0x7103` mute | 0/1. 켜져 있을 때만 | 10 | `mute` (Toggle) | `2xrl:15731–15745`, `3er7:14225–14229` |
| 볼륨 "DX9 Discrete volume" (−/+, 다이얼, 정확한 값 입력) | `0x7102` volume | 감쇠 단계 수 | 9 | `volume` (Range −990–0, 0.1 dB, 5 단위, −/+는 `Driver::step`). [볼륨](#볼륨) | `2xrl:15746–15925`, `3er7:14308–14316` |
| 샘플레이트 "Sample Rate" | (읽기만) | Hz | 27 | `sample_rate` (Status) | `2xrl:15494–15548` |
| 빠른 PEQ (EQn / Off) | `0x7132`, `0x110E` | | 54, 55 | EQ 패널의 `eq_enabled`, `eq_preset`. [PEQ](#peq) | `2xrl:15852–15878` |
| 빠른 크로스피드 | `0x712B`–`0x712D` | | 42–44 | `crossfeed` (Choice). [크로스피드](#크로스피드) | `2xrl:15879–15907` |
| 빠른 GAIN | `0x7117` headphoneGain | 0 Low, 1 High | 13 | `gain` (Choice, "Gain") | `2xrl:15908–15918` |

### Input Settings 탭

| 설정 (공식 영어 / 한국어) | 명령 | 값 | 워드 | dacctl | 출처 |
| --- | --- | --- | --- | --- | --- |
| Input source / 입력 소스 | `0x7104` inputType | [입력 표](#입력과-출력) 0–7 | 11 | `input` (Choice, "Input Source"). 입력 옵션 밖 입력도 고를 수 있음(공식 설정 탭처럼) | `2xrl:16166–16176` |
| Input switching mode / 입력 전환 방식 | `0x711A` inputMode | 0 Auto, 1 Manual (목록은 Manual, Auto 순서) | 28 | `input_switch_mode` (Choice). 공식은 Auto에서도 입력을 잠그지 않음 | `2xrl:16177–16193` |
| Input options / 입력 옵션 | `0x711B` inputOption | 비트 n = 입력 n (1–255). 하나는 남아야 함 ("Please keep at least one input enabled") | 30 | `input_options` (Mask, 하나 이상) | `2xrl:16195–16210`, `3er7:14317–14326` |
| UAC | `0x7109` uacMode | 0 UAC 1.0, 1 UAC 2.0 | 24 | `uac_mode` (Choice). 확인 창과 예상한 재연결 ([UAC](#uac)) | `2xrl:16211–16226` |
| Bluetooth mode / Bluetooth 모드 | `0x7106` audioBluetooth | 0 Off, 1 On | 20 | `bluetooth_mode` (Choice) | `2xrl:16227–16243` |
| Bluetooth aptX | `0x7107` bluetoothAptx | 0/1. 블루투스 모드가 Off면 비활성 | 21 | `bluetooth_aptx` (Toggle), 같은 잠금 | `2xrl:16244–16253` |
| IIS phase / IIS 위상 | `0x7128` iisPhase | 0 Standard, 1 Inverted | 29 | `i2s_phase` (Choice) | `2xrl:16254–16270` |
| IIS DSD channel / IIS DSD 채널 | `0x7129` iisDsdChannel | 0 Standard, 1 Swap | 36 | `i2s_dsd_channel` (Choice) | `2xrl:16271–16287` |
| DSD MUTE | `0x712A` dsdMute | 0 Off, 1 Active high, 2 Active low | 37 | `i2s_dsd_mute` (Choice) | `2xrl:16288–16307`, `3er7:3862–3866` |

- 입력 옵션에서 지금 입력을 빼면 공식 웹앱은 **화면의** 입력만 남은 첫 입력으로 바꾸고 `0x7104`는 보내지 않습니다 (`3er7:14317–14326`). 장치가 스스로 바꾸는지는 미확인입니다. dacctl은 화면 값도 바꾸지 않고 장치의 보고를 기다립니다. 출력 옵션도 같습니다.

### Output Settings 탭

| 설정 (공식 영어 / 한국어) | 명령 | 값 | 워드 | dacctl | 출처 |
| --- | --- | --- | --- | --- | --- |
| Output / 출력 | `0x7105` outputType | [출력 표](#입력과-출력) 0–10 | 12 | `output` (Choice). 출력 옵션 밖 출력도 고를 수 있음(공식 설정 탭처럼). DAC 모드에서 라인 출력을 고르면 확인 창 (dacctl만의 안전 장치) | `2xrl:16315–16327`, `06qg:2481–2503` |
| Output options / 출력 옵션 | `0x711C` outputOption | 비트 n = 출력 n (1–2047). 하나는 남아야 함 | 31 | `output_options` (Mask, 하나 이상) | `2xrl:16328–16342`, `3er7:14327–14336` |
| Gain / 게인 | `0x7117` | 0 Low, 1 High | 13 | `gain` (볼륨 묶음) | `2xrl:16343–16358` |
| Polarity / 극성 | `0x711D` polarity | 0 Standard, 1 Inverted | 33 | `polarity` (Choice) | `2xrl:16359–16375` |
| Channel balance / 채널 밸런스 | `0x7116` balance | −95–95, 5 단위 (0.1 dB, 음수 = 왼쪽 "L x.x dB"). 음수는 32비트 2의 보수 (`−30` → `FF FF FF E2`) | 17 | `balance` (Range −95–95 / 5, `DB_TENTHS`) | `2xrl:14516–14576`, `2xrl:16376–16385` |
| Volume Step / 볼륨 단계 | `0x711E` volumeStep | 0 = 0.5 dB, 1 = 1 dB | 32 | `volume_step` (Choice). `0x7102`는 보내지 않음 | `2xrl:16386–16401` |
| Conversion mode / 변환 모드 | `0x710E` lineMode | 0 Preamp, 1 DAC | 19 | `line_out_mode` (Choice). DAC로 바꿀 때 확인 창 (dacctl) | `2xrl:16402–16420` |

### Display Settings 탭

| 설정 (공식 영어 / 한국어) | 명령 | 값 | 워드 | dacctl | 출처 |
| --- | --- | --- | --- | --- | --- |
| Theme / 테마 | `0x7114` theme | 0 Aurora, 1 Orange, 2 Peru, 3 Bean Green, 4 Dark Khaki, 5 Rose Brown, 6 Blue, 7 Fantasy Purple, 8 White | 15 | `theme_color` (Choice) | `2xrl:16434–16445`, `2xrl:16515–16529` |
| Home screen / 홈 화면 | `0x7113` homePage | 0 Normal, 1 VU, 2 FFT | 14 | `home_screen` (Choice: Normal, VU Meter, Spectrum) | `2xrl:16530–16549` |
| Language / 언어 | `0x7119` language | 0 English, 1 中文 (목록은 중국어 먼저) | 26 | `device_language` (Choice, 중국어 먼저) | `2xrl:16550–16566` |
| Screen Brightness / 화면 밝기 | `0x710A` screenBrightness | 0 Low, 1 Medium, 2 High, 3 Auto | 25 | `screen_brightness` (Choice) | `2xrl:16567–16589` |
| VU style / VU 스타일 | `0x713A` vuStyle | 0 Classic, 1 Blue | 48 | `vu_meter_style` (Choice) | `2xrl:16590–16606` |
| Classic VU 0dB Level / Classic VU 0dB 레벨 | `0x711F` vuMeterLevel | 0 +4 dBu, 1 +10 dBu | 38 | `vu_meter_reference` (Choice) | `2xrl:16607–16623` |
| VU Bar | `0x7120` vuMode | 0 Off, 1 All on, 2 Normal, 3 FFT | 39 | `level_meter` (Choice) | `2xrl:16624–16646` |
| Screen / 화면 | `0x713B` screenMode | 0 Normal, 1 Inverted | 49 | `screen_mode` (Choice) | `2xrl:16647–16663` |
| Ambient light / 앰비언트 조명 | `0x7127` ledBrightness | 0 Low, 1 Medium, 2 High, 3 Off | 51 | `ambient_light` (Choice) | `2xrl:16664–16684` |

### Advanced Settings 탭

| 설정 (공식 영어 / 한국어) | 명령 | 값 | 워드 | dacctl | 출처 |
| --- | --- | --- | --- | --- | --- |
| Power Trigger / 전원 트리거 | `0x7115` powerTrigger | 0 Signal, 1 12V, 2 Off | 16 | `power_trigger` (Choice). 바꿀 때 확인 창 (dacctl) | `2xrl:16694–16713` |
| DSD bypass / DSD 바이패스 | `0x713F` dsdBypass | 0/1 | 53 | `dsd_bypass` (Toggle) | `2xrl:16714–16722` |
| Volume Memory / 볼륨 메모리 | `0x7121` volumeMemory | 0 Follow Input, 1 Follow Output, 2 Off | 34 | `volume_memory` (Choice) | `2xrl:16723–16733`, `2xrl:16483–16492` |
| PEQ Memory / PEQ 메모리 | `0x7122` peqMemory | 같음 | 35 | `eq_memory` (Choice) | `2xrl:16734–16744` |
| Remote / 원격 | `0x7108` remote | 0/1 | 22 | `remote_control` (Toggle) | `2xrl:16745–16753` |
| Knob Short-Press Function / 노브 짧게 누르기 기능 | `0x7118` multifunctionKey | [버튼 기능](#버튼-기능) 0–11 | 23 | `knob_function` (Choice) | `2xrl:16754–16764` |
| Button A / 버튼 A | `0x7123` remoteAKeyFunction | 같음. 원격이 꺼져 있으면 비활성 | 40 | `remote_button_a` (Choice), 같은 잠금 | `2xrl:16765–16776` |
| Button B / 버튼 B | `0x7124` remoteBKeyFunction | 같음 | 41 | `remote_button_b` (Choice), 같은 잠금 | `2xrl:16777–16788` |
| Factory Reset / 공장 초기화 | `0x710B` factoryReset | 1 = PEQ 설정까지, 0 = 그 밖의 설정만 | — | **보내지 않음** (사용자 결정) | `2xrl:16789–16848`, `3er7:14368–14376` |

### 볼륨

| 항목 | 값 | 출처 |
| --- | --- | --- |
| 공식 앱의 값 | `volumeRaw` 0–198, 0.5 dB 단위: dB = −(198 − raw) × 0.5 → −99.0–0.0 dB | `3er7:4026–4027` |
| 장치 값 (`0x7102`, 워드 9) | 지금 볼륨 단계로 센 **감쇠 단계 수**. 0.5 dB 단계: 0–198, 1 dB 단계: 0–99. 0 = 0 dB | `3er7:4019–4025` |
| 보낼 때 (`S`) | `round((198 − raw) / k)`, k = 1 (0.5 dB) 또는 2 (1 dB) | `3er7:4024–4025` |
| 받을 때 (`q`) | raw = 198 − min(값, n) × k (n = 198 또는 99) | `3er7:4019–4021` |
| 1 dB 단계에서 반 단계 (`t3`) | raw가 홀수면 1 더함 (0.5 dB 큰 쪽) | `3er7:3872–3876` |
| 보내기 묶음 | 한 번에 하나만. 앞 보내기가 끝나고 50 ms 뒤에 그동안 쌓인 마지막 값만 | `3er7:14017–14056` |
| 에코 무시 | 쓸 때마다 1.8초 동안, 장치가 보내는 볼륨(`0x7102`, 워드 9)은 쓴 값과 같을 때만 받음 | `3er7:14003–14012`, `3er7:14283–14290` |
| 잠금 (`Y`) | 대기 중이거나, 변환 모드 DAC이고 출력이 `line_all`·`line_rca`·`line_xlr`. 잠기면 보내지 않고 다이얼에 "DAC" | `3er7:4047–4048`, `3er7:14308–14311` |
| 조작 | −/+ 한 번 = 한 단계 (0.5 또는 1 dB), 휠, 끌기, 화살표, Home(−99 dB)·End(0 dB)·PageUp/PageDown(±5 dB), 정확한 값 입력 | `2xrl:15754–15841`, `2gqd:945–971` |
| 볼륨을 바꾸면 | 화면의 음소거 표시를 끔 (장치에는 따로 보내지 않음) | `3er7:14313–14315` |

- 예: −30.0 dB, 0.5 dB 단계 → `W 0x7102 = 60` (`22 33 20 01 01 71 02 00 00 00 3C 00 00 66 77 00`). 1 dB 단계면 `= 30`. −30.5 dB를 1 dB 단계에서 고르면 −30 dB(`= 30`).
- **dacctl:** `volume`은 0.1 dB 단위 −990–0, 5 단위입니다. 위 규칙대로 장치 값을 만들고(`volume_value`), 1 dB 단계에서는 반 단계를 위로 올린 값을 상태로 둡니다. 볼륨 프레임 뒤에는 50 ms를 쉬고, 러너가 쌓인 쓰기를 마지막 값 하나로 합칩니다.
  −/+는 장치의 한 단계입니다 (`Driver::step`). 에코 무시는 1.8초 대신 "쓴 값이 오거나 하트비트가 지날 때까지"입니다 (코어에 시계가 없음). 잠금은 공식과 같습니다. 볼륨 단계가 바뀌면 마지막 장치 값을 새 단계로 다시 읽습니다.
  웹앱은 한 번에 10 dB 넘게 올리면 먼저 묻습니다 (모든 모델 공통). 볼륨을 바꿀 때 음소거 표시를 끄지 않습니다 (장치 보고를 따름).

### 전원과 대기

공식 `setPowered` (`3er7:14185–14213`)와 `applyPowerState` (`3er7:14214–14224`):

- 이미 그 상태이거나 전환 중이면 아무것도 하지 않습니다.
- **대기:** `W 0x7101 = 0`. 전환 상태 "turning_off" 1.5초 (대기 보고가 오면 500 ms 뒤 끝).
- **깨우기:** `W 0x7101 = 1`. 전환 상태 "waking" 5초. 250, 800, 1600, 3000 ms 뒤에 아직 깨우는 중이거나 꺼져 있으면 `R 0x710C`. 켜짐 블록이 오면 남은 읽기를 지우고, 그 뒤 2초 동안 대기 보고를 무시합니다. 깨우는 중의 대기 보고·대기 블록은 무시합니다.
- 장치가 **스스로** 켜졌다는 `0x7101 = 1` 보고에는 설정을 다시 읽지 않습니다 (화면 상태 지원이면 `R 0x7146`만, `3er7:8407–8413`).
- 대기 중에는 홈 화면 전체가 잠기고 "Power on" 버튼만 남습니다 (`2xrl:17062–17079`).
- 깨울 때 USB 재연결을 기다리지 않습니다 (DX9D 경로에 재연결 감시 없음).
- 실기기 DX1 II는 대기에서 깨우면 답 없이 USB에서 빠졌다가 몇 초 뒤 다시 나타납니다 (2026-12-08, [DX1 II](dx1-ii.md)). DX9 Discrete도 그런지는 미확인입니다.

**dacctl:** `power` = 0은 `W 0x7101 = 0` 하나, 1은 `W 0x7101 = 1`(250 ms) 뒤 `R 0x710C`를 550, 800, 1400 ms 간격으로(공식 250/800/1600/3000 ms) 켜짐 블록이 올 때까지 보냅니다. 깨우는 중에는 전원을 포함해 모두 잠기고("Loading..."), 깨우는 중과 깨운 직후(다음 하트비트까지)의 대기 보고는 무시합니다. 스스로 켜진 보고에는 다시 읽지 않습니다.
대기 중에는 전원 말고 모든 설정·동작·PEQ가 잠깁니다 (공식 문구 "Wake the device before changing settings").
**dacctl만의 대비:** 깨울 때 `Driver::reconnect_after`로 재연결을 예상합니다 (DX1 II와 같은 끊김 감시 3초, 다시 붙기 30초). 공식 앱에는 없는 것이고, 실기기 DX1 II가 깨울 때 다시 열거된 것을 근거로 합니다.
장치가 빠지지 않으면 감시가 3초 뒤 조용히 끝나고 위의 다시 읽기는 그대로 나갑니다. 빠지면 페이지가 같은 장치를 기다렸다가 다시 열고 처음부터 읽습니다.

### 장면

공식 장면 패널 (`2xrl:16852–16918`, `3er7:14337–14367`):

| 동작 | 프레임 | 공식 처리 | dacctl |
| --- | --- | --- | --- |
| Recall scene / 장면 불러오기 C1, C2 | `W 0x7111 = 0` (C1), `W 0x7112 = 0` (C2) | 재연결 감시를 켬(기대 장치 DX9D, **5초 안에 끊기면 45초까지** 다시 붙기를 기다려 다시 연결) → 6초 대기 표시 → 보냄. 대기 표시는 입력·출력 옵션과 UAC가 든 설정 블록이 오거나 6초가 지나면 풀림. 그동안 장면 버튼은 비활성, PEQ 동작은 "Loading…"으로 거부 (`3er7:14345–14367`, `3er7:8848–8852`) | `scene_recall` (C1/C2), `AfterAction::Reconnect { watch 5 s, timeout 45 s }`. 불러온 뒤 설정 블록이 오거나 하트비트 두 번(약 10초)이 지날 때까지 장면과 PEQ를 잠금 |
| Save scene / 장면 저장 C1, C2 | `W 0x7135 = 0` (C1), `W 0x7136 = 0` (C2) | 확인 창 "Save to C1" / "Current device settings will be saved to the selected scene. Power and mute state are not saved." / "Save" 뒤에 보냄 (`2xrl:16900–16916`) | `scene_save` (C1/C2), 같은 확인 창 |

- 공식 화면은 마지막으로 고르거나 저장한 장면을 눌린 상태로 보여 주지만 장치에서 읽은 값이 아닙니다. dacctl은 보여 주지 않습니다.
- 장면이 USB 재열거를 일으키는지는 미확인입니다 (장면에 UAC가 들어 있어 그럴 수 있음, 추정).

### UAC

- 공식 DX9D 화면은 `0x7109`를 **확인 없이** 보내고 재연결 감시도 켜지 않습니다 (`2xrl:16211–16226`, `3er7:14230–14282`). 같은 명령에 D900 경로는 "uac-mode-change" 재연결 감시(끊김 감시 10초, 다시 붙기 60초)를 켭니다 (`3er7:1300–1313`). USB 재열거는 추정입니다.
- **dacctl (사용자 결정):** 값이 바뀔 때 먼저 묻고(TOPPING 공식 앱이 D10 III의 같은 전환에 쓰는 문구 `d10iiiUac_confirm`: "Switching to {mode} will re-enumerate USB and interrupt playback. …"), `Driver::reconnect_after`로 재연결을 예상합니다 (D900의 10초/60초).
  DX9 Discrete에서 장치가 빠지지 않으면 감시가 10초 뒤 조용히 끝납니다. 빠지면 페이지가 잠긴 채 같은 장치(VID, PID, product string)를 기다렸다가 다시 열고 처음부터 읽습니다. 공식 앱처럼 감시 없이 두면 재열거될 때 "연결 끊김"으로 페이지가 닫히기 때문입니다.

### 확인 창과 잠금

| 때 | 확인 창 | 출처 |
| --- | --- | --- |
| 장면 저장 | 공식 (`homeDx1NextSceneSaveConfirmTitle`, `homeDx9dSceneSaveDescription`, `homeDx1NextConfirmSave`) | `2xrl:16900–16916` |
| UAC 바꾸기 | 공식 D10 III 문구 (DX9D 화면에는 없음) | `d10iiiUac_confirm` |
| 변환 모드를 DAC로 | **dacctl만의 안전 장치** (공식 앱에는 없음). dacctl 문구: 라인 출력이 최대 레벨이 되고 볼륨으로 조절할 수 없으니 뒤 기기의 볼륨을 먼저 낮추라 | (공식 없음) |
| DAC 모드에서 라인 출력 고르기 | **dacctl만의 안전 장치** (공식 앱에는 없음). dacctl 문구, 같은 내용 | (공식 없음) |
| 전원 트리거 바꾸기 | **dacctl만의 안전 장치** (공식 앱에는 없음). dacctl 문구: 12V 트리거는 연결한 기기의 전원을 켜고 끄니 연결을 확인하라 | (공식 없음) |

세 확인 창은 공식 앱이 묻지 않고 바로 보내는 쓰기 앞에 dacctl이 더한 것입니다 (2026-12-08 사용자 결정: dacctl의 안전 장치로 둠). 보내는 프레임은 공식과 같습니다.

| 잠금 | 공식 | dacctl (`unavailable`, `choice_unavailable`, `action_unavailable`) |
| --- | --- | --- |
| 호환성 확인 전 | 홈 화면 전체 | 모든 설정·동작, 이유는 공식 확인 문구 |
| 대기 / 전원 전환 중 | 홈 화면 전체 (깨우기 버튼만) | 전원 말고 모두 / 깨우는 중 모두 ("Loading...") |
| 볼륨 | `Y` (위) | 같음 |
| 블루투스 aptX | 블루투스 모드 Off | 같음 |
| 버튼 A, B | 원격 Off | 같음 |
| 입력·출력 | 개요 패널·상단 바는 옵션 밖 선택지를 비활성, 설정 탭 목록은 막지 않음 | 공식 설정 탭처럼 막지 않음. 옵션 마스크는 장치 버튼이 도는 목록일 뿐 |
| PEQ 설정 | 설정 수 밖 번호 | 같음 |
| 장면·PEQ 동작 | 장면 불러오기 중 | 같음 |

### 입력과 출력

| 번호 | 입력 (`0x7104`) | 공식 이름 (`2xrl:14496–14498`) | dacctl 이름 (키) |
| --- | --- | --- | --- |
| 0 | `usb` | USB | USB (`usb`) |
| 1 | `opt1` | Optical1 | Optical 1 (`optical_1`) |
| 2 | `opt2` | Optical2 | Optical 2 (`optical_2`) |
| 3 | `coax1` | Coaxial1 | Coaxial 1 (`coaxial_1`) |
| 4 | `coax2` | Coaxial2 | Coaxial 2 (`coaxial_2`) |
| 5 | `aes` | AES | AES (`aes`) |
| 6 | `iis` | IIS | IIS (`iis`) |
| 7 | `bt` | Bluetooth | Bluetooth (`bluetooth`) |

| 번호 | 출력 (`0x7105`) | 공식 이름 (`homeDx9dOutput*`) | dacctl 키 |
| --- | --- | --- | --- |
| 0 | `all` | All / 전체 | `all_outputs` |
| 1 | `line_all` | All line outputs / 모든 라인 출력 | `line_all` |
| 2 | `pre_all` | All preamp outputs / 모든 프리앰프 출력 | `pre_all` |
| 3 | `hp_all` | All headphone outputs / 모든 헤드폰 출력 | `hp_all` |
| 4 | `line_rca` | Line RCA / 라인 RCA | `line_rca` |
| 5 | `line_xlr` | Line XLR / 라인 XLR | `line_xlr` |
| 6 | `pre_rca` | Preamp RCA / 프리앰프 RCA | `pre_rca` |
| 7 | `pre_xlr` | Preamp XLR / 프리앰프 XLR | `pre_xlr` |
| 8 | `hp_635` | Headphone 6.35 / 헤드폰 6.35 | `hp_635` |
| 9 | `hp_44` | Headphone 4.4 / 헤드폰 4.4 | `hp_44` |
| 10 | `hp_xlr4` | Headphone XLR-4 / 헤드폰 XLR-4 | `hp_xlr4` |

- 공식 웹앱의 기본 출력 옵션은 `all`, `line_all`, `pre_all`, `hp_all`입니다 (설정 블록 전의 화면 기본값, `3er7:13859`. 장치 사실 아님).
- 공식 화면 흉내는 `all`을 라인·프리앰프·헤드폰 모두로 그리지만(`2xrl:14138–14150`), 볼륨 잠금은 `line_*` 셋에만 겁니다.

### 크로스피드

공식 화면(상단 바와 볼륨 패널)은 세 명령을 하나의 목록으로 보여 주고, 고르면 종류를 먼저, 그다음 선택 값을 보냅니다 (`updateSettings`의 고정 순서, `3er7:14266–14268`). D900은 반대 순서입니다.

| 공식 목록 (`2xrl:15670–15697`) | 보내는 프레임 | dacctl `crossfeed` 값 (키) |
| --- | --- | --- |
| Off | `W 0x712B = 2` | 0 (`off`) |
| C1: Small Room | `W 0x712B = 0` → `W 0x712C = 0` | 1 (`c1`) |
| C2: Studio Room | `W 0x712B = 0` → `W 0x712C = 1` | 2 (`c2`) |
| S1: Improved | `W 0x712B = 1` → `W 0x712D = 0` | 3 (`s1`) |
| S2: Default | `W 0x712B = 1` → `W 0x712D = 1` | 4 (`s2`) |
| S3: ChuMoy | `W 0x712B = 1` → `W 0x712D = 2` | 5 (`s3`) |
| S4: JanMeier | `W 0x712B = 1` → `W 0x712D = 3` | 6 (`s4`) |

- 장치가 세 명령 중 하나를 보내면 dacctl은 셋을 다시 조합합니다.
- 공식 안내 "Crossfeed is temporarily inactive; only 44.1 kHz and 48 kHz are supported"는 신호가 있고 크로스피드가 켜져 있고 샘플레이트가 48000 초과일 때만 뜹니다 (`2xrl:15505`, `2xrl:15536–15546`). 보내기는 막지 않습니다. dacctl은 이 안내를 보여 주지 않습니다.

### 버튼 기능

노브(`0x7118`), 리모컨 버튼 A(`0x7123`)·B(`0x7124`)가 같은 표를 씁니다 (`3er7:3846`, `2xrl:16446–16482`).

| 번호 | 공식 키 | 공식 이름 (영어 / 한국어) | dacctl 키 |
| --- | --- | --- | --- |
| 0 | `mute` | Mute / 음소거 | `mute` |
| 1 | `input` | Input select / 입력 선택 | `input_select` |
| 2 | `output` | Output select / 출력 선택 | `output_select` |
| 3 | `gain` | Gain / 게인 | `gain_select` |
| 4 | `home_page` | Home select / 홈 선택 | `home_select` |
| 5 | `brightness` | Brightness / 밝기 | `brightness_select` |
| 6 | `screen_rest` | Dim screen / 화면 어둡게 | `dim_screen` |
| 7 | `auto` | On/Off trigger / 켜기/끄기 트리거 | `trigger_toggle` |
| 8 | `peq` | PEQ | `peq` |
| 9 | `fir` | PEQ configuration / PEQ 설정 | `peq_config` |
| 10 | `crossfeed_type` | Crossfeed type / 크로스피드 유형 | `crossfeed_type` |
| 11 | `crossfeed_config` | Crossfeed configuration / 크로스피드 설정 | `crossfeed_config` |

### 메뉴 이름 표

공식 Android 앱은 없어서 장치 화면 메뉴(제품 페이지 그림)를 함께 적습니다. dacctl 칸은 코어의 영어 이름 / 웹앱의 한국어입니다.

| 공식 웹 (영어) | 공식 웹 (한국어) | 장치 화면 메뉴 | dacctl (영어 / 한국어) |
| --- | --- | --- | --- |
| Put DX9 Discrete in standby / Power on | DX9 Discrete를 대기 모드로 전환 / 전원 켜기 | — | Power / 전원 |
| Mute | 음소거 | — | Mute / 음소거 |
| DX9 Discrete volume | DX9 Discrete 볼륨 | (볼륨 숫자) | Volume / 볼륨 |
| Sample Rate | 샘플 레이트 | — | Sample Rate / 샘플레이트 |
| Crossfeed | 크로스피드 | Crossfeed (DSP config) | Crossfeed / 크로스피드 |
| Gain | 게인 | Gain | Gain / 게인 |
| Input source | 입력 소스 | Input select | Input Source / 입력 |
| Input switching mode | 입력 전환 방식 | — | Input Switching Mode / 입력 전환 방식 |
| Input options | 입력 옵션 | Input option | Input Options / 입력 옵션 |
| UAC | UAC | UAC | UAC / UAC 모드 |
| Bluetooth mode | Bluetooth 모드 | Bluetooth | Bluetooth Mode / 블루투스 모드 |
| Bluetooth aptX | Bluetooth aptX | Bluetooth aptX | Bluetooth aptX / 블루투스 aptX |
| IIS phase | IIS 위상 | IIS phase | IIS Phase / IIS 위상 |
| IIS DSD channel | IIS DSD 채널 | IIS DSD channel | IIS DSD Channel / IIS DSD 채널 |
| DSD MUTE | DSD MUTE | DSD MUTE | DSD MUTE / DSD 음소거 |
| Output | 출력 | Output select | Output / 출력 |
| Output options | 출력 옵션 | Output option | Output Options / 출력 옵션 |
| Polarity | 극성 | Polarity | Polarity / 극성 (Standard → 정상, Inverted → 반전) |
| Channel balance | 채널 밸런스 | Channel balance | Channel Balance / 채널 밸런스 |
| Volume Step | 볼륨 단계 | — | Volume Step / 볼륨 단계 |
| Conversion mode (Preamp / DAC) | 변환 모드 (프리앰프 / DAC) | — | Conversion Mode / 변환 모드 |
| Theme | 테마 | — | Theme / 장치 테마 색상 |
| Home screen (Normal / VU / FFT) | 홈 화면 (보통 / VU / FFT) | — | Home Screen / 기본 화면 (Normal / VU Meter / Spectrum) |
| Language | 언어 | Language | Language / 장치 언어 |
| Screen Brightness | 화면 밝기 | — | Screen Brightness / 화면 밝기 |
| VU style | VU 스타일 | — | VU Style / VU 스타일 |
| Classic VU 0dB Level | Classic VU 0dB 레벨 | Classic VU 0dB | Classic VU 0dB Level / Classic VU 0dB 레벨 |
| VU Bar | VU Bar | Level meter | VU Bar / VU 바 |
| Screen (Normal / Inverted) | 화면 (보통 / 반전) | Screen | Screen / 화면 |
| Ambient light | 앰비언트 조명 | LED | Ambient Light / 앰비언트 조명 |
| Power Trigger | 전원 트리거 | On/Off trigger | Power Trigger / 전원 트리거 |
| DSD bypass | DSD 바이패스 | DSD bypass | DSD Bypass / DSD 바이패스 |
| Volume Memory | 볼륨 메모리 | Vol memory | Volume Memory / 볼륨 메모리 |
| PEQ Memory | PEQ 메모리 | PEQ memory | PEQ Memory / PEQ 메모리 |
| Remote | 원격 | Remote | Remote / 리모컨 |
| Knob Short-Press Function | 노브 짧게 누르기 기능 | Knob press | Knob Short-Press Function / 노브 짧게 누르기 기능 |
| Button A / Button B | 버튼 A / 버튼 B | Button A / Button B | Button A / B / 버튼 A / B |
| Recall scene / Save scene | 장면 불러오기 / 장면 저장 | — | Recall Scene / Save Scene / 씬 불러오기 / 씬 저장 |
| PEQ configuration | PEQ 설정 | PEQ config | PEQ Config / EQ 프리셋 (EQ1 – EQ10, 이름과 함께) |
| Factory Reset | 공장 초기화 | Factory reset | — (보내지 않음) |

## `SettingId`

이 모델이 쓰는 id입니다. 새로 더한 것(2026-12-08, 다른 TOPPING 모델과 같은 이름을 쓰도록 정한 공통 목록)은 굵게 적었습니다.

| 설정 | `SettingId` (키) | 종류 |
| --- | --- | --- |
| 전원, 음소거, 볼륨, 샘플레이트 | `Power` (`power`), `Mute`, `Volume`, `SampleRate` (`sample_rate`) | Toggle, Toggle, Range, Status |
| PEQ 켬, PEQ 설정 | `EqEnabled`, `EqPreset` | Toggle, Choice |
| 크로스피드, 게인, 입력, 출력, 극성, 밸런스 | `Crossfeed`, `Gain`, `Input`, `Output`, `Polarity`, `Balance` | Choice, Range |
| 입력 전환 방식, 입력 옵션, 출력 옵션 | **`InputSwitchMode`** (`input_switch_mode`), **`InputOptions`** (`input_options`), `OutputOptions` (`output_options`) | Choice, Mask, Mask |
| UAC, 블루투스 모드, aptX | **`UacMode`** (`uac_mode`), **`BluetoothMode`** (`bluetooth_mode`), **`BluetoothAptx`** (`bluetooth_aptx`) | Choice, Choice, Toggle |
| IIS 위상, IIS DSD 채널, DSD MUTE | **`I2sPhase`** (`i2s_phase`), **`I2sDsdChannel`** (`i2s_dsd_channel`), **`I2sDsdMute`** (`i2s_dsd_mute`) | Choice |
| 볼륨 단계, 변환 모드 | **`VolumeStep`** (`volume_step`), `LineOutMode` (`line_out_mode`) | Choice |
| 테마, 홈 화면, 언어, 화면 밝기, 앰비언트 조명 | `ThemeColor`, `HomeScreen`, `DeviceLanguage`, `ScreenBrightness`, `AmbientLight` | Choice |
| VU 스타일, Classic VU 0dB, VU Bar, 화면 | **`VuMeterStyle`** (`vu_meter_style`), **`VuMeterReference`** (`vu_meter_reference`), **`LevelMeter`** (`level_meter`), **`ScreenMode`** (`screen_mode`) | Choice |
| 전원 트리거, DSD 바이패스 | **`PowerTrigger`** (`power_trigger`), **`DsdBypass`** (`dsd_bypass`) | Choice, Toggle |
| 볼륨 메모리, PEQ 메모리 | **`VolumeMemory`** (`volume_memory`), **`EqMemory`** (`eq_memory`) | Choice |
| 원격, 노브, 버튼 A, 버튼 B | `RemoteControl`, `KnobFunction` (`knob_function`), **`RemoteButtonA`** (`remote_button_a`), **`RemoteButtonB`** (`remote_button_b`) | Toggle, Choice |

동작: `SceneRecall`, `SceneSave` (기존).

## PEQ

### 개요

| 항목 | 값 | 출처 |
| --- | --- | --- |
| 설정(config) 수 | 최대 10 (슬롯 0–9). 최소 1개는 남아야 지울 수 있음 | `3er7:9013–9048` |
| 이름 | 장치에 저장 (설정마다 15바이트). 이름 바꾸기·만들기는 출력 가능한 ASCII 14바이트까지 | `3er7:3904–3934`, `3er7:4674–4688` |
| 밴드 수 | 설정마다 `filterNum` 1–11 (0이면 11, `1h15:2040–2043`). 공식 PEQ 편집기는 그중 앞의 10밴드까지만 보여 주고 편집함(`tL`, `editor:2952–2957`). 새 설정은 11밴드. 제품 페이지는 "Ten-Band" | 공식 웹앱 / 제품 페이지 |
| 채널 | 좌우 따로 (밴드, 프리앰프, 채널 켬이 L/R 각각) | `1h15:2023–2066` |
| 필터 종류 | 1 피킹, 2 로우 패스, 3 하이 패스, 4 로우 셸프, 5 하이 셸프 (편집기 `tH`/`tB`, `editor:3035–3062`, [TOPPING HID](hid.md#필터-종류-번호-공식-peq-편집기로-확인)). 편집기 목록은 PK, LSC, HSC, LP, HP 순서 (`editor:2847`) | 공식 PEQ 편집기 |
| 주파수 | 20–20000 Hz, 1 Hz 단위 (반올림) | `3er7:4404–4407` |
| 게인 | −12–+12 dB, 0.1 dB 단위 (`round(게인 × 10)`) | `3er7:4404–4407` |
| Q | 0.1–15, 0.0001 단위 (`round(Q × 10000)`). DX9D 쓰기 경로가 15로 자름 (만들기 경로는 20) | `3er7:4406`, `3er7:6228` |
| 프리앰프 | −12–+12 dB, 0.1 dB 단위. 선형 이득 값으로 보냄 ([프리앰프 표](#부록-프리앰프-표)) | `1h15:2000–2005` |
| 새 밴드 | 편집기의 새 밴드는 켬, 피킹, 632 Hz, 0 dB, Q 0.707. 빈 밴드는 꺼짐, 피킹, 632 Hz, 0 dB, Q 0.707 | `editor:3026–3028`, `3er7:6305–6313` |
| 동작 범위 | PCM 192 kHz/24bit까지 | 제품 페이지 |
| EQ 켬/끔 | `W 0x7132 = 0/1` (peqState). 상태는 설정 블록 워드 54 | `3er7:8919–8952` |
| 선택된 설정 | `W 0x110E = 슬롯` (switchMcuConfig). 상태는 설정 블록 워드 55 | `3er7:8908–8918` |
| 계수 | 장치가 계산 (호스트는 주파수·게인·Q를 보냄) | 공식 웹앱 |

PEQ 동작은 모두 장치가 켜져 있고 전원 전환이나 장면 불러오기 중이 아닐 때만 합니다 ("Wake the device before changing settings", "Loading…", `3er7:8848–8852`).

### 설정 형식

PEQ 설정 하나는 32비트 워드 74개입니다 (업로드에서는 78개, `1h15:2023–2066`, 쓰기 `1h15:2171–2199`).

| 워드 | 내용 |
| --- | --- |
| 0 – 3 | 16바이트: 0–14 이름(UTF-8, `00`에서 끝), 15 `filterNum`. 워드 k = 바이트 4k \| 4k+1 ≪ 8 \| 4k+2 ≪ 16 \| 4k+3 ≪ 24 (리틀 엔디언으로 묶음). 이름이 비면 공식 웹앱은 "Config"로 표시 |
| 4 | 왼쪽 채널 켬 (하위 바이트 1 = 켬) |
| 5 | 왼쪽 프리앰프 (선형 이득) |
| 6 | 오른쪽 채널 켬 |
| 7 | 오른쪽 프리앰프 |
| 8 + 3t (t = 0–10) | 왼쪽 밴드 t: 첫 워드 = 바이트 0 켬(1), 바이트 1 필터 종류, 바이트 2 게인 × 10 (부호 있는 8비트), 바이트 3 = 0. 둘째 워드 = 주파수(Hz). 셋째 워드 = Q × 10000 |
| 41 + 3t (t = 0–10) | 오른쪽 밴드 t, 같은 형식 |
| 74 – 77 | 업로드에서만, 0 |

프리앰프 값을 읽을 때 공식 웹앱은 표와 정확히 같은 값을 찾고, 없으면 사이에 든 표 값 중 0 dB 쪽으로 읽습니다. `0x016A77E5`는 따로 −3 dB로 읽고, 표 밖의 값(−12.1 dB 아래, 0 dB와 −0.1 dB 사이 등)은 0 dB로 읽습니다 (`1h15:1984–1999`).

### 읽기 (업로드)

`W 0x1120 = 1`(agreementConfig)을 보내면 장치가 `0x1106`(upload) 프레임으로 모든 설정을 보냅니다 (`3er7:4340–4344`).

| 프레임 | totalFrameLen | curFrame | 데이터 |
| --- | --- | --- | --- |
| 개수 | 2 | 0 | 설정 수 (0–10. 범위 밖이면 버림) |
| 머리 2 | 2 | 1 | 뜻 미확인 (DX9D 경로에서 쓰지 않음) |
| 설정 n의 워드 k | 78 | k (0–77) | 워드 값. 설정마다 78프레임씩 차례로 |

- **공식 DX9D 수집기** (`applyDx9dFrame`, `1h15:2100–2130`): 개수 프레임에서 새로 시작(그 전 프레임은 무시), 그다음이 머리 2여야 하고, 이어서 `78 × 개수` 프레임이 curFrame 순서대로 와야 합니다. 하나라도 어긋나면 모두 버립니다. 개수가 0이면 머리 2에서 끝납니다.
- **받은 뒤의 검사** (`3er7:6801–6846`): 이름(앞뒤 공백 빼고 소문자) 중 첫 이름이 셋 이상이면 다시 시작된 업로드로 보고 버리고, 설정 수가 이미 알던 수보다 적으면(지우는 중이 아니면) 버립니다. 10초 안에 끝나지 않으면 실패로 처리합니다.
- 선택된 설정과 켬 상태는 업로드가 아니라 설정 블록(워드 55, 54)과 `0x1206`, `0x1204`에서 읽습니다.
- **dacctl:** 같은 수집기와 두 검사를 씁니다 (`Upload`, `upload_accepted`). 10초 기한은 없습니다 (다시 읽기로 다시 받음). 설정 이름을 EQ 프리셋 이름으로 보여 줍니다 (`eq_preset_name`, "EQ2: Bass Boost").

### 슬롯 선택과 켬/끔

- **슬롯 선택** (`selectPeqConfig`, `3er7:8908–8918`): 슬롯 < 설정 수, < 10. `W 0x110E = 슬롯` → 240 ms → `R 0x1206` → `R 0x1204` → 120 ms. 미리 듣기 중이면 켜기(아래)로 갑니다.
- **켬/끔** (`setPeqEnabled`, `3er7:8919–8952`): 켜면서 대상 슬롯이 지금과 다르거나 미리 듣기 중이면 `W 0x110E = 슬롯` → 60 ms. 그다음 `W 0x7132 = 0/1`. 250 ms 뒤 `R 0x710C`로 워드 54를 확인합니다(1.6초 기한, 그 뒤의 설정 프레임은 curFrame 0부터, `3er7:6381–6395`).
- 공식 빠른 메뉴는 "Off"와 "EQn：이름"을 보여 주고, PEQ가 꺼져 있을 때 EQn을 고르면 그 슬롯으로 켭니다 (`06qg:2667–2686`, `2gqd:975–990`).
- **dacctl:** `eq_preset`(EQ1–EQ10, 장치에 없는 번호는 비활성·거부)은 슬롯 선택 순서 그대로, `eq_enabled`는 `W 0x7132`(250 ms) → `R 0x710C`로 지금 슬롯을 켜고 끕니다. EQ 패널은 PEQ가 켜져 있을 때만 슬롯을 고르게 합니다 (공식 PEQ 편집기와 같음). 장치가 보내는 `0x1206`은 쓰고 있는 설정, `0x1204`의 비트 0과 `0x7132`는 PEQ 스위치로 반영합니다.

### 공식 PEQ 편집기의 밴드

`/device/peq` 편집기(`editor`)가 장치 설정을 다루는 규칙입니다. 모든 모델에 공통이고, DX9D에서 바뀌는 것은 쓰기 경로뿐입니다.

- **보이는 밴드:** 밴드 수(`filterNum`)를 1–10으로 자른 만큼(`tL`, `editor:2952–2957`)의 앞 밴드를 편집 목록으로 만들고(`t1`, `editor:3201`), 그중 빈 밴드(꺼짐·피킹·632 Hz·0 dB·Q 0.707, `tF`, `editor:3003–3019`)가 아닌 것만 화면에 보입니다 (`tT`, `editor:3020–3025`).
- **밴드 더하기** (`o3`, `editor:6011–6056`): 10개까지. 목록을 빈 밴드로 10개까지 채우고 비어 있는 첫 자리에 켠 밴드를 넣습니다. 10개가 차면 "devicePeqBandLimitReached (max 10)".
- **저장할 때** (`t7`, `editor:3284–3300`): 장치 설정의 밴드 11개 중 편집 목록 길이만큼을 편집한 값으로 바꾸고 **나머지는 읽은 그대로** 둡니다. 좌우 함께(LR) 모드면 오른쪽 채널을 왼쪽의 복사본으로, 두 프리앰프를 같게 씁니다. 그래서 밴드 수가 11인 설정의 11번째 밴드는 보이지도 바뀌지도 않습니다.
- **좌우 비교** (`tQ`, `editor:3075–3094`): 프리앰프와 보이는 밴드들만 비교합니다.

### 쓰기: 설정 전체 ("장치에 저장")

공식 DX9D `savePeqConfigToDevice` (`3er7:8979–9012`, 프레임은 `ns`, `3er7:4386–4429`):

1. 저장할 슬롯이 지금 슬롯과 다르면 `W 0x110E = 슬롯` → 60 ms.
2. `0x9C01`(왼쪽 프리앰프) → `0x9C02`(왼쪽 켬) → `0x9C03`(오른쪽 프리앰프) → `0x9C04`(오른쪽 켬).
3. 밴드 1–11마다 왼쪽 종류·주파수·게인·Q·켬, 오른쪽 같은 순서 (`0x9101` … `0x910A`, `0x9201` … `0x9B0A`; 명령 = `0x9000 | 밴드 << 8 | 5 × 채널 + 값 번호`). 모두 114프레임, writeNack `01 01`, 응답 없음.
   값은 보내기 전에 자릅니다: 종류 1–5(내림), 주파수 20–20000(반올림), 게인 ±12(`round(10 × dB)`, 32비트 2의 보수), Q 0.1–15(`round(10000 × Q)`), 켬 0/1.
4. 프레임 번호 t ≥ 4이고 (t − 3)이 20의 배수인 프레임 뒤(23, 43, 63, 83, 103번째)에 10 ms. 끝나고 20 ms, 그다음 30 ms.
5. 좌우가 다르고 L/R 마스크를 알면 `W 0x1112 = 마스크 | 1 ≪ 슬롯`. 이것과 상관없이 35 ms.

별도의 저장 명령은 없습니다.

- 예 (shifted 배치): 밴드 1 왼쪽 1000 Hz `22 33 20 01 01 91 02 00 00 03 E8 00 00 66 77 00`, 게인 −3.5 dB `22 33 20 01 01 91 03 FF FF FF DD 00 00 66 77 00`, Q 1.41 `22 33 20 01 01 91 04 00 00 37 14 00 00 66 77 00`, 왼쪽 프리앰프 −3.5 dB `22 33 20 01 01 9C 01 01 56 31 0D 00 00 66 77 00`.
- **dacctl의 Apply:** 지금 슬롯에 2–4번을 보냅니다. 같은 프레임·값·자르기(Q 15)·쉼이고 마지막 프레임 뒤 85 ms(20 + 30 + 35)입니다 (`save_frames`). 슬롯이 같으므로 1번은 없고, 좌우를 같게 쓰므로 `0x1112`도 없습니다. Apply 뒤 다시 읽지 않습니다.
  PEQ가 꺼져 있어도 장치는 받지만(공식 경로가 PEQ 스위치를 보지 않음), 웹앱의 EQ 패널은 켜져 있을 때만 편집하게 합니다.

### dacctl의 EQ

- **`EqSpec`:** 밴드 10칸(공식 편집기처럼), 주파수 20–20000 / 1 Hz, 게인 −12–12 / 0.1 dB, Q 0.1–**15** / 0.0001 (DX9D 쓰기 경로의 한계), 프리앰프 −12–0 / 0.1 dB, 필터 종류 5가지(`peq::FILTER_TYPES`).
  양수 프리앰프는 쓰지 않습니다 (공식 표가 +7.8 dB부터 한 칸 어긋나고 클리핑 위험, 모든 TOPPING 모델 공통).
- **보여 주기** (`shown_eq`): 밴드 수(1–10으로 자름)만큼의 앞 밴드를 장치 값대로, 그 뒤 칸은 빈 밴드(632 Hz, Q 0.707, 0 dB)로 보여 줍니다. 두 채널이 켜져 있고 프리앰프와 보이는 밴드의 좌우가 같아야 합니다.
  그렇지 않거나 dacctl이 모르는 필터 종류가 있으면 이름만 보여 주고 경고합니다. 11번째 밴드가 켜진 설정은 편집하되(공식 편집기처럼) 그 밴드가 곡선에 없다는 것을 한 번 경고합니다.
- **쓰기** (`edited`): 보이는 밴드는 편집한 값(손대지 않은 꺼진 밴드는 읽은 그대로), 그 뒤 칸은 하나라도 더해졌으면 빈 밴드로, 아니면 읽은 그대로, 11번째 밴드는 읽은 그대로입니다. 오른쪽은 왼쪽의 복사본, 밴드 수와 채널 켬은 그대로입니다. 공식 편집기의 `t7`, `o3`와 같은 결과입니다.
- **프리셋:** 장치가 슬롯 0–9를 저장하므로 `device_presets`(모두 편집 가능), 이름은 "EQ1"–"EQ10"에 장치의 설정 이름을 붙여 보여 줍니다.

### 이름 바꾸기

공식 `renamePeqConfig` (`3er7:9049–9062`, 프레임 `nl` `3er7:4362–4377`):

1. 업로드 중이면 하지 않습니다. 이름을 정리합니다 (`eE`, `3er7:4674–4688`, `nt` `3er7:3904–3925`): 앞뒤 공백을 빼고, 제어 문자와 출력 가능한 ASCII 밖의 문자를 지우고, 14바이트로 자릅니다. 비면 `devconfig{n+1}`.
   다른 설정과 이름이 겹치면(대소문자·앞뒤 공백 무시, 이 설정의 지금 이름은 빼고) 끝의 "(n)"을 떼고 "(1)", "(2)" …가 들어가게 잘라 붙입니다.
2. `W 0x110C = 슬롯` → 50 ms → `W 0x110D` 4프레임 (totalFrameLen 4, curFrame 0–3) → 80 ms.
3. `W 0x1120 = 1`로 다시 읽어 새 이름을 확인합니다.

- 이름 프레임: 이름을 16바이트(나머지 0)에 넣고 4바이트씩 `b0 | b1 ≪ 8 | b2 ≪ 16 | b3 ≪ 24` 워드로 묶습니다 (`nn`, `3er7:3926–3934`). 프레임에는 빅 엔디언으로 들어가므로 데이터 바이트는 글자 순서가 4개씩 뒤집힙니다. 예: "Rock" → 첫 프레임 `22 33 20 04 00 11 0D 6B 63 6F 52 00 00 66 77 00`.
- **dacctl:** 같은 정리와 프레임, 끝의 `W 0x1120 = 1`까지 보냅니다 (`rename_eq_preset`). 다시 읽은 업로드가 이름을 보여 줍니다.

### 만들기

공식 `createPeqConfig` (`3er7:9013–9031`, 프레임 `no` `3er7:4350–4361`):

1. 업로드 중이 아니고 설정 목록을 알아야 합니다 (모르면 먼저 다시 읽음). 설정이 10개면 하지 않습니다.
2. 이름은 `devconfig{n+1}`(n = 지금 개수, 겹치면 "(1)" …, 대체 이름 "devconfig").
3. 내용은 선택된 설정(없으면 마지막)의 복사본입니다 (`am`, `3er7:6232–6268`): 밴드는 종류 1–5, 게인 ±12, 주파수 20–20000, Q 0.1–20으로 자르고(`af`, `3er7:6222–6231`), **밴드 수는 11**(복사본은 채널마다 밴드 11개라서), 프리앰프는 표로 읽어 표로 다시 씁니다(`0x016A77E5` → −3 dB → `0x016A77C4`). 설정이 하나도 없으면 빈 11밴드 설정입니다 (`aD`, `3er7:6335–6351`).
4. `W 0x110B` 74프레임 (totalFrameLen 74, curFrame 0–73, 데이터 = 설정 형식의 워드 0–73), 열 번째마다 20 ms, 끝나고 120 ms.
5. `W 0x1120 = 1`로 다시 읽어 개수가 하나 늘고 새 설정의 이름이 맞는지 확인합니다.
6. 맞으면 `W 0x110E = 새 번호` → 120 ms (그 설정을 선택). 아니면 아무것도 하지 않습니다.

- **dacctl:** 같은 이름, 복사, 프레임과 쉼, `W 0x1120 = 1`까지 보냅니다 (`create_eq_preset`, `official_copy`). 다시 읽은 업로드에 새 설정이 그 이름으로 있으면 `W 0x110E = 새 번호`(120 ms)를 그다음 요청 차례(보통 다음 하트비트, 5초 안)에 보내고, 없으면 선택하지 않고 경고합니다.

### 공식 앱에만 있는 PEQ 기능 (사실만)

dacctl의 공통 PEQ API를 다른 작업에서 만드는 중이라, 이 모델에서는 아직 노출하지 않는 기능입니다.

| 기능 | 공식 동작 | 출처 |
| --- | --- | --- |
| 값 하나씩 실시간 쓰기 (`setDevicePeqFilterType/Frequency/Gain/Q/BandEnabled`, `setDevicePreampGain`) | 편집기에서 값을 움직일 때 고른 채널(L, R, LR)마다 그 값 `W 0x9n0k`를 보내고, 켬이 아닌 값이면 이어서 그 밴드의 지금 켬 값을 다시 보냄. 프리앰프는 값 → 채널 켬. 자르기: 밴드 1–11, 종류 1–5, 주파수 20–20000, 게인 ±12, Q 0.1–15, 프리앰프 ±12 | `3er7:9224–9279` |
| L/R 따로 모드 (`setDeviceEqUiMode`) | 슬롯마다 비트 마스크 `0x1112`(eqUi, 비트 = SEPARATE). `W 0x1112 = 새 마스크`, 보낸 뒤 1.5초 동안 다른 마스크 보고 무시. 마스크를 모르면 하지 않음 (DX9D 연결 순서에 마스크 읽기는 없음). 저장 뒤 좌우가 다르면 5번처럼 보냄 | `3er7:8953–8978`, `3er7:8984–9003` |
| 지우기 (`deletePeqConfig`) | 설정이 2개 이상이고 업로드 중이 아닐 때 `W 0x110A = 슬롯` → 140 ms → `W 0x1120 = 1` → 개수가 하나 줄었는지 확인 | `3er7:9032–9048` |
| 미리 듣기 (`0x7137`) | 클라우드·커뮤니티 프리셋을 저장하지 않고 들어 보기. 3프레임 (켬 ≪ 24 \| 출처 ≪ 16 \| 이전 슬롯 ≪ 8, 출처 id 해시, 설정 해시) → 60 ms → 전체 쓰기 → 3프레임 다시 → 40 ms → `R 0x7137`. 끄기는 켬 0으로 3프레임 → 40 ms → `R 0x7137` → (필요하면 `W 0x110E`) → 90 ms. `R 0x7137`에 3프레임으로 답한 장치, PCM 192 kHz 이하에서만 | `3er7:4430–4448`, `3er7:9124–9222`, `0yv3:2362–2448` |

dacctl은 `0x1112`, `0x110A`, `0x7137`을 보내지 않습니다 (미리 듣기는 사용자 결정으로 따라 하지 않음).

### 플래시에 저장되는 쓰기 (추정)

| 쓰기 | 저장 | 근거 |
| --- | --- | --- |
| 밴드·프리앰프 값 (`0x9xxx`, 미리 듣기가 아닐 때) | 저장으로 추정 | 공식 웹앱이 이 쓰기만으로 "장치에 저장"을 끝냄 |
| 만들기 `0x110B`, 지우기 `0x110A`, 이름 `0x110C`/`0x110D` | 저장 | 장치의 설정 목록이 바뀜 |
| 슬롯 선택 `0x110E`, 켬 `0x7132` | 저장으로 추정 (PEQ 기억 설정에 따라 입력·출력별) | 설정 블록에 남음 |
| 장면 저장 `0x7135`/`0x7136`, 공장 초기화 `0x710B` | 저장 | 문구 |

dacctl은 밴드·프리앰프 값을 **Apply를 누를 때만** 보냅니다. 이름 바꾸기와 만들기도 사용자가 누를 때만 보냅니다 (만들기는 먼저 묻습니다).

## dacctl 구현

`crates/dacctl-core/src/devices/topping/dx9_discrete.rs` (`topping.dx9-discrete`, `verified: false`). 공통 프레임·여러 프레임 값·PEQ 설정 형식은 `hid.rs`, `peq.rs`를 씁니다.
시뮬레이터는 `apps/web/src/mocks/topping-dx9-discrete.ts`의 `MockDx9DiscreteLink`입니다. 다른 TOPPING 시뮬레이터와 코드를 나누지 않는 독립 파일이고(같은 `0x71xx` 번호가 모델마다 뜻이 다름), 값·설정·장면은 지어낸 것이며, 모르는 동작(바로 답함, 전원·장면 뒤의 보고, UAC 전환 때 USB에서 빠졌다 돌아옴)은 가정입니다. `?demo=topping.dx9-discrete`로 엽니다.
웹 테스트는 `apps/web/test/topping-dx9-discrete.test.ts`입니다.

| dacctl | 명령 | 워드 | 비고 |
| --- | --- | --- | --- |
| `power` | `0x7101` | 0 | 깨운 뒤 `R 0x710C` 네 번까지, 재연결 감시 |
| `mute` | `0x7103` | 10 | |
| `volume` | `0x7102` | 9 | 볼륨 단계로 센 값, 50 ms, 잠금, −/+ |
| `sample_rate` | (`0x710F`) | 27 | 읽기만 |
| `eq_enabled` | `0x7132` (+ `R 0x710C`) | 54 | EQ 패널 |
| `eq_preset` | `0x110E` (+ `R 0x1206`, `R 0x1204`) | 55 | EQ 패널, 이름과 함께 |
| `crossfeed` | `0x712B` + `0x712C`/`0x712D` | 42–44 | 종류 먼저 |
| `gain` | `0x7117` | 13 | |
| `input`, `input_switch_mode`, `input_options` | `0x7104`, `0x711A`, `0x711B` | 11, 28, 30 | |
| `uac_mode` | `0x7109` | 24 | 확인 창, 예상한 재연결 |
| `bluetooth_mode`, `bluetooth_aptx` | `0x7106`, `0x7107` | 20, 21 | |
| `i2s_phase`, `i2s_dsd_channel`, `i2s_dsd_mute` | `0x7128`, `0x7129`, `0x712A` | 29, 36, 37 | |
| `output`, `output_options` | `0x7105`, `0x711C` | 12, 31 | |
| `polarity`, `balance`, `volume_step`, `line_out_mode` | `0x711D`, `0x7116`, `0x711E`, `0x710E` | 33, 17, 32, 19 | |
| `theme_color`, `home_screen`, `device_language`, `screen_brightness` | `0x7114`, `0x7113`, `0x7119`, `0x710A` | 15, 14, 26, 25 | |
| `vu_meter_style`, `vu_meter_reference`, `level_meter`, `screen_mode`, `ambient_light` | `0x713A`, `0x711F`, `0x7120`, `0x713B`, `0x7127` | 48, 38, 39, 49, 51 | |
| `power_trigger`, `dsd_bypass`, `volume_memory`, `eq_memory` | `0x7115`, `0x713F`, `0x7121`, `0x7122` | 16, 53, 34, 35 | |
| `remote_control`, `knob_function`, `remote_button_a`, `remote_button_b` | `0x7108`, `0x7118`, `0x7123`, `0x7124` | 22, 23, 40, 41 | |
| 동작 `scene_recall`, `scene_save` | `0x7111`/`0x7112`, `0x7135`/`0x7136` | — | |
| EQ Apply, 이름 바꾸기, 만들기 | `0x9C01`–`0x9B0A`; `0x110C`, `0x110D`, `0x1120`; `0x110B`, `0x1120`, `0x110E` | — | |
| 하트비트, 연결 끊기 | `0x7134`; `0x1111` | — | `keepalive`, `close_requests` |
| 예상한 재연결 | — | — | UAC 전환 10초/60초, 깨우기 3초/30초 (`reconnect_after`), 장면 불러오기 5초/45초 (`AfterAction::Reconnect`) |

- 펌웨어 표시는 설정 블록 워드 46(MCU)입니다 (`0x46` → "0.46").

### 노출하지 않는 것

| 공식 기능 | 이유 |
| --- | --- |
| 공장 초기화 (`0x710B`), 펌웨어 업데이트 (`0x712E`, 로컬 도우미 `dx9d-dfu`) | 사용자 결정: 보내지 않음 |
| PEQ 값 실시간 쓰기, L/R 따로 편집(`0x1112`), 설정 지우기(`0x110A`) | 공통 API를 다른 작업에서 만드는 중. 사실은 [위](#공식-앱에만-있는-peq-기능-사실만) |
| PEQ 미리 듣기 (`0x7137`), 클라우드·커뮤니티 프리셋 | 사용자 결정: 따라 하지 않음 (서버 기능) |
| 장치 화면 흉내: 레벨·FFT·바늘 스트림 (`0x7130`, `0x7131`, `0x7144`), 화면 꺼짐 표시 (`0x7145` → `0x7146` → `0x7147`), 표시 그룹·스타일, 제품 색상 | 웹 화면의 그림. 장치 설정이 아님. 그래서 연결 때 `R 0x7145`도 보내지 않음 |
| 크로스피드 안내(48 kHz 초과), "Bluetooth is disabled" 안내 | 화면 안내문. dacctl에는 조건부 안내 자리가 없음 |
| 기본 정보 읽기(`0x1201`–`0x1206`, `0x1107`), 미리 듣기 상태 읽기(`R 0x7137`), 시리얼 읽기(`R 0x7133`) | 답을 쓰는 곳이 없거나 설정 블록과 겹침 |
| 하트비트 복구 (15초 공백 뒤 `R 0x710C`, `W 0x710F`) | 코어에 시계가 없음. 사이드바의 다시 읽기가 같은 일을 함 |
| "Check again" 버튼 | 사이드바의 다시 읽기, 그리고 두 번째 하트비트마다의 자동 다시 읽기 |
| 펌웨어 알림 | TOPPING 서버 조회 |
| 공식 화면이 기억하는 마지막 장면 표시 | 장치에서 읽은 값이 아님 |

## 보내면 안 되는 명령

| 명령 | 이유 |
| --- | --- |
| `0x712E` firmwareUpdate | 펌웨어 업데이트. DX9D 펌웨어 쓰기는 공식 웹앱이 로컬 도우미 프로그램(`127.0.0.1:27149/dx9d-dfu/start` 등)으로 함 (`0p9_:17`, `0p9_:204–220`). 절대 금지 |
| `0x710B` factoryReset | 공장 초기화 (값 1 = PEQ 설정까지 지움, C1/C2 장면도) |
| `0x7139` bluetoothClearPairing, `0x7138` bluetoothState | 블루투스 페어링. DX9D 화면은 쓰지 않음 |
| `0x7137` peqPreviewState 쓰기 | 공식 앱의 미리 듣기 (사용자 결정으로 하지 않음) |
| `0x110A` deleteConfig, `0x1112` eqUi | 이 모델에서는 아직 노출하지 않음 ([위](#노출하지-않는-것)) |
| `0x7110` disableController, `0x7125`/`0x7126` executeRemoteA/BKey, `0x710D` pcmFilter, `0x713C` triggerOut, `0x713D` multifunctionDoubleKey, `0x713E` remoteMuteMode, `0x7140` pcmOptionMask, `0x7141` crossfeedOptionMask | DX9D 경로에서 보내지도 해석하지도 않음 (명령 표 `1h15:1420–1501`에만 있음) |
| `0x7127`, `0x7128`, `0x7129`, `0x712A`, `0x713A`, `0x713B`, `0x713F` | DX9D에서는 각각 앰비언트 조명, IIS 위상, IIS DSD 채널, DSD MUTE, VU 스타일, 화면, DSD 바이패스. 같은 번호가 표에서 두 이름(deviceName, spdifMode, crossfeedMemory, dcDetectSensitivity, dimScreenTimeout, dimScreenType, peqOptionMask, `1h15:1466–1496`)을 가지므로 **DX9D 뜻으로만, 모델을 정한 뒤에만** 보냄 |
| `0x1106` 쓰기, `0x9E01` configSwitch, `0x1206` 쓰기 | 다른 모델(D900, DX5 II)의 경로. DX9D 공식 경로에 없음 |
| `0x7133` 읽기 | 장치 기억용 시리얼. dacctl에 필요 없음 |
| 그 밖의 문서에 없는 명령 | 금지 |

코어 테스트 `never_sends_forbidden_commands`가 모든 설정·동작·EQ 호출이 이 명령을 보내지 않고, 모든 프레임이 readNack이나 writeNack인 것을 확인합니다.

## 타이밍과 견고성

- 공식 웹앱은 응답을 기다리거나 다시 보내지 않습니다. 대기열로 하나씩 보내고 들어오는 프레임으로 상태를 고칩니다. 시간에 따른 동작: 설정 블록이 8초 안에 오지 않으면 다시 요청, 깨운 뒤 설정 읽기 네 번, PEQ 켬/끔 250 ms 뒤 확인 읽기, 장면 불러오기 6초 대기, 볼륨 50 ms 간격과 1.8초 에코 무시, 하트비트 복구 15초.
- 명령 사이 대기: 연결 100 ms × 2, 슬롯 선택 뒤 240 ms(선택)·60 ms(켬·저장 전)·120 ms(만들기 뒤), 전체 쓰기 중 밴드 값 20개마다 10 ms와 끝의 20 + 30 + 35 ms, 만들기 10프레임마다 20 ms와 끝의 120 ms, 이름 바꾸기 50 ms와 80 ms.
- **dacctl:** 모든 요청을 보내기만 하고 대기는 공식과 같습니다. 시간에 따른 동작은 하트비트(5초)를 세어 합니다: 다시 읽기는 두 번째 하트비트마다, 장면 대기는 두 번, 볼륨 에코 무시와 깨운 직후의 대기 보고 무시는 다음 하트비트까지.
  하트비트인지는 `take_requests` 호출이 드라이버가 내준 요청이나 `set`·`act`·EQ 호출이 돌려준 요청의 뒤가 아닌 것으로 압니다 (러너는 그 요청들을 빠짐없이 보내고 매번 `take_requests`를 부름).
- 쓰기 에코가 오는지, 늦은 에코가 새 값을 되돌리는지는 미확인입니다 ([안내서의 함정](../../adding-a-device.md#지금까지-만난-함정)).

## 안전 수칙

- **공식 웹앱이 보내는 프레임만** 보냅니다. [보내면 안 되는 명령](#보내면-안-되는-명령)은 보내지 않습니다.
- **읽은 뒤 쓰기.** 올바른 설정 블록을 받기 전에는 아무것도 쓰지 않습니다 (공식 화면도 잠김). PEQ는 업로드로 지금 설정을 읽은 뒤에만 씁니다.
- **값 범위:** 모든 값은 공식 목록이나 범위 안에서만 받습니다 (밸런스 ±95/5, 볼륨 −99–0 dB/0.5, 마스크는 정의된 비트와 하나 이상, PEQ 게인 ±12, Q 0.1–15, 주파수 20–20000, 프리앰프 −12–0).
- **확인 창:** USB가 다시 열거되는 UAC 전환, 장면 덮어쓰기, PEQ 설정 만들기. 그리고 공식 앱에는 없는 dacctl만의 안전 장치로, 라인 출력을 최대 레벨로 만드는 DAC 변환 모드와 DAC 모드의 라인 출력, 다른 기기의 전원을 켜고 끄는 전원 트리거.
- **예상한 재연결:** 장면 불러오기(공식), UAC 전환(D900 공식 경로의 시간), 깨우기(DX1 II 실기기를 근거로 한 dacctl만의 대비).
- **플래시 쓰기는 명시적인 동작에서만:** PEQ Apply, 이름 바꾸기, 만들기, 장면 저장.
- 처음 실기기로 시험할 때는 소리와 무관하고 되돌리기 쉬운 설정(테마, 화면 밝기, 앰비언트 조명)부터 합니다. 변환 모드, 출력, 볼륨, 전원 트리거, UAC, 장면 불러오기는 뒤 기기의 볼륨을 낮추고 연결을 확인한 뒤에 합니다.

## 예전 판에서 고친 것

공식 코드와 다르게 적었던 것입니다 (2026-12-08).

| 예전 판 | 공식 코드 |
| --- | --- |
| UAC 전환은 "USB 장치가 다시 열거됨" | DX9D 경로에는 근거가 없음 (확인·감시 없이 보냄). 재열거는 추정 |
| 입력·출력 옵션에서 지금 항목을 빼면 "공식 웹앱은 남은 첫 출력으로 바꿈" | 화면 값만 바꾸고 `0x7104`/`0x7105`는 보내지 않음 (`3er7:14317–14336`) |
| 장치가 켜졌다고 보고하면 dacctl이 다시 읽음 | 공식은 장치가 스스로 켜진 보고에는 다시 읽지 않음. 250/800/1600/3000 ms 읽기는 웹앱이 깨울 때만 (`3er7:8407–8413`, `3er7:14195–14206`) |
| 기본 정보 읽기 "`0x1201` ~ `0x1207`" | `0x1201`, `0x1202`, `0x1203`, `0x1204`, `0x1206`, `0x1107`. DX9D 시리얼은 `0x7133` |
| 설정 블록의 목록 밖 값은 무시 | 블록은 기본값으로 읽고, 따로 오는 프레임만 무시 (`3er7:4058–4113`, `3er7:4115–4333`) |
| 설정 쓰기는 "설정 블록을 받은 뒤에만 보냄" | 쓰기 함수는 전원만 보고, 화면이 블록 전까지 잠김 (`3er7:14231`, `2xrl:17047–17051`) |
| 8초 다시 읽기는 한 번 | 블록이 올 때까지 8초마다 (프레임이 오는 동안은 30초까지 기다림, `3er7:13970–13979`) |
| PEQ 저장의 마지막 쉼 50 ms (20 + 30) | 85 ms: 20 + 30 + 35 (`3er7:8979–9012`) |
| PEQ 켜기의 슬롯 전환은 "슬롯이 지금과 다르면" | 미리 듣기 중이면 같은 슬롯이어도 보냄 (`3er7:8938`) |
| 만들기 이름은 이름 바꾸기와 같은 규칙 | `devconfig{n+1}`, 복사본은 밴드 수 11 (`3er7:9013–9031`, `3er7:6232–6268`) |
| 필터 종류 2–5는 "두 해석이 갈림" | 공식 PEQ 편집기로 확인 (`editor:3035–3062`, [TOPPING HID](hid.md#필터-종류-번호-공식-peq-편집기로-확인)) |
| 공식 편집기 번들이 없어 실시간 쓰기 미확인 | 편집기 확인: 앞 10밴드까지, 실시간 쓰기 있음 (`it`, `3er7:9224–9279`) |
| 업로드는 공통 수집기로 충분 | DX9D는 엄격한 수집기와 두 검사 (`1h15:2100–2130`, `3er7:6801–6846`) |
| 크로스피드는 44.1/48 kHz에서만 동작 | 공식 안내 문구일 뿐. 조건은 신호 있음·크로스피드 켬·48000 초과 (`2xrl:15505`). 장치 동작은 미확인 |
| `0x1111`은 dacctl이 보내지 않음 | 사용자 결정으로 보냄 (연결 끊기 때) |

## 미해결 항목

1. **product string**과 serialNumber가 비어 있는지.
2. **연결 직후 동작:** DX1 II처럼 상태를 먼저 쏟아내고 읽기에 늦게 답하는지. 하트비트에 답하는지, 보내지 않으면 어떻게 되는지.
3. **`shutdownState`(`0x1111`):** 세션만 끝내는지, 전원을 끄는지.
4. **쓰기 에코:** 설정을 쓰면 장치가 같은 명령으로 새 값을 보내는지. 볼륨 단계를 바꾸면 장치가 볼륨 값을 새 단계로 다시 세는지(공식 앱은 마지막 값을 새 단계로 다시 읽음).
5. **UAC 전환·장면 불러오기·깨우기:** USB에서 빠졌다 다시 나타나는지 (DX1 II는 깨울 때 그럼).
6. **입력·출력 옵션에서 지금 항목을 뺄 때** 장치가 입력·출력을 바꾸는지. 옵션 밖의 입력·출력을 `0x7104`/`0x7105`로 고르면 어떻게 되는지 (공식 설정 탭과 dacctl은 막지 않음).
7. **PEQ 밴드 수:** 장치의 기본 설정이 보고하는 `filterNum`과 11번째 밴드가 실제로 동작하는지. 밴드 수 밖의 밴드를 켜면 장치가 쓰는지.
8. **플래시 저장:** `0x9xxx` 값 쓰기가 전원을 껐다 켜도 남는지, 슬롯 선택·켬이 남는지.
9. **`0x1112` L/R 마스크**를 DX9D가 보고하는지. **업로드 머리 2**(totalFrameLen 2, curFrame 1)의 뜻.
10. **화면(Screen) Normal/Inverted**(`0x713B`)가 무엇을 바꾸는지 (공식 화면 흉내는 Inverted에서 L/R 레벨 자리를 바꿈, `2xrl:14191–14230`).
11. **DSD 바이패스**(`0x713F`)의 정확한 동작 (볼륨·PEQ·크로스피드를 건너뛰는지).
12. **설정 블록 curFrame**이 0부터인지 1부터인지 (공식 웹앱은 둘 다 받음).
13. **미리 듣기 상태에서의 저장:** 공식 웹앱이 미리 듣기(`0x7137`)를 켠 채 남긴 장치에 dacctl이 Apply하면 저장되는지.
14. **필터 종류 2–5의 실제 동작:** 로우·하이 패스의 게인 무시, 셸프의 Q 해석.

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

같은 표를 DX5 II도 씁니다 (공식 웹앱 모듈 24729, [TOPPING HID](hid.md#프리앰프-값)). dacctl은 쓸 때 음수 쪽(공통 `peq::PREAMP_TABLE`)만 쓰고, 양수 쪽은 설정을 만들 때 복사본의 프리앰프를 공식 앱처럼 표로 다시 읽고 쓰는 데만 씁니다 (`PREAMP_POSITIVE`, `official_copy`).

## 실기기 확인 기록

없음.
