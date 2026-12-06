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
- git: 워크트리 작업은 기능 브랜치마다 GitHub PR로 `main`에 올려 작업 단위를 남긴다 (아래 "서브에이전트와 워크트리"). `main` 병합은 사용자가 동의했을 때 한다.
  원격은 GitHub `origin`. `main`에 푸시하면 웹앱이 https://dac.leejaeyoung.org 에 배포된다 (`.github/workflows/pages.yml`).

## 서브에이전트와 워크트리

저장소를 바꾸는 작업(코드, 문서, 이미지)은 서브에이전트가 git 워크트리에서 한다.
메인 세션은 사용자와 대화하고 조사, 계획, 검토와 PR, 실기기 검증 안내를 맡는다. 메인 체크아웃(`main`)에서는 PR을 병합한 뒤 `main`을 갱신(pull)하는 것만 한다.

- **띄우기:** Agent 도구에 `isolation: "worktree"`, `model: "opus"`(Opus 5.5), `effort: "xhigh"`를 준다. 작업 하나에 서브에이전트 하나, 워크트리 하나, 기능 브랜치 하나.
  워크트리는 `.claude/worktrees/` 아래에 생긴다. 서브에이전트는 먼저 브랜치 이름을 작업에 맞게 바꾼다 (`git branch -m fiio-btr25`처럼).
- **브리프:** 서브에이전트는 이 대화를 모른다. 목표와 범위, 사용자가 정한 것, 읽을 문서(`docs/adding-a-device.md`, 해당 프로토콜 문서), 완료 조건을 적는다.
  그 작업에 걸린 금지 명령과 안전 수칙은 이 파일에 있어도 브리프에 다시 적는다.
- **완료 조건:** 워크트리에서 아래 "명령"의 검사(cargo test, clippy, fmt, wasm32 check, web test·build)가 통과하고, 웹 UI를 바꿨으면 시뮬레이터를 헤드리스 Chrome으로 확인한다.
  서브에이전트는 바꾼 파일, 검사 결과, 확인하지 못한 것을 보고한다.
- **PR로 올리기:** 서브에이전트는 변경을 워크트리에 남겨 두고 커밋하지 않는다.
  메인 세션이 diff를 직접 읽고 검사를 다시 돌리고 (있으면) 스크린샷을 본 뒤, 그 워크트리에서 기능 브랜치에 커밋·푸시하고 `gh pr create`로 `main`에 PR을 연다.
  워크트리 작업은 모두 PR로 올리라는 사용자의 상시 지시(2026-12-06)가 이 단계의 동의다. 따로 묻지 않는다.
  PR 본문에는 바꾼 것과 이유, 검사 결과, 확인한 것(스크린샷·헤드리스), 확인하지 못한 것을 적고, 세션의 attribution 줄로 끝낸다.
- **병합:** `main`에 병합하면 배포되므로 사용자가 동의했을 때만 한다.
  메인 세션이 메인 체크아웃에서 `gh pr merge <번호> --merge`로 병합하고 (`--delete-branch`는 쓰지 않는다. 아래 "정리"),
  `git -C <메인 체크아웃> pull --ff-only`로 `main`을 갱신하고, 배포 실행(`pages.yml`)을 확인한다.
- **예외: 사용자가 승인한 계획.** 제조사별 확장처럼 사용자가 승인한 계획 안에서는 서브에이전트가 기능 브랜치에 커밋·푸시하고 PR을 연다.
  `main`이 아닌 통합 브랜치(예: `brand/fiio`)로 가는 PR은 그 제조사를 맡은 에이전트가 병합한다.
  통합 브랜치에서 `main`으로 가는 PR은 위 "병합"대로 메인 세션이 사용자 동의를 받고 병합한다.
- **고치기:** 검토나 실기기 검증에서 고칠 것이 나오면 같은 서브에이전트에게 SendMessage로 보낸다. 문맥과 워크트리가 그대로 남아 있다.
  메인 세션이 읽은 뒤 같은 브랜치에 커밋을 더해 푸시한다. 고친 것도 같은 PR에 쌓인다.
- **실기기 검증:** 사용자는 PR 브랜치의 워크트리에서 띄운 개발 서버로 확인한다. `main`에서 띄운 `pnpm dev`를 끄고
  `pnpm --dir <워크트리 경로>/apps/web dev`를 실행하도록 경로를 그대로 적어 준다.
  WebHID 권한은 주소(포트 포함)마다 따로라서 늘 같은 포트(5173)를 쓴다.
- **동시 작업:** 파일이 겹치지 않는 작업은 워크트리를 나눠 동시에 맡겨도 된다. 헤드리스 확인용 서버 포트는 서로 다르게 하고, 실기기 검증은 한 번에 하나씩 한다.
- **새 워크트리:** `node_modules`와 `target`이 없다. 처음에 `pnpm --dir apps/web install`이 필요하고, 첫 cargo 빌드는 오래 걸린다.
- **정리:** 병합하고 `main`을 갱신하고 배포를 확인한 뒤, 워크트리 → 로컬 브랜치 → 원격 브랜치 순서로 지운다
  (`git worktree remove <경로>`, `git branch -d <브랜치>`, `git push origin --delete <브랜치>`).
  병합할 때는 워크트리가 아직 그 브랜치를 쓰고 있어서 `--delete-branch`로는 지울 수 없다.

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
pnpm --dir apps/web dev   # 개발 서버. 장치 없이 보려면 ?demo=<모델 id> (예: ?demo=fiio.btr25). 줄임: tonfa, elite, octave, btr25
```

`wasm-bindgen` CLI 버전은 `crates/dacctl-wasm/Cargo.toml`의 `wasm-bindgen`과 같아야 한다.
코어나 바인딩을 바꾼 뒤 사용자가 확인할 때는 `pnpm dev`를 다시 시작하고 페이지를 새로고침해야 한다.

## 컨벤션

- 문서는 한국어, 코드·주석·식별자는 영어.
- 드라이버 테스트의 기대값: 쓰기 프레임은 공식 앱이 실제로 보내는 바이트, 입력은 실기기 로그의 바이트 그대로 (출처 주석).
- 장비 지원 단계와 검증(Verified/Unverified)은 `docs/protocols/README.md`의 제조사별 표 하나에만 적는다. 실기기로 확인한 모델만 `verified: true`.
- 모델 추가는 그 제조사의 파일만 고친다: 코어 `devices/<brand>/`, 사진 `apps/web/src/assets/devices/<brand>/`, 시뮬레이터 `apps/web/src/mocks/<brand>.ts`, 테스트 `apps/web/test/<brand>.test.ts`.
