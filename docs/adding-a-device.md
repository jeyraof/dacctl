# 새 장비 추가 안내서

새 DAC·앰프를 dacctl에 추가할 때 따르는 절차입니다. iBasso DC-Tonfa·DC-Elite(HID8)와 NiceHCK Octave(WalkPlay HID)를 추가하면서 정리했습니다.
단계 정의(L0 ~ L3)는 [아키텍처 문서](architecture.md#장비-지원-단계)에 있습니다.

## 진행 방식

- **한 번에 한 단계씩.** 조사 → 문서 → 구현 → 실기기 검증 순서로 가고, 단계마다 결과를 문서에 남깁니다.
- **실기기 검증은 사용자가 합니다.** 장비를 조작하고 dacctl의 Protocol log를 복사해서 건네줍니다.
  요청할 때는 무엇을 누르고, 어떤 TX가 나가고, 어떤 RX가 와야 하는지를 미리 적어 둡니다. 로그를 받으면 기대와 다른 바이트부터 봅니다.
- **사실이 나오면 바로 반영합니다.** 프로토콜 문서(출처·날짜·검증 상태)와 테스트(실기기 바이트)에 함께 반영합니다.

## Verified와 Unverified

웹앱은 모델을 둘로 나눠 보여 줍니다. 코어의 `DeviceModel.verified`가 기준입니다.

| 구분 | 단계 | 뜻 | 웹앱 |
| --- | --- | --- | --- |
| **Unverified** | L2 | 공식 자료(공식 웹앱, APK 등)로 구현하고 테스트를 통과했지만 실제 장비로 확인하지 않음. `verified: false` | 사이드바 "Unverified" 묶음. 열면 보고를 부탁하는 안내와 GitHub 링크 |
| **Verified** | L3 | dacctl로 실제 장비를 읽고 쓰는 것까지 확인함. `verified: true` | 사이드바 "Supported" 묶음. 이름 옆에 확인 표시 |

동작은 똑같습니다. Unverified 모델도 장치 선택 창 필터에 들어가고, 사이드바에서 열 수 있고, 모든 설정을 씁니다.
그래서 Unverified로 추가하는 모델도 [장비 안전 수칙](../CLAUDE.md#장비-안전-수칙)을 똑같이 지켜야 합니다. 공식 앱이 보내는 프레임만 보내고, 범위를 확신할 수 없는 값은 UI 범위에서 뺍니다.

**Verified로 올리는 방법.** 둘 중 하나로 실기기 근거가 생기면 올립니다.

1. 사용자가 장비로 [L3 실기기 검증](#l3-실기기-검증)을 합니다.
2. 누군가 [장비 보고](https://github.com/jeyraof/dacctl/issues/new?template=device-report.yml)(`.github/ISSUE_TEMPLATE/device-report.yml`)를 올립니다.
   첨부한 Protocol log에서 초기 조회 응답이 문서대로 해석되고, 쓰기 하나 이상이 장치에 반영된 것(쓰기 뒤 다시 읽은 값)이 확인되어야 합니다.
   로그만으로 판단할 수 없으면 보고자에게 L3 단계 중 필요한 것을 부탁합니다.

올릴 때 함께 바꾸는 것:

- 모델 문서의 단계와 "실기기 확인 기록" (날짜, 출처: 사용자 또는 이슈 번호, 펌웨어 버전).
- 드라이버 테스트에 로그의 실기기 바이트를 그대로 넣습니다 (출처 주석).
- 모델 정의의 `verified: true`.
- [장비 목록](protocols/README.md#장비-목록)에서 그 제조사 표의 단계와 검증 칸.

## L0 조사

### 1. 자료 찾기 (우선순위 순)

| 자료 | 쓰임 | 예 |
| --- | --- | --- |
| 공식 웹앱 (WebHID, Web Bluetooth, WebUSB) | **1차 자료.** 제조사가 쓴 프레임·순서·해석이 그대로 있음 | ibasso.com/uac, app.nicehck.cn |
| 공식 Android 앱 (APK) | 웹앱이 없을 때. 화면 이름과 기능 목록 확인에도 씀 | iBasso UAC, NICEHCK 앱 |
| 커뮤니티 구현 | 교차 확인. 실기기 캡처가 있으면 특히 유용 | [devicePEQ](https://github.com/jeromeof/devicePEQ) (0BSD), [ibasso-control](https://github.com/dum1pr0/ibasso-control) (MIT) |
| 리뷰, 제품 설명서 | 하드웨어 사실: 칩, 물리 스위치, 마이크 조건 등 | Octave 마이크는 3.5 mm 4극에서만 |

공식 웹앱 번들을 볼 때:

- **사본 위치:** 저장소 밖 임시 폴더에 내려받습니다. 제조사 코드는 저장소에 넣지 않습니다.
- **찾을 것:** `requestDevice`, `sendReport`, `sendFeatureReport`, `receiveFeatureReport`, `transferOut`, `vendorId`/`productId`, 명령 상수 표, 응답 파서를 찾습니다.
- **서버에서 오는 정보:** 장비 목록이나 기능 목록, 프리셋이 서버 API에서 올 수 있습니다 (NiceHCK). 제조사 서버 API를 직접 호출하는 것은 권한 시스템이 막을 수 있습니다.
  그럴 때는 사용자에게 공식 앱 화면의 스크린샷을 부탁하거나, 공식 앱으로 설정한 뒤 dacctl로 읽어 값을 얻습니다.
- **커뮤니티 구현과 다를 때:** 공식 구현을 따르고, 차이는 문서의 "미해결 항목"에 적습니다. 실기기로 확인한 뒤 "해결된 항목"으로 옮깁니다.

### 2. 연결된 장비 직접 보기 (macOS, 읽기만)

| 명령 | 알 수 있는 것 |
| --- | --- |
| `system_profiler SPUSBHostDataType` | VID/PID, 제품명, 제조사 |
| `ioreg -r -c IOHIDDevice -l -w0` | HID 리포트 설명자(`ReportDescriptor`), 리포트 크기. 리포트 ID와 크기를 풀어서 확인 |
| `ioreg -r -n <제품명> -l -w0` | USB 인터페이스 구성 (HID, 오디오 출력·입력 유무) |
| `system_profiler SPAudioDataType` | 오디오 입·출력 채널 |

장비에는 아무것도 보내지 않습니다.

### 3. 정할 것

- **전송 방식과 식별 정보:** USB HID / BLE / USB 벤더 전송, VID/PID, 리포트 ID와 크기.
- **기존 계열인지:** iBasso HID8, WalkPlay HID처럼 같은 칩·솔루션을 쓰는 장비가 많으면 공통 문서와 드라이버를 다시 씁니다.
  WalkPlay는 공식 NiceHCK 도구 하나가 여러 브랜드 장비를 지원합니다.
- **기능 목록:** 공식 앱이 보여 주는 기능 목록. 게인처럼 물리 스위치인 것은 소프트웨어 설정에서 뺍니다.
- **지원할 수 없으면:** 조사 결과 지금은 지원할 수 없는 모델(레지스터 명령, HID가 아닌 전송, 제조사 서버에만 있는 정보 등)은
  그 제조사 `mod.rs`의 `UNSUPPORTED`에 한 줄(`UnsupportedModel`: id, 이름, 목록의 이름 아래에 한 줄로 들어갈 요약(`summary`, 영어 24자 안팎, 같은 이유끼리 공유),
  UI에 보일 짧은 영어 이유(한두 문장), 아는 경우 공식 앱의 product string)로 넣고,
  [장비 목록](protocols/README.md#장비-목록)의 그 제조사 "지원하지 않는 모델" 표에 이유와 출처를 적습니다. 웹앱 사이드바의 "Unsupported" 묶음에 나옵니다.
  공개된 공식 제품 사진이 있으면 지원 모델처럼 `apps/web/src/assets/devices/<brand>/<model>.webp`로 넣습니다 (없으면 목록에 중립적인 그림이 나옴).
  공개된 제품 정보가 없는 제품(공식 앱의 베타 전용 등)은 넣지 않습니다. 나중에 지원하게 되면 `UNSUPPORTED`와 그 표에서 빼고 `MODELS`에 넣습니다.

## L1 문서화

- **공통 프로토콜**(여러 모델·브랜드)은 `docs/protocols/<protocol>/`에 씁니다. 예: `walkplay/hid.md`.
- **모델별 문서**는 `docs/protocols/<vendor>/<model>.md`에 씁니다. [`_template.md`](protocols/_template.md)에서 시작합니다.
- **출처와 검증 상태:** 모든 사실에 "공식 웹앱", "실기기 확인", "추정", "미확인" 같은 출처와 검증 상태를 붙입니다.
- **쓰는 방식:** 동작을 바이트 표, 순서, 규칙으로 씁니다. 제조사 코드는 옮겨 적지 않습니다.
- **앱별 메뉴 이름 표:** 공식 웹, 공식 Android, dacctl의 이름을 나란히 적습니다. 같은 필드를 앱마다 다르게 부르거나 켬·끔의 뜻이 반대인 경우가 있었습니다.
- **목록 갱신:** [장비 목록](protocols/README.md#장비-목록)에서 그 제조사의 표에 한 줄을 추가합니다. 장비 표는 이것 하나뿐입니다 (`README.md`, `docs/architecture.md`는 링크만 둠).

## L2 구현

### 코어 (`crates/dacctl-core`)

- **위치:** 제조사마다 `devices/<brand>/` 폴더가 있습니다. 모델을 추가할 때는 그 폴더만 고칩니다.
  - 등록: 제조사의 `mod.rs`에 있는 `MODELS`에 한 줄로 추가합니다. `registry.rs`가 제조사 목록을 이어 붙이고, 장치 선택 창 필터(`hid_filters()`)도 여기서 만들어집니다.
    `registry.rs`와 `devices/mod.rs`는 새 제조사를 추가할 때만 고칩니다.
  - 모델 정의: `devices/<brand>/<model>.rs`. 예: `nicehck/octave.rs`(WalkPlay `Profile`), `fiio/btr25.rs`(FiiO `Profile`). 제조사 VID는 `mod.rs`의 `VENDOR_ID`.
  - 식별: PID를 알면 `hid_ids`에 적습니다. 공식 앱이 product string으로 모델을 고르고 PID를 모르면 `name_filters`(예: FiiO `APP_FILTERS`)와 `product_names`로 찾습니다.
    이 필터는 장치 선택 창에도 들어가므로 공식 앱의 필터에서 부트로더·복구 장치를 뺀 것만 둡니다.
    공식 앱이 정규화한 이름의 일부로 모델을 고르면(TOPPING: 여러 모델이 PID 하나를 같이 씀) 그 제조사의 규칙을 레지스트리의 `NAME_RULES`에 두고,
    모델은 `product_names`에 공식 규칙의 패턴을 적습니다 ([TOPPING HID](protocols/topping/hid.md#모델-식별)).
  - 한 제조사 전용 프로토콜: `devices/<brand>/<protocol>.rs`. 예: `ibasso/hid8.rs`, `fiio/hid.rs`.
  - 여러 제조사가 쓰는 프로토콜: `devices/<protocol>.rs`. 예: `walkplay.rs`.
  - 모델 id는 `<brand>.<model>`이고 소문자, 숫자, `-`만 씁니다 (웹앱이 사진과 시뮬레이터를 이 id로 찾음).
  - `verified`: 실기기로 확인하기 전에는 `false`입니다 ([Verified와 Unverified](#verified와-unverified)).
- **초기 조회 (`init_requests`):** 공식 앱의 초기 조회 순서를 그대로 따릅니다.
- **요청 (`Request`)**
  - 응답은 `ReplyMatch::Bytes { report_id, bytes }`로 짝짓습니다. 명령 바이트에 더해, 같은 명령의 응답을 구분하는 바이트(밴드 번호, 채널)도 봅니다.
    공식 앱이 보낸 뒤 `receiveFeatureReport`로 응답을 읽는 장비(Fosi Audio)는 `ReplyMatch::Feature { report_id, bytes }`를 씁니다. 러너가 그 기능 리포트를 읽어 리포트 ID를 떼고 `handle_input`에 넘깁니다.
  - `timeout_ms`/`retries`를 둡니다. 응답이 가끔 빠져서 1회 재시도가 실제로 필요했습니다.
  - 장치가 연속 프레임을 놓치면 `settle_ms`를 둡니다 (WalkPlay 20 ms, DAC 설정 변경 뒤 700 ms).
  - 앞 응답을 보고 정해지는 요청(밴드 수를 읽은 뒤의 밴드 읽기 등)은 `take_requests`로 넘깁니다. 러너는 요청마다(초기 조회, 설정 변경, EQ 적용) 이것을 불러 먼저 보냅니다.
  - 공식 앱이 연결해 있는 동안 하트비트를 보내면 `Driver::keepalive`로 주기와 요청을 돌려줍니다. 러너가 초기 조회 뒤 그 주기로 보냅니다 (TOPPING).
    연결을 끊을 때 보내는 명령은 뜻을 확인하기 전에는 보내지 않습니다 (TOPPING `1111`).
  - 공식 앱이 장치 설명자의 출력 리포트 길이까지 채워 보내는데 그 길이를 모르면 `Packet::HidOutputPadded`로 플랫폼에 맡깁니다 (FiiO 어댑터 경로).
- **입력 (`handle_input(report_id, data)`):** 다른 리포트 ID(미디어 키 등)는 무시합니다.
- **쓰기 (`set`):** 여러 필드를 한 프레임에 쓰는 장비는 read-modify-write로 씁니다. 현재 값을 모르면 `NotReady`를 돌려줍니다.
- **설정 (`SettingSpec`)**
  - 기존 `SettingId`를 다시 씁니다. 의미가 다를 때만 새로 만듭니다.
  - 범위는 **장치가 실제로 제대로 처리하는 값만** 둡니다. 예: Octave 밸런스 ±47 dB, 마이크 게인 1.5 dB 단계, Elite PCM Trim 0 ~ −2 dB.
  - 소수가 필요하면 `Unit`(기호, 소수 자릿수)을 씁니다.
- **EQ:** `DeviceModel.eq`(`EqSpec`), `Driver::eq`/`set_eq`, 공식 프리셋(`EqSpec.presets`, 장치가 저장하는 번호 포함)을 씁니다.
  계산된 값은 보내기 전에 범위를 검사합니다 (Q2.30 계수 오버플로).
- **테스트 기대값**
  - 쓰기 프레임: 공식 앱이 실제로 보내는 바이트를 그대로 씁니다.
  - 입력 리포트: 실기기 로그의 바이트를 그대로 쓰고, 출처와 날짜를 주석으로 남깁니다.

### 웹 (`apps/web`)

- **화면:** 코어 메타데이터로 자동으로 만들어지므로, 보통은 웹 코드를 고칠 필요가 없습니다.
  "놓을 때만 쓰기" 같은 장비별 동작만 `controls.ts`에 넣습니다.
- **한국어 이름:** 웹앱은 영어와 한국어로 보이고, 코어의 영어 이름은 `src/core-text.ts`가 옮깁니다 ([아키텍처 문서](architecture.md#웹앱-appsweb)의 "언어").
  새 설정(`SettingSpec.key`), 기존 키의 새 영어 이름(키를 영어 이름별 표로 바꿈), 새 선택지(`Choice.key`), 지원하지 않는 모델의 새 이유(`summary`와 번역한 `reason`)에는
  한국어를 넣어야 합니다. 디지털 필터·EQ 프리셋 이름처럼 `NAMED_CHOICES` 설정의 선택지는 이름이라 옮기지 않으므로 고칠 것이 없습니다.
  빠지면 `test/core-text.test.ts`가 무엇이 빠졌는지 이름을 대며 실패합니다. 이 파일은 모든 제조사가 같이 쓰는 몇 안 되는 파일입니다.
  한국어는 해요체가 아닌 명사형 이름표로 짧게 쓰고("화면 꺼짐 시간", "항상 켜짐"), 용어는 문서와 맞춥니다. 웹앱의 다른 문구를 바꾸거나 더하면 `src/i18n.ts`의 `en`과 `ko`를 함께 고칩니다.
- **제품 사진:** 사이드바 목록, 시작 화면의 카드와 타일, 장치 헤더에 씁니다. 사용자에게 사진 주소를 받아 배경을 투명하게 하고 여백을 잘라
  정사각형 320px WebP로 `src/assets/devices/<brand>/<model>.webp`에 넣습니다 (모델 id `<brand>.<model>`과 같은 경로, 코드 수정 없음).
  원본 주소는 같은 폴더의 `README.md` 표에 적습니다. 사진이 없으면 이름만 나옵니다.
- **시뮬레이터:** 제조사 모듈 `src/mocks/<brand>.ts`의 `SIMULATORS`에 모델 id로 등록하고 `?demo=<모델 id>`로 엽니다.
  여러 제조사가 쓰는 프로토콜의 시뮬레이터는 `src/mocks/<protocol>.ts`에 둡니다 (예: `walkplay.ts`). 새 제조사만 `src/mocks/index.ts`에 추가합니다.
  문서에 적힌 응답과 실기기에서 잡은 응답 형식대로 답하게 합니다. 줄임 이름(`alias`)은 예전 링크용이라 새 모델에는 두지 않습니다.
  FiiO 시뮬레이터(`MockFiioLink`)는 옵션(`FiioSimOptions`: 리포트 ID, 프레임 길이, 응답 형식, 밴드 수, 프리셋, 스위치 등)으로 모델마다 한 줄씩 등록합니다.
  시뮬레이터가 지어낸 값(내장 프리셋의 밴드 값 등)은 주석에 지어낸 값이라고 적습니다.
  시작 화면은 "Every model below opens in a simulator"라고 쓰고 모든 모델에 "Try simulator"를 두므로, 새 모델에도 시뮬레이터가 있어야 합니다 (`test/start.test.ts`가 확인).
- **테스트:** 실제 wasm과 시뮬레이터로 하는 러너 테스트를 제조사 파일 `test/<brand>.test.ts`에 추가합니다 (없으면 만들고 `beforeAll(initWasm)`).
  `test/session.test.ts`는 러너 자체의 테스트입니다.
- **화면 확인:** 헤드리스 Chrome으로 `?demo=<model>`을 열어 스크린샷을 찍고, CDP로 조작해 나가는 프레임을 확인합니다.

## L3 실기기 검증

사용자에게 한 단계씩 부탁합니다. 매 단계 기대 TX/RX를 미리 적어 둡니다.

1. **연결과 조회만:** 응답 형식을 확인합니다. 값이 몇 번째 바이트에 있는지, "길이" 바이트가 진짜인지 봅니다.
2. **되돌리기 쉬운 쓰기 하나:** 쓰고 → **Re-read**(사이드바의 새로고침 아이콘)로 다시 읽고 → 원래 값으로 되돌립니다. 소리와 상관없는 설정(필터, 화면)부터 합니다.
3. **저장 확인:** USB를 뽑았다 꽂은 뒤 조회합니다. dacctl은 다시 꽂으면 자동으로 연결하고, 로그는 새로고침해도 남습니다.
4. **효과 확인:** 실제로 소리나 화면이 바뀌는지 청감이나 관찰로 확인합니다.
5. **공식 앱과 교차 확인:** 공식 앱으로 쓰고 dacctl로 읽거나, 그 반대로 합니다.
   두 탭이 같은 장비를 동시에 열 수 있고, 상대 앱이 받은 응답도 dacctl 로그에 찍힙니다.
6. **값 처리 방식:** 여러 값을 써 보고 다시 읽어서, 장치가 반올림·무시·제한하는 값이 있는지 확인합니다.

결과를 문서의 "실기기 확인 기록"과 테스트에 반영하고, 모델을 `verified: true`로 바꾸고, 장비 표의 단계와 검증 칸을 갱신합니다 ([Verified와 Unverified](#verified와-unverified)).

## 지금까지 만난 함정

| 함정 | 사례 | 대응 |
| --- | --- | --- |
| 응답 헤더가 모델마다 다름 | Elite 응답은 `byte1..2`가 `00 FF` | 응답은 명령 바이트로 짝짓기 |
| 장치가 요청·응답 버퍼를 재사용 | WalkPlay 응답의 뒤쪽은 이전 내용. "길이" 바이트도 남은 값. 밸런스 응답 `byte4`도 남은 값 | 장치가 실제로 쓰는 바이트만 읽기. 로그로 확인 |
| WebHID가 짧은 출력 리포트를 그대로 보냄 | 장치 버퍼 뒤쪽에 이전 프레임이 남음 | 공식 앱과 같은 바이트, 같은 길이로 보내기 |
| 쓰기 에코 | iBasso는 에코가 오고, WalkPlay는 안 옴. FiiO는 `AA 0A` 헤더로 되풀이 | 에코를 상태에 반영하지 않기 (늦은 에코가 새 값을 되돌림). 쓰기가 빠지는 장비는 에코를 쓰기 확인에만 쓰기 |
| 장치가 값을 바꾸거나 무시 | Elite PCM Trim −3 dB 무시, Octave 마이크 게인 1.5 dB 반올림, 밸런스 48 ~ 50 dB 이상 동작 | 여러 값을 써서 읽어 보고, UI 범위를 실제 동작 값으로 |
| 공식 앱 표시가 장치 상태가 아님 | iBasso Android 앱이 기억해 둔 값을 표시 | 장치 응답을 기준으로 |
| 공식 앱의 해석이 틀림 | 웹앱이 Elite Codec 자발 보고를 Tonfa 배치로 해석. Volume Key Control 켬 = 실제로는 잠금 | 실기기 동작에 맞춰 이름과 의미를 정하기 |
| 쓸 때마다 플래시 저장 | WalkPlay EQ 적용 | 명시적인 "적용" 버튼으로만 쓰기 |
| 계산 값 범위 초과 | 게인이 크고 Q가 낮으면 EQ 계수가 Q2.30을 넘음 | 보내기 전에 검사하고 거부 |
| 반올림 규칙 차이 | 공식 앱은 JS `Math.round`, 계수는 반올림 전 값으로 계산 | 같은 규칙으로 맞추고, 실기기 바이트와 일치하는지 테스트 |
| 이름은 앱에, 번호만 장치에 | WalkPlay 사용자 프리셋 이름은 브라우저 저장소에, 장치에는 번호 | 장치 상태는 번호로 판단 |
| 연결할 때 USB 구성 결정 | Octave 마이크는 4극 이어폰을 꽂고 연결해야 입력 생김 | 조건을 문서에 기록 |
| 응답이 가끔 빠짐 | Octave: 300 ms 안에 응답 없음. BTR25: 읽기 응답이 몇 초 늦게 몰려오고, 쓰기 프레임 자체가 빠짐 | 재시도. 응답은 명령과 항목 번호(밴드 등)까지 보고 짝짓기. 쓰기는 에코를 기다렸다가 없으면 다시 보내기 |
| 응답에 요청의 정보가 없음 | BTR25 응답의 시퀀스는 항상 `00 00`, CRC는 `00` | 응답의 시퀀스·CRC로 짝짓거나 검사하지 않기 |
| 배터리가 있는 장비 | BTR25는 USB를 뽑아도 꺼지지 않음 | 저장 여부는 전원을 완전히 껐다 켜서 확인 |
| 공식 앱의 저장 단계가 필요 없음 | BTR25는 밴드 쓰기만으로 값이 남는데 공식 웹앱은 `0x19` 저장을 따로 보냄 | 실기기로 확인하고, 필요 없는 플래시 쓰기는 빼기 |
| 백그라운드 탭의 타이머 지연 | 대기 시간이 1초로 늘어남 | 동작에는 문제없음. 로그 해석할 때만 참고 |
| 커뮤니티 자료의 밴드 수가 틀림 | devicePEQ는 FiiO FX17·FP3·OAK NANO를 10밴드, TINY A/B·JIEZI를 5밴드로 적었지만 제품 페이지는 8밴드, 10밴드 | 밴드 수는 제품 페이지에서 확인하고, 드라이버는 장치가 보고한 밴드 수가 모델과 다르면 EQ를 건드리지 않기 (FiiO 드라이버의 밴드 수 검사) |
| 공식 앱이 PID가 아니라 product string으로 모델을 고름 | FiiO Control은 VID `0x2972` 전체를 열고 `HIDDevice.productName`으로 모델을 정함. 대부분의 PID는 공개 자료에 없음 | `name_filters`와 `product_names`로 식별. 필터는 공식 앱의 목록에서 부트로더·복구 장치를 뺀 것만 |
| 같은 PID, 모델마다 다른 명령 표 | TOPPING은 DX1 II·DX5 II·E50 II·DX9 Discrete·D900이 `152A:8750` 하나를 같이 쓰고, `0x7127`이 DX5 II에서는 장치 이름, D900에서는 USB 선택, `0x712E`가 DX5 II에서는 펌웨어 업데이트, E50 II에서는 장면 저장 | product string 규칙으로 모델을 먼저 정하고, 명령 표와 금지 명령 목록은 모델 파일과 모델 문서에 두기. 공통 층에는 모델과 상관없는 명령만 |
| 공식 앱 안에서 해석이 엇갈림 | TOPPING PEQ 필터 종류 번호 2–5를 한 모듈은 LP·HP·LS·HS, 다른 모듈은 LS·HS·LP·HP로 읽음 | 확인될 때까지 사용자가 그 값을 고르지 못하게 하고, 장치에서 읽은 값은 그대로 되돌려 쓰기 |
| 커뮤니티 구현의 명령 이름이 틀림 | devicePEQ는 FiiO BTR17·K17·K19의 "저장"을 `0x21`로 적었지만 공식 앱에서 `0x21`은 공장 초기화 | 명령의 뜻은 공식 앱으로 확인. 커뮤니티 구현의 명령은 공식 앱이 같은 용도로 보낼 때만 씀 |
