# 사용 통계 (Google Tag Manager 이벤트)

dac.leejaeyoung.org의 웹앱은 방문 통계 말고도 이벤트 세 가지를 Google Tag Manager(GTM)의 `dataLayer`에 넣습니다.
어떤 모델이 실제로 연결되는지, 지원하지 않는 장비를 누가 골랐는지, 시뮬레이터를 얼마나 쓰는지 세기 위해서입니다.

- **코드:** [`apps/web/src/analytics.ts`](../apps/web/src/analytics.ts)의 `track()`. [`main.ts`](../apps/web/src/main.ts)의 세 군데에서 부릅니다.
  테스트는 [`apps/web/test/analytics.test.ts`](../apps/web/test/analytics.test.ts).
- **웹앱이 하는 일은 `dataLayer.push`뿐입니다.** GA4로 무엇을 보낼지는 GTM 컨테이너의 트리거, 변수, 태그가 정합니다 (아래 "GTM 설정").
  컨테이너를 설정하기 전에는 이벤트가 `dataLayer`에 쌓이기만 하고 GA4로는 아무것도 가지 않습니다.

## 어느 주소에서 보내나

`index.html` `<head>`의 인라인 스크립트가 `location.hostname`이 정확히 `dac.leejaeyoung.org`일 때만 `window.dataLayer`를 만들고 GTM(`GTM-WXPJJ742`)을 불러옵니다 (`test/gtm.test.ts`).
`track()`은 `window.dataLayer`가 배열일 때만 push하므로, 그 밖의 주소(개발 서버, `vite preview`, 테스트, 다른 곳에 올린 사본)에서는 아무것도 하지 않습니다.
push가 예외를 던져도 `track()`이 삼키므로 앱 동작에는 영향이 없습니다.

광고 차단기가 `gtm.js`를 막으면 `dataLayer`는 있어도 GA4로 가지 않습니다. 숫자는 하한으로 보세요.

## 이벤트

모든 이벤트는 `dataLayer.push({ event: "<이름>", ...매개변수 })` 한 번입니다. 이름과 매개변수는 아래 표의 것뿐입니다.

### `dacctl_device_connected`

**언제:** 실제 WebHID 장치를 열고 초기 조회가 끝나 사이드바 상태가 "Connected"가 되는 순간. 장치를 열 때마다 한 번.

- 보내는 경우: Chrome 선택창에서 고른 장치, 사이드바나 시작 화면에서 고른 모델, 페이지를 열 때 이미 허용한 장치에 다시 연결할 때, 허용한 장치를 꽂아 자동으로 연결될 때.
  새로고침과 언어 전환은 페이지를 다시 불러와 장치를 다시 열므로 다시 보냅니다.
- 응답하지 않은 조회가 있어도 상태가 "Connected"가 되면 보냅니다.
- 보내지 않는 경우: "Re-read settings"(다시 읽기), 시뮬레이터, 장치를 열지 못했거나 초기 조회 중에 연결이 끊긴 경우.

| 매개변수 | 값 | 예 |
| --- | --- | --- |
| `device_model` | 모델 id | `fiio.btr25` |
| `device_vendor` | 제조사 | `FiiO` |
| `device_name` | 모델 이름 | `BTR25` |
| `device_verified` | 실기기로 확인한 모델인지 (boolean) | `true` |
| `device_firmware` | 초기 조회 중에 드라이버가 알려 준 펌웨어 버전, 없으면 `""` | `1.3.0A` (DC-Tonfa), `""` (BTR25는 펌웨어 조회에 답하지 않음) |

### `dacctl_device_unsupported`

**언제:** Chrome 선택창이 장치를 돌려줬는데 지원하는 모델이 하나도 없을 때. 화면에 "… is not supported" 또는 "… is not supported yet" 알림이 뜨는 경우입니다.
선택 한 번에 한 번 보내고, 매개변수는 알림이 말하는 장치의 것입니다 (여러 개를 골랐으면 Unsupported 목록에 있는 모델이 먼저, 없으면 첫 장치).
선택창을 그냥 닫았거나 지원하는 모델을 골랐으면 보내지 않습니다.

| 매개변수 | 값 | 예 |
| --- | --- | --- |
| `device_vid` | USB VID, `0x`와 대문자 16진 4자리 | `0x2972` |
| `device_pid` | USB PID, 같은 형식 | `0x1234` |
| `device_product` | USB 제품 문자열. 제어 문자를 빼고 앞뒤 공백을 지움, 없으면 `""` | `FIIO K17` |
| `unsupported_model` | `identifyUnsupported()`가 알아본 모델 id (사이드바 Unsupported 목록의 모델), 아니면 `""` | `fiio.k17`, `""` |

### `dacctl_simulator_opened`

**언제:** `?demo=<모델>`로 시뮬레이터가 시작될 때. 페이지를 열 때마다 한 번입니다.
시뮬레이터 중에 사이드바에서 다른 모델을 고르면 페이지를 다시 불러오므로 다시 보냅니다.

| 매개변수 | 값 | 예 |
| --- | --- | --- |
| `device_model` | 모델 id | `fiio.btr25` |
| `device_vendor` | 제조사 | `FiiO` |
| `device_name` | 모델 이름 | `BTR25` |
| `device_verified` | 실기기로 확인한 모델인지 (boolean) | `true` |

## 보내지 않는 것

- 장치 일련번호, 설정 값, EQ 데이터, Protocol log 내용(연결 과정의 줄과 브라우저·플랫폼 버전을 적은 환경 줄 포함), 오류 메시지.
- 사용자에 대한 정보 (이름, 이메일, 계정 등). 위 표의 필드만 보냅니다.
- `device_product`는 제조사가 장치 펌웨어에 넣은 USB 제품 문자열입니다. 사용자가 정하는 값이 아닙니다.

GTM과 GA4가 스스로 모으는 값(페이지 주소, 브라우저, 대략의 지역, 클라이언트 ID 쿠키 등)은 웹앱이 아니라 컨테이너와 GA4 속성의 설정을 따릅니다. 기존 방문 통계와 같습니다.

## 값 규칙

- **자기 매개변수는 늘 모두, 모르는 값은 빈 문자열.** 펌웨어를 모르면 `device_firmware: ""`, 알아보지 못한 장치면 `unsupported_model: ""`.
- **다른 이벤트의 매개변수는 `undefined`로 넣습니다.** 예를 들어 `dacctl_device_connected`는 `device_vid`, `device_pid`, `device_product`, `unsupported_model`을 `undefined`로 함께 push합니다.
  - 이유: GTM의 데이터 모델은 push를 차례로 합치고, 한 번 들어간 키는 페이지를 떠나거나 다시 push될 때까지 남습니다.
    키를 빼고 push하면 앞 이벤트의 값이 남아서, 미지원 장치 뒤에 연결한 장치의 이벤트에서도 "device_vid" 변수가 앞의 VID를 돌려줍니다.
    키를 `undefined`로 push하면 그 값이 `undefined`로 덮어써지고, GA4 이벤트 태그는 값이 `undefined`인 매개변수를 보내지 않습니다.
    그래서 트리거 하나, 태그 하나에 매개변수 아홉 개를 모두 넣어도 각 이벤트는 자기 매개변수만 보냅니다.
  - 출처: GTM 데이터 모델의 공개 구현인 Google의 [data-layer-helper](https://github.com/google/data-layer-helper) README(배열과 일반 객체가 아닌 값은 덮어씀, `undefined`도 덮어씀),
    Simo Ahava, [#GTMTips: Remember To Flush Unused Data Layer Variables](https://www.simoahava.com/gtm-tips/remember-to-flush-unused-data-layer-variables/) (`undefined`를 push하면 변수가 값을 갖지 않아 GA 히트에서 빠짐). 2026-12-06 확인.
  - 검증 상태: 문서로만 확인 (미확인). 실제 컨테이너에서는 아래 "확인" 4번으로 확인합니다.
- **빈 문자열은 그대로 GA4로 갑니다 (추정).** GA4 보고서에서 빈 값으로 보일지 `(not set)`으로 보일지는 확인하지 않았습니다.
- **길이:** GA4 한도(이벤트 이름 40자, 매개변수 이름 40자, 매개변수 값 100자)를 지킵니다. 이름은 모두 40자 이하(테스트로 확인)이고,
  문자열 값은 100자(UTF-16 코드 단위, 서로게이트 쌍 중간에서는 자르지 않음)에서 자릅니다.
- **`device_verified`는 boolean**입니다. GA4에서는 `true`/`false` 문자열 측정기준으로 보입니다 (추정).

## GTM 설정

GTM(tagmanager.google.com)의 `GTM-WXPJJ742` 컨테이너, 작업공간에서 합니다.

**먼저 필요한 것:** 컨테이너에 GA4 측정 ID(`G-…`)를 쓰는 **Google 태그**가 이미 있어야 합니다 (지금의 방문 통계).
없으면 먼저 만듭니다: 태그 → 새로 만들기 → 태그 구성 "Google 태그", 태그 ID에 GA4 측정 ID, 트리거 "Initialization - All Pages".
아래 GA4 이벤트 태그는 같은 측정 ID로 보냅니다.

### 1. 데이터 영역 변수 9개

변수 → 사용자 정의 변수 → 새로 만들기 → 변수 구성 "데이터 영역 변수(Data Layer Variable)".

- 데이터 영역 변수 이름: 매개변수 이름 그대로 (`device_model`, `device_vendor`, `device_name`, `device_verified`, `device_firmware`, `device_vid`, `device_pid`, `device_product`, `unsupported_model`).
- 데이터 영역 버전: 버전 2 (기본값).
- 기본값 설정은 켜지 않습니다. 값이 `undefined`로 남아야 GA4 태그가 그 매개변수를 뺍니다.
- 변수 이름은 알아보기 쉽게, 예: `DLV - device_model`.

### 2. 트리거

트리거 → 새로 만들기 → 트리거 유형 "맞춤 이벤트(Custom Event)", 발생 조건 "모든 맞춤 이벤트". 둘 중 하나를 고릅니다.

- **방법 A, 이벤트마다 트리거:** 이벤트 이름에 `dacctl_device_connected`, `dacctl_device_unsupported`, `dacctl_simulator_opened`를 하나씩 넣어 트리거 세 개.
- **방법 B, 트리거 하나:** 이벤트 이름 `^dacctl_`, "정규 표현식 일치 사용" 체크. 나중에 이벤트가 늘어도 그대로 잡힙니다.

### 3. GA4 이벤트 태그

태그 → 새로 만들기 → 태그 구성 "Google 애널리틱스" → "Google 애널리틱스: GA4 이벤트".

- **측정 ID:** Google 태그와 같은 `G-…`. 상수 변수로 만들어 두고 `{{GA4 측정 ID}}`처럼 쓰면 편합니다.
- **이벤트 이름:** `{{Event}}` (기본 제공 변수 "Event". 보이지 않으면 변수 → 기본 제공 변수 → 구성에서 켭니다).
  dataLayer의 이벤트 이름이 그대로 GA4 이벤트 이름이 됩니다.
- **이벤트 매개변수:** 행 추가로 "이벤트 매개변수"에 매개변수 이름, "값"에 1의 변수를 넣습니다. 예: `device_model` → `{{DLV - device_model}}`.
  - 방법 B: 태그 하나에 아홉 개 모두. 다른 이벤트의 매개변수는 `undefined`라서 보내지지 않습니다 (위 "값 규칙").
  - 방법 A: 이벤트마다 태그를 하나씩 만들고 그 이벤트의 매개변수만 넣어도 됩니다 (트리거도 그 이벤트의 것).
- **트리거:** 2에서 만든 트리거 (방법 A로 태그 하나에 모으려면 세 트리거를 모두).

### 4. 미리보기로 확인한 뒤 게시

아래 "확인"을 거친 다음 오른쪽 위 "제출" → "게시"합니다.

## GA4 맞춤 측정기준

매개변수를 보고서와 탐색 분석에서 쓰려면 GA4에 이벤트 범위 맞춤 측정기준으로 등록해야 합니다.

1. GA4 → 관리 → (속성) 데이터 표시 → 맞춤 정의 → "맞춤 측정기준 만들기".
2. 매개변수마다 하나씩, 아홉 개:
   - 측정기준 이름: 보고서에 보일 이름 (예: `Device model`, `Device vendor`, `Device name`, `Device verified`, `Device firmware`, `Device VID`, `Device PID`, `Device product`, `Unsupported model`).
   - 범위: **이벤트**.
   - 이벤트 매개변수: 매개변수 이름 그대로 (예: `device_model`).

- 등록하기 전에 받은 데이터에는 적용되지 않습니다. 이 변경을 배포하기 전에 등록해 두세요.
- 표준 속성은 이벤트 범위 맞춤 측정기준을 50개까지 만들 수 있고, 여기서 9개를 씁니다.
- 이벤트 자체는 등록하지 않아도 보고서 → 참여도 → 이벤트에 나옵니다. 표준 보고서에는 하루 이틀 늦게 나타나고, 실시간과 DebugView에는 바로 나옵니다.
- 예: 탐색 분석에서 측정기준 "이벤트 이름", "Device model", "Device firmware", 측정항목 "이벤트 수"로 모델별 연결 수를 봅니다.

## 확인

1. **GTM 미리보기 (Tag Assistant):** 작업공간의 "미리보기" → 사이트 주소에 `https://dac.leejaeyoung.org` → "Connect".
   GTM은 이 주소에서만 불러오므로 개발 서버로는 확인할 수 없습니다. 열린 창에서:
   - `https://dac.leejaeyoung.org/?demo=btr25`를 엽니다. Tag Assistant 왼쪽 목록에 `dacctl_simulator_opened`가 생기고,
     "태그" 탭에서 GA4 이벤트 태그가 "Fired", "변수" 탭에서 `DLV - device_model`이 `fiio.btr25`, "데이터 영역" 탭에서 push 내용이 보여야 합니다.
   - 실제 장치를 연결합니다. 상태가 "Connected"가 될 때 `dacctl_device_connected`가 한 번 생깁니다. "Re-read settings"를 눌러도 새 이벤트는 없어야 합니다.
   - 지원하지 않는 장비가 선택창에 보이면 골라 봅니다. `dacctl_device_unsupported`가 생깁니다.
2. **GA4 DebugView:** GA4 → 관리 → 데이터 표시 → DebugView. GTM 미리보기 중에 보낸 이벤트는 디버그 모드로 들어와 여기에 바로 보입니다.
   이벤트를 누르면 매개변수와 값이 보입니다.
3. **GA4 실시간:** 보고서 → 실시간의 "이벤트 수(이벤트 이름별)" 카드에서 `dacctl_` 이벤트를 누르면 매개변수별 값이 보입니다. 미리보기가 아닌 일반 방문도 여기에 나옵니다.
4. **값이 이어지지 않는지:** 미리보기에서 미지원 장치 이벤트 뒤에 장치를 연결하거나 시뮬레이터를 열고, 뒤 이벤트의 "변수" 탭에서 `DLV - device_vid` 등이 `undefined`인지,
   DebugView에서 그 이벤트에 `device_vid`가 없는지 봅니다 (위 "값 규칙"의 미확인 항목).
5. **브라우저 콘솔:** dac.leejaeyoung.org에서 DevTools 콘솔에 `dataLayer.filter((e) => String(e.event).startsWith("dacctl_"))`를 치면 웹앱이 넣은 이벤트가 보입니다.
