# dacctl 아키텍처

## 목표

1. **웹 우선.** 모든 장비의 1차 목표는 PC(Windows, macOS, Linux)의 Chrome에서 동작하는 웹앱입니다.
2. **프로토콜은 한 곳에.** 장비 프로토콜은 Rust 크레이트 `dacctl-core` 하나에만 구현하고, 모든 플랫폼이 이를 가져다 씁니다.
3. **네이티브 앱은 필요할 때.** 데스크톱(Windows/macOS/Linux)이나 모바일(Android/iOS) 앱이 필요해지면,
   코어는 그대로 두고 플랫폼 층만 새로 만듭니다.

## 계층 구조

```
┌──────────────────────┬──────────────────────┬──────────────────────┐
│ Web (Chrome)         │ Desktop              │ Mobile               │  UI
│ TypeScript UI        │ Tauri 등             │ Kotlin / Swift UI    │
├──────────────────────┼──────────────────────┼──────────────────────┤
│ dacctl-wasm          │ dacctl-native        │ dacctl-ffi (UniFFI)  │  바인딩 + I/O 러너
│ + WebHID / Web BT    │ hidapi / btleplug    │ + OS USB / BLE API   │
├──────────────────────┴──────────────────────┴──────────────────────┤
│ dacctl-core: 장비 모델, 설정 정의, 프레임 생성·해석, 상태          │  프로토콜 코어
│ (sans-IO: I/O, async, 타이머, 플랫폼 의존성 없음)                   │
└────────────────────────────────────────────────────────────────────┘
```

### 프로토콜 코어: `dacctl-core` (sans-IO)

코어는 **바이트를 만들고 바이트를 해석할 뿐, 직접 보내거나 받지 않습니다.**
WebHID는 비동기 JS, hidapi는 블로킹 C API, Android는 `UsbManager`, iOS는 CoreBluetooth입니다. 이렇게 I/O 모델이 다 다르기 때문에,
I/O를 코어 밖으로 빼야 같은 코드를 모든 곳에서 쓸 수 있습니다.

코어가 제공하는 것:

| API | 역할 |
| --- | --- |
| `models()`, `identify(info)` | 지원 장비 목록, 연결된 장비 식별 (VID/PID → product string 순) |
| `hid_vendor_ids()` | WebHID `requestDevice` 필터 등에 쓸 VID 목록 |
| `DeviceModel.settings` | 장비가 가진 설정과 값 범위·선택지·기본 라벨 (UI 자동 생성용) |
| `Driver::init_requests()` | 연결 직후 보낼 조회 목록 |
| `Driver::set(id, value)` | 설정 변경에 필요한 요청 목록 |
| `Driver::handle_input(bytes)` | 입력 리포트를 해석해 상태 갱신 목록을 돌려줌 |
| `Request` | 보낼 바이트, 응답 판별 규칙, 타임아웃, 재시도 횟수 |

설정은 제조사와 상관없이 같은 `SettingId`(예: `volume`, `digital_filter`, `balance`)로 표현합니다.
그래서 UI 컴포넌트와 프리셋을 장비 사이에서 공유할 수 있습니다.

### 플랫폼 러너

각 플랫폼은 아래 일만 하는 작은 러너를 구현합니다 (수십 줄 수준).

1. 장치를 열고 입력 리포트 수신을 시작한다. **모든 입력**을 `handle_input`에 넘긴다.
2. `Request`를 **하나씩** 보낸다. `reply`가 있으면 `is_reply`를 만족하는 입력을 `timeout_ms`만큼 기다리고,
   오지 않으면 `retries`만큼 다시 보낸다.
3. 돌아온 `Update`를 UI 상태에 반영한다.

WebHID 러너의 예 (TypeScript 의사 코드):

```ts
const driver = dacctl.open({ vendorId, productId, productName });
device.addEventListener("inputreport", (e) => {
  const bytes = new Uint8Array(e.data.buffer);
  pending?.resolveIfReply(bytes);
  applyUpdates(driver.handleInput(bytes));
});
for (const req of driver.initRequests()) await run(req);

async function run(req) {
  for (let attempt = 0; attempt <= req.retries; attempt++) {
    await device.sendReport(req.reportId, req.data);
    if (!req.expectsReply) return;
    if (await waitForReply(req, req.timeoutMs)) return;
  }
  throw new Error("no reply");
}
```

## 크레이트와 앱 구성 (계획)

| 경로 | 역할 | 상태 |
| --- | --- | --- |
| `crates/dacctl-core` | 프로토콜 코어 | **구현됨** (iBasso HID8: DC-Tonfa, DC-Elite) |
| `crates/dacctl-wasm` | `wasm-bindgen` 바인딩. JS에 코어 API 노출 | 다음 단계 |
| `apps/web` | Chrome 웹앱 (WebHID/Web Bluetooth 러너 + UI) | 다음 단계 |
| `crates/dacctl-native` | 데스크톱 러너 (hidapi, btleplug) + 테스트용 CLI | 필요 시 |
| `crates/dacctl-ffi` | UniFFI 바인딩 (Kotlin/Swift) | 필요 시 |
| `apps/desktop` | 데스크톱 앱 (Tauri 등) | 필요 시 |
| `apps/android`, `apps/ios` | 모바일 앱 | 필요 시 |

## 전송 방식별 플랫폼 지원

장비가 쓰는 전송 방식에 따라 어느 플랫폼에서 무엇을 만들 수 있는지가 정해집니다.

| 전송 | Chrome (PC) | Chrome (Android) | 데스크톱 네이티브 | Android 앱 | iOS 앱 |
| --- | --- | --- | --- | --- | --- |
| USB HID | ✅ WebHID | ❌ WebHID 없음 | ✅ hidapi | ✅ `UsbManager` | ❌ (아래 참고) |
| BLE GATT | ✅ Web Bluetooth (OS별 차이 확인 필요) | ✅ Web Bluetooth | ✅ btleplug | ✅ | ✅ CoreBluetooth |
| USB 벤더 전송 (control/bulk) | ✅ WebUSB | ✅ WebUSB | ✅ rusb | ✅ `UsbManager` | ❌ |

알아 둘 제약:

- **iOS에서는 일반 앱이 USB HID 장치(DC-Tonfa, DC-Elite 같은 USB 동글)에 직접 접근할 수 없습니다.**
  External Accessory는 MFi 인증 장비 전용이고, DriverKit은 M 시리즈 iPad에서 Apple의 별도 entitlement가 있어야 합니다.
  그래서 iOS 앱은 BLE 장비에서만 현실적인 선택지입니다. 공식 iBasso 앱이 iOS판이 없는 것도 같은 이유로 보입니다.
- **Android Chrome에는 WebHID가 없습니다.** WebUSB도 HID 인터페이스에는 접근할 수 없게 막혀 있습니다.
  그래서 USB HID 장비를 Android에서 쓰려면 네이티브 앱이 필요합니다.
- WebHID와 Web Bluetooth는 HTTPS(또는 `localhost`)에서만 동작하고, 장치 선택 창은 사용자 동작(클릭)으로만 열 수 있습니다.

## 장비 지원 단계

| 단계 | 의미 |
| --- | --- |
| L0 조사 | 공식 앱/웹앱, 커뮤니티 자료 수집 중 |
| L1 문서화 | `docs/protocols/<vendor>/`에 프로토콜 문서 작성 |
| L2 구현 | `dacctl-core`에 드라이버 구현, 공식 앱 프레임 기준 테스트 통과 |
| L3 실기기 검증 | dacctl 구현으로 실제 장비를 읽고 쓰는 것까지 확인 |

## 새 장비 추가 절차

1. **조사 (L0).** 공식 웹앱이 있으면 그 JS가 가장 좋은 자료입니다 (읽기 쉽고 제조사 구현). 없으면 Android APK를 디컴파일합니다.
   전송 방식(HID/BLE/USB)과 장치 식별 정보부터 확정합니다. 분석용 사본은 저장소 밖에 둡니다.
2. **문서화 (L1).** [`docs/protocols/_template.md`](protocols/_template.md)를 복사해 작성합니다.
   모든 사실에 출처와 검증 상태를 적습니다.
3. **구현 (L2).** `crates/dacctl-core/src/devices/<vendor>/`에 드라이버를 추가하고 `registry.rs`에 등록합니다.
   설정은 가능한 한 기존 `SettingId`를 재사용하고, 새 의미일 때만 추가합니다.
   테스트에는 공식 앱이 실제로 보내는 프레임을 그대로 기대값으로 씁니다.
4. **검증 (L3).** 조회부터 확인하고, 쓰기는 되돌리기 쉬운 설정 하나부터 시험합니다. 결과를 문서의 검증 상태에 반영합니다.

## 다음 대상

| 장비 | 전송 | 상태 |
| --- | --- | --- |
| NiceHCK Octave | 미조사 | L0 예정 |
| FiiO BTR25 | 미조사 (Bluetooth 수신기라 BLE 제어 가능성이 있으나 미확인) | L0 예정 |
