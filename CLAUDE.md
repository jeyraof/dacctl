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

## 장비 안전 수칙

- 조회 먼저, 쓰기는 나중에. 여러 필드를 한 프레임에 쓰는 장비는 현재 값을 읽기 전에는 쓰지 않는다 (read-modify-write).
- 문서에 없는 명령을 보내지 않는다. 펌웨어 업데이트, DFU, 레지스터 테스트 명령은 금지.
- 새 명령을 실험할 때는 원래 값으로 되돌릴 수 있는지부터 확인한다.

## 분석 자료 취급

- 제조사 코드나 바이너리(APK, JS 번들 등)는 저장소에 커밋하지 않는다. 분석용 사본은 저장소 밖(임시 디렉터리)에 둔다.
- 문서에는 동작을 사실관계(바이트 표, 순서, 규칙)로 기술한다.

## 명령

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt
cargo check -p dacctl-core --target wasm32-unknown-unknown

# apps/web (pnpm). test와 build는 wasm 바인딩을 먼저 다시 만든다.
pnpm --dir apps/web test
pnpm --dir apps/web build
```

## 컨벤션

- 문서는 한국어, 코드·주석·식별자는 영어.
- 드라이버 테스트의 기대값은 공식 앱이 실제로 보내는 프레임을 그대로 쓴다.
- 새 장비 추가 절차: `docs/architecture.md`의 "새 장비 추가 절차".
