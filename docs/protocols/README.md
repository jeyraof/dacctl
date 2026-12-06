# 장비 프로토콜 문서

dacctl이 지원하거나 지원할 장비의 제어 프로토콜을 정리한 문서입니다.
**이 문서들이 프로토콜의 기준입니다.** `dacctl-core` 구현과 다른 언어로 만드는 앱(Kotlin, Swift 등)은 모두 이 문서를 따릅니다.

## 장비 목록

지원 장비 표는 여기 하나만 둡니다. 제조사마다 표가 따로 있어서, 모델을 추가할 때는 그 제조사의 표만 고칩니다.

- **단계:** L0 조사 → L1 문서화 → L2 구현 → L3 실기기 검증. 정의는 [아키텍처 문서](../architecture.md#장비-지원-단계)에 있습니다.
- **검증:** **Verified**는 L3(dacctl로 실제 장비를 읽고 쓰는 것까지 확인, 코어의 `verified: true`), **Unverified**는 L2(공식 자료로 구현했지만 실기기로 확인하지 않음)입니다.
  웹앱은 Unverified 모델을 사이드바의 "Unverified" 묶음에 두고, 연결하면 보고를 부탁하는 안내를 보여 줍니다.
  승격 절차는 [새 장비 추가 안내서](../adding-a-device.md#verified와-unverified)에 있습니다.

### iBasso

코어: `crates/dacctl-core/src/devices/ibasso/`. 프로토콜이 둘이라 표도 프로토콜마다 하나씩 둡니다.

프로토콜: [iBasso HID8](ibasso/hid8.md) (`hid8.rs`).

| 모델 | 전송 | 문서 | 단계 | 검증 |
| --- | --- | --- | --- | --- |
| DC-Tonfa | USB HID | [ibasso/dc-tonfa.md](ibasso/dc-tonfa.md) | L3 실기기 검증 | Verified |
| DC-Elite | USB HID | [ibasso/dc-elite.md](ibasso/dc-elite.md) | L3 실기기 검증 (동축 출력 쓰기 미시험) | Verified |
| DC07 Pro | USB HID | [ibasso/dc07-pro.md](ibasso/dc07-pro.md) | L2 구현 (공식 웹앱 기준) | Unverified |
| DC07 Ultra | USB HID | [ibasso/dc07-ultra.md](ibasso/dc07-ultra.md) | L2 구현 (공식 웹앱 기준, DRE는 노출 안 함) | Unverified |
| DC-Nunchaku | USB HID | [ibasso/dc-nunchaku.md](ibasso/dc-nunchaku.md) | L2 구현 (공식 웹앱 기준) | Unverified |

프로토콜: [iBasso HID64](ibasso/hid64.md) (`hid64.rs`, 리포트 `0x4B`).

| 모델 | 전송 | 문서 | 단계 | 검증 |
| --- | --- | --- | --- | --- |
| DC04 Ultra | USB HID | [ibasso/dc04-ultra.md](ibasso/dc04-ultra.md) | L2 구현 (공식 웹앱 기준, 10밴드 PEQ Custom 1–3) | Unverified |
| Macchiato | USB HID | [ibasso/macchiato.md](ibasso/macchiato.md) | L2 구현 (공식 웹앱 기준, 10밴드 PEQ Custom 1–3) | Unverified |
| D18 | USB HID | [ibasso/d18.md](ibasso/d18.md) | L2 구현 (공식 웹앱 기준, 10밴드 PEQ Custom 1–3) | Unverified |

### NiceHCK

프로토콜: [WalkPlay HID](walkplay/hid.md). 코어: `crates/dacctl-core/src/devices/nicehck/`.

| 모델 | 전송 | 문서 | 단계 | 검증 |
| --- | --- | --- | --- | --- |
| Octave | USB HID | [nicehck/octave.md](nicehck/octave.md) | L3 실기기 검증 (디지털 필터, 채널 밸런스, 10밴드 PEQ) | Verified |

### FiiO

프로토콜: [FiiO HID](fiio/hid.md). 코어: `crates/dacctl-core/src/devices/fiio/`.

| 모델 | 전송 | 문서 | 단계 | 검증 |
| --- | --- | --- | --- | --- |
| BTR25 | USB HID | [fiio/btr25.md](fiio/btr25.md) | L3 실기기 검증 (EQ 켬/끔, 프리셋, 10밴드 PEQ와 필터 종류, 전체 게인) | Verified |

## 공통 프로토콜 문서

- [iBasso HID8](ibasso/hid8.md): DC-Tonfa, DC-Elite, DC07 Pro, DC07 Ultra, DC-Nunchaku가 쓰는 8바이트 HID 프로토콜
- [iBasso HID64](ibasso/hid64.md): DC04 Ultra, Macchiato, D18이 쓰는 리포트 `0x4B` 프로토콜 (63바이트, 명령 `0x3F`가 HID8 그룹 명령을 실어 나름)
- [WalkPlay HID](walkplay/hid.md): NiceHCK Octave 등 여러 브랜드의 DSP 동글이 쓰는 리포트 `0x4B` 프로토콜
- [FiiO HID](fiio/hid.md): FiiO BTR25 등이 쓰는 리포트 `0x07` 프로토콜 (`AA 0A` / `BB 0B` 프레임, CRC-8)

## 작성 규칙

- 새 장비는 [`_template.md`](_template.md)를 복사해서 시작합니다. 여러 모델이 같은 프로토콜을 쓰면 공통 문서와 모델별 문서로 나눕니다.
- 바이트는 16진수 대문자 두 자리로 씁니다 (`19 30 CF 00`). 10진수가 필요하면 괄호로 함께 적습니다.
- 모든 사실에 **출처와 검증 상태**를 붙입니다. 추정은 "추정", 확인 안 된 것은 "미확인"이라고 명시합니다.
- 제조사 코드나 바이너리를 옮겨 적지 않습니다. 동작을 사실관계(바이트 표, 순서, 규칙)로 기술합니다.
- 알 수 없는 것은 각 문서의 "미해결 항목"에 모아 둡니다.
