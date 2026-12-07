# dacctl

여러 제조사의 USB/Bluetooth DAC·앰프를 제어하는 개인용 도구입니다.
제조사 공식 앱이 없거나 불편한 플랫폼에서도 같은 설정을 바꿀 수 있게 하는 것이 목표입니다.

- **웹 우선**: PC(Windows, macOS, Linux)에서는 Chrome 웹앱으로 제공합니다.
- **공통 프로토콜 코어**: 장비 프로토콜은 Rust 크레이트 `dacctl-core` 하나에 구현하고,
  웹(WASM), 데스크톱, 모바일 앱이 모두 이를 가져다 씁니다.

웹앱: **https://dac.leejaeyoung.org** (PC의 Chrome 또는 Edge에서 장비를 USB로 연결해 쓰세요.
Firefox, Safari와 iPhone·iPad의 브라우저에는 WebHID가 없어 연결할 수 없고, 시뮬레이터만 써 볼 수 있습니다.
Android에서는 Android 17 이상의 Chrome 158 이상에 WebHID가 있지만, 시험해 본 휴대폰(Galaxy Z Fold7, Android 17, Chrome 158)에서는 아직 장치 선택 창이 열리지 않습니다)

dac.leejaeyoung.org의 웹앱은 Google Tag Manager로 방문 통계를 수집합니다.
장비 연결(모델과 펌웨어 버전만), 지원하지 않는 장비를 고른 일, 시뮬레이터 사용도 셉니다. 무엇을 보내고 무엇을 보내지 않는지는 [사용 통계](docs/analytics.md)에 있습니다.

## 지원 장비

iBasso, NiceHCK, FiiO, TOPPING, TANCHJIM, MOONDROP, Fosi Audio, SHANLING의 USB 장비를 지원합니다. 모델별 단계와 문서는 [장비 목록](docs/protocols/README.md#장비-목록)에 있습니다.

- **Verified:** 실제 장비로 읽기와 쓰기를 확인한 모델입니다. 웹앱에서 이름 옆에 확인 표시가 붙습니다.
- **Unverified:** 제조사 공식 앱을 바탕으로 구현했지만 아직 실제 장비로 확인하지 않은 모델입니다. 똑같이 쓸 수 있고, 사이드바의 "Unverified" 묶음에 있습니다.
- **Unsupported:** 조사해 보니 지금은 지원할 수 없는 모델입니다. 사이드바의 "Unsupported" 묶음에 이유와 함께 있습니다.

Unverified 모델을 써 보셨다면 [장비 보고](https://github.com/jeyraof/dacctl/issues/new?template=device-report.yml)로 알려 주세요.
무엇이 되고 무엇이 안 됐는지와 함께, 웹앱 아래쪽 **Protocol log**를 열어 **Copy**한 내용을 붙여 주시면 Verified로 올리는 근거가 됩니다.
Verified 모델의 문제도 같은 양식으로 알려 주세요.

## 구조

```
docs/
  architecture.md        계층 구조, 플랫폼별 제약, 새 장비 추가 절차
  adding-a-device.md     새 장비 추가 안내서 (조사부터 실기기 검증까지, 만난 함정 목록)
  analytics.md           사용 통계 (웹앱이 보내는 이벤트, GTM·GA4 설정)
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
pnpm dev    # 개발 서버. 장치 없이 보려면 ?demo=<모델 id> (예: ?demo=ibasso.dc-tonfa, 줄임 ?demo=tonfa)
pnpm test
pnpm build
```

웹앱 빌드에는 `wasm32-unknown-unknown` 타깃과 버전이 맞는 `wasm-bindgen` CLI가 필요합니다.
자세한 내용은 [아키텍처 문서](docs/architecture.md#웹앱-appsweb)를 보세요.

`main`에 푸시하면 GitHub Actions([`.github/workflows/pages.yml`](.github/workflows/pages.yml))가 테스트하고 빌드해서
GitHub Pages(https://dac.leejaeyoung.org)에 배포합니다.

## 주의

비공식 개인 프로젝트이며 각 제조사와 관련이 없습니다. 제품명은 각 소유자의 상표입니다.
