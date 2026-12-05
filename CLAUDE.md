# dacctl

여러 제조사의 USB/Bluetooth DAC·앰프를 제어하는 개인용 도구. 개요는 `README.md`, 설계는 `docs/architecture.md`.

## 원칙

1. **웹 우선.** 모든 장비의 1차 목표는 PC Chrome 웹앱 (WebHID / Web Bluetooth / WebUSB).
   데스크톱(Windows/macOS/Linux)과 모바일(Android/iOS) 앱은 필요할 때 추가한다.
2. **프로토콜은 `crates/dacctl-core` 하나에.** 코어는 sans-IO다. I/O, async, 타이머, 플랫폼 의존 크레이트를 넣지 않는다.
   코어는 `wasm32-unknown-unknown`에서 빌드되어야 한다. 플랫폼 층은 바이트 송수신과 타임아웃만 담당한다.
3. **`docs/protocols/`가 기준 문서.** 프로토콜 코드를 바꾸면 문서도 같이 바꾼다.
   모든 사실에 출처와 검증 상태(추정/미확인/실기기 확인)를 적는다.
4. **설정 id는 제조사와 상관없이 공통.** 새 장비는 기존 `SettingId`를 최대한 재사용하고, 의미가 다를 때만 추가한다.
5. **장치 응답이 기준.** 공식 앱의 화면이나 해석보다 장치가 실제로 돌려준 바이트를 믿는다. 공식 앱도 틀린 적이 있다.

## 작업 방식

- 사용자에게는 한국어로 답한다.
- 새 장비는 [`docs/adding-a-device.md`](docs/adding-a-device.md)를 따른다 (L0 조사 → L1 문서 → L2 구현 → L3 실기기 검증, 그리고 지금까지 만난 함정 목록).
- 실기기 검증은 사용자가 한다. 한 번에 한 단계씩, 무엇을 누르고 어떤 TX/RX가 나와야 하는지 미리 적어 주고, 사용자가 붙여 준 Protocol log로 판단한다.
- 새로 알게 된 사실은 바로 프로토콜 문서(출처·날짜·검증 상태)와 테스트(실기기 바이트 그대로)에 반영한다. 틀렸던 설명은 고친다.
- 웹 UI를 바꾸면 시뮬레이터(`?demo=<model>`)를 헤드리스 Chrome으로 열어 확인한다.
- git: 기능 브랜치에서 작업하고, 커밋·병합·푸시는 사용자가 동의했을 때 한다. 원격은 GitHub `origin`.
  `main`에 푸시하면 웹앱이 https://dac.leejaeyoung.org 에 배포된다 (`.github/workflows/pages.yml`).

## 장비 안전 수칙

- 조회 먼저, 쓰기는 나중에. 여러 필드를 한 프레임에 쓰는 장비는 현재 값을 읽기 전에는 쓰지 않는다 (read-modify-write).
- 문서에 없는 명령을 보내지 않는다. 펌웨어 업데이트, DFU, 레지스터 테스트 명령, 용도를 모르는 리포트는 금지.
- 새 명령을 실험할 때는 원래 값으로 되돌릴 수 있는지부터 확인한다. 소리와 무관하고 되돌리기 쉬운 설정부터 시험한다.
- 장치가 제대로 처리하지 못하는 값은 UI 범위에서 뺀다. 계산해서 보내는 값(EQ 계수 등)은 보내기 전에 범위를 검사한다.
- 플래시에 저장되는 쓰기(EQ 적용 등)는 사용자가 명시적으로 적용할 때만 보낸다.

## 분석 자료 취급

- 제조사 코드나 바이너리(APK, JS 번들 등)는 저장소에 커밋하지 않는다. 분석용 사본은 저장소 밖(임시 디렉터리)에 둔다.
- 문서에는 동작을 사실관계(바이트 표, 순서, 규칙)로 기술한다.
- 제조사 서버 API를 직접 호출하지 않는다. 필요하면 사용자에게 공식 앱 화면이나 동작으로 확인을 부탁한다.

## 명령

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt
cargo check -p dacctl-core --target wasm32-unknown-unknown

# apps/web (pnpm). test와 build는 wasm 바인딩을 먼저 다시 만든다.
pnpm --dir apps/web test
pnpm --dir apps/web build
pnpm --dir apps/web dev   # 개발 서버. 장치 없이 보려면 ?demo=tonfa, ?demo=elite, ?demo=octave, ?demo=btr25
```

`wasm-bindgen` CLI 버전은 `crates/dacctl-wasm/Cargo.toml`의 `wasm-bindgen`과 같아야 한다.
코어나 바인딩을 바꾼 뒤 사용자가 확인할 때는 `pnpm dev`를 다시 시작하고 페이지를 새로고침해야 한다.

## 컨벤션

- 문서는 한국어, 코드·주석·식별자는 영어.
- 드라이버 테스트의 기대값: 쓰기 프레임은 공식 앱이 실제로 보내는 바이트, 입력은 실기기 로그의 바이트 그대로 (출처 주석).
- 장비 지원 단계는 `README.md`, `docs/protocols/README.md`, `docs/architecture.md`의 표에 함께 갱신한다.
