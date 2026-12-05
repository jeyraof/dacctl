# dacctl

여러 제조사의 USB/Bluetooth DAC·앰프를 제어하는 개인용 도구입니다.
제조사 공식 앱이 없거나 불편한 플랫폼에서도 같은 설정을 바꿀 수 있게 하는 것이 목표입니다.

- **웹 우선**: PC(Windows, macOS, Linux)에서는 Chrome 웹앱으로 제공합니다.
- **공통 프로토콜 코어**: 장비 프로토콜은 Rust 크레이트 `dacctl-core` 하나에 구현하고,
  웹(WASM), 데스크톱, 모바일 앱이 모두 이를 가져다 씁니다.

웹앱: **https://dac.leejaeyoung.org** (PC의 Chrome 또는 Edge에서 장비를 USB로 연결해 쓰세요)

## 지원 장비

| 제조사 | 모델 | 전송 | 단계 |
| --- | --- | --- | --- |
| iBasso | DC-Tonfa | USB HID | L3 실기기 검증 |
| iBasso | DC-Elite | USB HID | L3 실기기 검증 |
| NiceHCK | Octave | USB HID | L3 실기기 검증 |
| FiiO | BTR25 | USB HID | L2 진행 중 (EQ 켬/끔, 프리셋 선택) |

단계: L0 조사 → L1 문서화 → L2 코어 구현 → L3 실기기 검증. 자세한 정의는 [아키텍처](docs/architecture.md#장비-지원-단계)를 보세요.

## 구조

```
docs/
  architecture.md        계층 구조, 플랫폼별 제약, 새 장비 추가 절차
  adding-a-device.md     새 장비 추가 안내서 (조사부터 실기기 검증까지, 만난 함정 목록)
  protocols/             장비별 프로토콜 문서 (기준 문서)
crates/
  dacctl-core/           sans-IO 프로토콜 코어 (Rust)
  dacctl-wasm/           코어의 wasm-bindgen 바인딩
apps/
  web/                   Chrome 웹앱 (WebHID, Vite + TypeScript)
```

## 개발

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt
cargo check -p dacctl-core --target wasm32-unknown-unknown   # 웹 빌드 가능 여부

cd apps/web && pnpm install
pnpm dev    # 개발 서버. 장치 없이 보려면 ?demo=tonfa, ?demo=elite, ?demo=octave, ?demo=btr25
pnpm test
pnpm build
```

웹앱 빌드에는 `wasm32-unknown-unknown` 타깃과 버전이 맞는 `wasm-bindgen` CLI가 필요합니다.
자세한 내용은 [아키텍처 문서](docs/architecture.md#웹앱-appsweb)를 보세요.

`main`에 푸시하면 GitHub Actions([`.github/workflows/pages.yml`](.github/workflows/pages.yml))가 테스트하고 빌드해서
GitHub Pages(https://dac.leejaeyoung.org)에 배포합니다.

## 주의

비공식 개인 프로젝트이며 각 제조사와 관련이 없습니다. 제품명은 각 소유자의 상표입니다.
