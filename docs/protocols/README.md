# 장비 프로토콜 문서

dacctl이 지원하거나 지원할 장비의 제어 프로토콜을 정리한 문서입니다.
**이 문서들이 프로토콜의 기준입니다.** `dacctl-core` 구현과 다른 언어로 만드는 앱(Kotlin, Swift 등)은 모두 이 문서를 따릅니다.

## 장비 목록

지원 장비 표는 여기 하나만 둡니다. 제조사마다 표가 따로 있어서, 모델을 추가할 때는 그 제조사의 표만 고칩니다.

- **단계:** L0 조사 → L1 문서화 → L2 구현 → L3 실기기 검증. 정의는 [아키텍처 문서](../architecture.md#장비-지원-단계)에 있습니다.
- **검증:** **Verified**는 L3(dacctl로 실제 장비를 읽고 쓰는 것까지 확인, 코어의 `verified: true`), **Unverified**는 L2(공식 자료로 구현했지만 실기기로 확인하지 않음)입니다.
  웹앱은 Unverified 모델을 사이드바의 "Unverified" 묶음에 두고, 연결하면 보고를 부탁하는 안내를 보여 줍니다.
  승격 절차는 [새 장비 추가 안내서](../adding-a-device.md#verified와-unverified)에 있습니다.
- **지원하지 않는 모델:** 조사해 보니 지금은 지원할 수 없는 모델입니다. 제조사 표 아래 "지원하지 않는 모델" 표에 이유와 출처를 적고,
  코어의 `devices/<brand>/mod.rs` `UNSUPPORTED`에 같은 모델을 영어로 짧게 쓴 이유(한두 문장)와 몇 단어짜리 요약(`summary`)과 함께 둡니다. 웹앱은 사이드바의 "Unsupported" 묶음에 모델마다 사진과 요약을 보여 주고, 줄을 누르면 이유가 나옵니다 (연결할 수 없음).
  공식 앱의 베타 전용 제품처럼 공개된 제품 정보가 없는 것과 펌웨어·복구 모드는 넣지 않습니다.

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

지원하지 않는 모델:

| 모델 | 이유 | 출처 |
| --- | --- | --- |
| DC04 Pro (`262A:187F`) | 공식 웹앱이 DAC·코덱 레지스터에 값을 직접 씁니다 (dacctl은 레지스터 명령을 보내지 않음). 설정을 읽는 명령이 없어 연결할 때 값을 가정하고, 밸런스를 바꾸면 가정한 볼륨으로 다시 계산해 써서 소리 크기가 튈 수 있습니다 | 공식 웹앱 정적 분석 (번들 `index-CGS7YA-J.js`, 2026-11-24 배포), 2026-12-06 |
| Macaron (`262A:1A0B`, iBasso Jr. 제품, 공식 웹앱의 DC08) | DC04 Pro와 같음 | 같음 |

### NiceHCK

프로토콜: [WalkPlay HID](walkplay/hid.md). 코어: `crates/dacctl-core/src/devices/nicehck/`.

| 모델 | 전송 | 문서 | 단계 | 검증 |
| --- | --- | --- | --- | --- |
| Octave | USB HID | [nicehck/octave.md](nicehck/octave.md) | L3 실기기 검증 (디지털 필터, 채널 밸런스, 10밴드 PEQ) | Verified |

지원하지 않는 모델:

| 모델 | 이유 | 출처 |
| --- | --- | --- |
| StringSnow (弦雪) | 공식 웹 도구는 장비 목록, USB VID·PID, 기능 목록, EQ 범위와 공식 프리셋을 모두 NiceHCK 서버 설정(`config-sync`)에서 받아 옵니다. 번들에는 쓰이지 않는 옛 표만 있고, dacctl은 제조사 서버 API를 쓰지 않습니다. 같은 WalkPlay 프로토콜이지만 VID와 밴드 수, 샘플레이트를 모르면 플래시에 저장되는 EQ 쓰기를 할 수 없습니다 | 공식 웹 도구 정적 분석 (번들 `index-BBjPRS6v.js`), 2026-12-06. 모델 이름은 번들의 번역 표와 응답 곡선 이름에서 추정 |
| Tears (泪) | StringSnow와 같음 | 같음 |
| Yuandao 10th Anniversary Edition (原道十周年纪念版, USB-C 이어버드) | StringSnow와 같음 | 같음. 번역 표의 "10th Anniversary Edition"이 이 제품이라는 것은 남은 이름으로 추정. 영어 이름의 "Yuandao"는 리뷰가 링크한 공식 판매 페이지(`nicehck.com/products/yuandao-10th`)의 제품명 기준 (그 페이지는 자동 요청을 거부해 직접 확인하지 못함, 2026-12-06) |

### FiiO

프로토콜: [FiiO HID](fiio/hid.md). 코어: `crates/dacctl-core/src/devices/fiio/`.

| 모델 | 전송 | 문서 | 단계 | 검증 |
| --- | --- | --- | --- | --- |
| BTR25 | USB HID | [fiio/btr25.md](fiio/btr25.md) | L3 실기기 검증 (EQ 켬/끔, 프리셋, 10밴드 PEQ와 필터 종류, 전체 게인) | Verified |
| KA17 | USB HID | [fiio/ka17.md](fiio/ka17.md) | L2 구현 (프리셋, 10밴드 PEQ, 전체 게인, 장치에 저장. 공식 웹앱 4.5.2 기준) | Unverified |
| KA15 | USB HID | [fiio/ka15.md](fiio/ka15.md) | L2 구현 (프리셋, 10밴드 PEQ, 전체 게인, 장치에 저장. 공식 웹앱 4.5.2 기준) | Unverified |
| BTR13 | USB HID | [fiio/btr13.md](fiio/btr13.md) | L2 구현 (프리셋, 10밴드 PEQ 피킹만, 전체 게인, 장치에 저장. 공식 웹앱 4.5.2 기준) | Unverified |
| BTR17 | USB HID | [fiio/btr17.md](fiio/btr17.md) | L2 구현 (프리셋, 10밴드 PEQ, 전체 게인, 장치에 저장. 공식 웹앱 4.5.2 기준) | Unverified |
| SNOWSKY Melody | USB HID | [fiio/snowsky-melody.md](fiio/snowsky-melody.md) | L2 구현 (공식 웹앱 4.5.2 기준: 프리셋, 10밴드 PEQ, 전체 게인, 저장) | Unverified |
| SNOWSKY TINY A | USB HID | [fiio/snowsky-tiny-a.md](fiio/snowsky-tiny-a.md) | L2 구현 (공식 웹앱 4.5.2 기준: 프리셋, 10밴드 PEQ, 전체 게인, 저장) | Unverified |
| SNOWSKY TINY B | USB HID | [fiio/snowsky-tiny-b.md](fiio/snowsky-tiny-b.md) | L2 구현 (공식 웹앱 4.5.2 기준: 프리셋, 10밴드 PEQ, 전체 게인, 저장) | Unverified |
| SNOWSKY RETRO NANO | USB HID | [fiio/snowsky-retro-nano.md](fiio/snowsky-retro-nano.md) | L2 구현 (공식 웹앱 4.5.2 기준: 프리셋, PEQ (10밴드 추정), 전체 게인, 저장) | Unverified |
| JadeAudio JIEZI | USB HID | [fiio/jadeaudio-jiezi.md](fiio/jadeaudio-jiezi.md) | L2 구현 (공식 웹앱 4.5.2 기준: 프리셋, 10밴드 PEQ, 전체 게인, 저장) | Unverified |
| JadeAudio JA11 | USB HID | [fiio/jadeaudio-ja11.md](fiio/jadeaudio-ja11.md) | L2 구현 (공식 웹앱 4.5.2 기준: 프리셋, 5밴드 PEQ, 전체 게인, 저장) | Unverified |
| FX17 | USB HID | [fiio/fx17.md](fiio/fx17.md) | L2 구현 (EQ 켬/끔, 프리셋, 8밴드 PEQ와 피킹·셸프 필터, 전체 게인) | Unverified |
| FP3 | USB HID | [fiio/fp3.md](fiio/fp3.md) | L2 구현 (EQ 켬/끔, 프리셋, 8밴드 PEQ, 전체 게인) | Unverified |
| LS-TC2 | USB HID | [fiio/ls-tc2.md](fiio/ls-tc2.md) | L2 구현 (EQ 켬/끔, 프리셋, 8밴드 PEQ, 전체 게인) | Unverified |
| OAK NANO | USB HID | [fiio/oak-nano.md](fiio/oak-nano.md) | L2 구현 (EQ 켬/끔, 프리셋, 8밴드 PEQ, 전체 게인) | Unverified |
| FX25 | USB HID | [fiio/fx25.md](fiio/fx25.md) | L2 구현 (EQ 켬/끔, 프리셋, 8밴드 PEQ(밴드 수 추정), 전체 게인) | Unverified |
| K13 | USB HID | [fiio/k13.md](fiio/k13.md) | L2 구현 (공식 웹앱 4.5.2 기준: EQ 켬/끔, 프리셋, 10밴드 PEQ, 전체 게인, 저장) | Unverified |
| K13 R2R | USB HID | [fiio/k13-r2r.md](fiio/k13-r2r.md) | L2 구현 (공식 웹앱 4.5.2 기준: EQ 켬/끔, 프리셋, 10밴드 PEQ, 전체 게인, 저장) | Unverified |
| BR15 R2R | USB HID | [fiio/br15-r2r.md](fiio/br15-r2r.md) | L2 구현 (공식 웹앱 4.5.2 기준: EQ 켬/끔, 프리셋, 10밴드 PEQ (밴드 패스 없음), 전체 게인, 저장) | Unverified |
| AIR AMP | USB HID | [fiio/air-amp.md](fiio/air-amp.md) | L2 구현 (공식 웹앱 4.5.2 기준: EQ 켬/끔, 프리셋, 10밴드 PEQ, 전체 게인, 저장) | Unverified |
| BTR19 | USB HID | [fiio/btr19.md](fiio/btr19.md) | L2 구현 (EQ 켬/끔, 프리셋, 10밴드 PEQ(밴드 수 추정), 전체 게인. BTR25 방식의 쓰기 확인, 저장 명령 없음) | Unverified |
| BTR15 | USB HID | [fiio/btr15.md](fiio/btr15.md) | L2 구현 (프리셋, 10밴드 PEQ(피킹·셸프, ±12 dB), 전체 게인, Apply 뒤 저장. EQ 스위치는 읽기만) | Unverified |
| QX13 | USB HID | [fiio/qx13.md](fiio/qx13.md) | L2 구현 (프리셋, 10밴드 PEQ, 전체 게인, Apply 뒤 저장. EQ 스위치는 읽기만) | Unverified |
| QX11 (하이파이 모드) | USB HID | [fiio/qx11.md](fiio/qx11.md) | L2 구현 (EQ 켬/끔, 프리셋, 10밴드 PEQ, 전체 게인, Apply 뒤 저장. PID `0x0130`만) | Unverified |

지원하지 않는 모델 (product string은 공식 웹앱의 것. 이 문자열의 장치를 고르면 웹앱이 아래 이유를 알려 줌):

| 모델 | 이유 | 출처 |
| --- | --- | --- |
| K15, K17, K17 R2R, K19 | 공식 웹앱이 USB HID가 아니라 Web Serial(직렬 포트)로 제어합니다. dacctl 웹앱은 WebHID만 씁니다 | 공식 웹앱 4.5.2 정적 분석, 2026-12-06 ([FiiO HID](fiio/hid.md#연결-절차-공식-웹앱)) |
| BT11, Air Link | USB 블루투스 송신기. 공식 웹앱은 블루투스 설정(코덱, 페어링, 이름, LED)만 바꾸고 EQ 화면이 없습니다. 그 설정은 dacctl이 보내지 않는 블루투스 명령(`0x40`–`0x51`)으로 씁니다 | 같음 |
| FG3, JD1 GAMING, GAME ENGINE, GAME ENGINE MINI, SNOWSKY MAGE, KG13, QX11 (게임 모드, PID `0x4014`) | 게이밍 화면: 게임·시네마 프리셋 번호가 1바이트를 넘어(257–260 등) dacctl의 프리셋 표현에 맞지 않고, 장치가 먼저 보내는 상태 보고, 마이크·잔향·7.1 같은 모델별 기능이 많습니다. 따로 조사하고 코어를 바꿔야 합니다 | 같음 |

### TOPPING

프로토콜: [TOPPING HID](topping/hid.md). 코어: `crates/dacctl-core/src/devices/topping/`. 모델은 USB `152A:8750`과 product string으로 식별합니다.

| 모델 | 전송 | 문서 | 단계 | 검증 |
| --- | --- | --- | --- | --- |
| DX5 II | USB HID | [topping/dx5-ii.md](topping/dx5-ii.md) | L2 구현 (공식 웹앱 코드 기준, 공식 홈 화면의 기능 전부: 전원(대기), 볼륨(볼륨 단계·잠김), 음소거, 샘플레이트 표시, 크로스피드, 헤드폰 게인, 입력, 출력, 씬 C1–C2 불러오기·저장, 입력 전환 방식과 전환 범위, UAC 전환(확인 창, 다시 연결), 블루투스·aptX·연결 상태·페어링 지우기, S/PDIF, PCM 필터, 밸런스, 극성, 라인 모드, 화면, VU 설정, 파워 트리거, 12V 트리거 출력, 메모리 3종, 리모컨과 키 기능, DC 감지, V2.40·V2.43 설정과 전환 범위, PEQ 켬/끔·설정 고르기·11밴드 저장(필터 종류 5가지)·이름 바꾸기·새 설정, 보내기만 하는 연결, 하트비트, 연결 끊기 명령. 실기기 확인 없음) | Unverified |
| E50 II | USB HID | [topping/e50-ii.md](topping/e50-ii.md) | L2 구현 (공식 웹앱 코드 기준, 공식 홈 화면만큼: 전원(대기), 볼륨(공식 단계)·음소거, 샘플레이트 표시, 입력, UAC 모드(확인, 자동 다시 연결), 블루투스 모드·aptX Adaptive·연결 상태·페어링 지우기(확인), ADAT 모드·채널, 출력 포트, Decode Mode(DAC 0 dB 고정, 확인), 출력 레벨, 밸런스, 극성, PCM·DSD 필터, 화면, 자동 대기, 리모컨·SEL 키 기능, 전환 범위, 씬 불러오기·저장, SEL 누르기, PEQ 켬/끔·EQ1–EQ3·10밴드 저장(피킹만 편집)·이름 바꾸기·만들기, 하트비트, 끊을 때 `0x1111`. 연결은 공식처럼 보내기만 하고 상태 프레임 `0x7134`·`0x7135`를 기다림) | Unverified |
| D900 | USB HID | [topping/d900.md](topping/d900.md) | L2 구현 (공식 웹앱 코드 기준, 공식 홈 화면만큼: 전원(대기), 음량(−99 ~ +8 dB)·볼륨 단계·음소거, 샘플레이트·화면 상태 표시, 크로스피드, 입력·출력(Line Out 확인)과 그 옵션, 장면 불러오기·저장, 입력 전환 방식, USB 선택(쓰는 포트를 끄는 선택 막음)·UAC(다시 연결 기다림), 블루투스·aptX, IIS 위상·DSD 채널·DSD MUTE, 출력 레벨, 극성, 밸런스, 화면, VU 기준·레벨 미터, 전원 트리거, DSD 바이패스, 메모리 3종, 리모컨과 노브·버튼 기능, PEQ 켬/끔·EQ1–EQ10·10밴드 저장(필터 종류 5가지, 프리앰프 ±12 dB)·이름 바꾸기·만들기, 쓰기 결과 확인(`0x7145`, 리비전)·제어 잠금, 공식 연결 순서(시리얼 읽기부터)와 10초 단계 감시, 하트비트, 끊을 때 `0x1111`, Protocol log에서 시리얼 가림) | Unverified |
| DX9 Discrete | USB HID | [topping/dx9-discrete.md](topping/dx9-discrete.md) | L2 구현 (공식 웹앱 코드 기준, 공식 홈 화면만큼: 전원(대기·깨운 뒤 다시 읽기), 볼륨(0.5/1 dB 단계·잠금)·음소거, 샘플레이트 표시, 크로스피드, 게인, 입력·출력과 그 옵션, 입력 전환 방식, UAC(확인·재연결), 블루투스·aptX, IIS 위상·DSD 채널·DSD MUTE, 극성, 밸런스, 볼륨 단계, 변환 모드, 화면·VU·조명, 전원 트리거, DSD 바이패스, 볼륨·PEQ 메모리, 원격·노브·버튼 A/B, 장면 불러오기·저장, PEQ 켬/끔·설정 고르기·10밴드 저장(필터 종류 5가지, 밴드 수 1–11)·이름 바꾸기·만들기, 보내기만 하는 연결, 하트비트, 연결 끊기 `0x1111`. 공장 초기화·펌웨어는 빼고) | Unverified |
| DX1 II | USB HID | [topping/dx1-ii.md](topping/dx1-ii.md) | L3 실기기 검증 (2026-12-08, 펌웨어 16.19.23.19, 현재 펌웨어의 "Next" 체계. 실기기 확인: 연결과 읽기, Next 설정 쓰기(전원·볼륨·음소거·출력 선택·조절 대상·연동·PEQ 출력 경로·입력·게인·필터·두 밸런스·OPT 입력 모드·화면·자동 대기·리모컨·노브·전환 항목), 씬(C3 저장·불러오기), LO / OPT 고정 0 dB, 대기, 깨우면 USB에서 빠졌다가 돌아옴, 마이크, PEQ 이름 바꾸기, 사용자의 Chrome에서 연결과 연결 직후 잠금 이유 표시. 웹앱의 자동 다시 연결은 시뮬레이터로 확인, 사용자 Chrome에서 '잘 된다'는 보고가 있으나 재연결을 따로 명시하지는 않음. 실기기 미확인: PEQ 켬/끔과 슬롯 선택, PEQ Apply(밴드·프리앰프 쓰기)와 새 설정 만들기, 이전 펌웨어의 명령 체계(입력·필터·게인·PEQ만), 병렬로 만드는 PEQ 기능) | Verified |

### JCally

코어: `crates/dacctl-core/src/devices/jcally/` (`MODELS`는 비어 있음). L0 조사: [jcally/official-tools.md](jcally/official-tools.md).

지원하는 모델은 없습니다. 공식 제어 소프트웨어가 있는 모델은 모두 USB ID, 기능, 설정 범위, EQ 범위를 제조사 서버에서 받아 옵니다.

지원하지 않는 모델 (product string 모름):

| 모델 | 이유 | 출처 |
| --- | --- | --- |
| JM98MAX2 | 공식 PC 웹 도구(www.jcally.cn)는 장치 선택 창에 VID 목록이 없고, 고른 장치의 VID·PID·product string을 JCally 서버(`api.jcally.cn`)에 보내 모델을 받습니다. 프로토콜, 설정 범위(볼륨, 밸런스, 밝기, 게인, UAC), EQ 범위(밴드 수, 샘플레이트, 프리앰프, 필터별 주파수·Q·게인)도 그 모델에서 옵니다. 번호가 겹치는 명령 표가 두 벌이라(설정 표의 `0x16`은 읽으면 밸런스, 쓰면 공장 초기화이고, DSP 표에서는 `0x17`이 공장 초기화) 서버 모델 없이 보낼 수 있는 명령이 없습니다. dacctl은 제조사 서버 API를 쓰지 않습니다 | 공식 웹 도구 정적 분석 (번들 `main-DHTQ2oiN.js`, `device-_JoUOFiO.js`, `index.html` 2026-12-05 수정), 2026-12-07. 제품 설명 "Tuning: Support APP & PC Web Tuning" (jcally.com 제품 페이지) |
| Galaxy Sonata | JM98MAX2와 같음 | 같음. jcally.com 제품 설명 "Tuning: APP & PC Web Supported", 펌웨어 페이지 `/GALAXYSONATAGJ`의 "PC Web Tune www.jcally.cn" |
| JM98MAX | JM98MAX2와 같음 | 같음. jcally.com 펌웨어 페이지 `/JM98MAXGJ`의 "PC Web Tune www.jcally.cn". devicePEQ의 캡처(`0661:0881`, WalkPlay `SchemeNo` 10)는 커뮤니티 자료라 근거로 쓰지 않음 |
| JM20PRO | 공식 앱이 WalkPlay 앱입니다. WalkPlay 웹 도구(peq.szwalkplay.com)는 제품 정보와 기능(`SchemeNo`)을 WalkPlay 서버(`walkplay-api.szwalkplay.com`)에서 받습니다. NiceHCK의 서버 의존 모델과 같은 사정으로, VID·PID, 밴드 수, 샘플레이트가 공식 자료에 없습니다 | Pragmatic Audio 리뷰 (2025-07-22, "Walkplay application"으로 PEQ), WalkPlay 웹 도구 정적 분석 (번들 `index-D-IhvX-e.js`), 2026-12-07. jcally.com에는 제품 페이지가 없음 |

목록에 넣지 않은 것: JM12(KT02H20. 펌웨어 페이지가 앱을 "under construction"이라고 적고, 확인된 공식 제어 소프트웨어가 없음), 제어 소프트웨어가 없는 CX31993·CS43131 동글(JM6, JM7, JM20, JM20MAX, AP 계열 등).

### TANCHJIM

코어: `crates/dacctl-core/src/devices/tanchjim/`. 공식 TANCHJIM Android 앱이 쓰는 프로토콜마다 표를 하나씩 둡니다. 공식 웹앱은 없습니다.

프로토콜: [TANCHJIM TTGK](tanchjim/ttgk.md) (`ttgk.rs`, 리포트 `0x4B`, WalkPlay 계열).

| 모델 | 전송 | 문서 | 단계 | 검증 |
| --- | --- | --- | --- | --- |
| STARGATE II | USB HID | [tanchjim/stargate-ii.md](tanchjim/stargate-ii.md) | L2 구현 (공식 Android 앱 2.5.8 기준: 8밴드 PEQ, 전체 게인, 마이크 게인) | Unverified |
| SPACE II | USB HID | [tanchjim/space-ii.md](tanchjim/space-ii.md) | L2 구현 (공식 Android 앱 2.5.8 기준: 게인, 디지털 필터, 마이크 게인, DAC 출력 모드, DRE 최적화, 채널 밸런스, 10밴드 PEQ와 전체 게인. 볼륨은 앱이 바꿀 때마다 플래시에 저장해서 넣지 않음) | Unverified |
| SPACE PRO | USB HID | [tanchjim/space-pro.md](tanchjim/space-pro.md) | L2 구현 (SPACE II와 같음. EQ 응답은 devicePEQ 실기기 기록으로 확인) | Unverified |
| SPACE PRO AT | USB HID (product string으로 식별, PID 모름) | [tanchjim/space-pro-at.md](tanchjim/space-pro-at.md) | L2 구현 (SPACE II와 같음) | Unverified |
| OLA II DSP | USB HID | [tanchjim/ttgk-wired.md](tanchjim/ttgk-wired.md) | L2 구현 (공식 Android 앱 2.5.8 기준: 8밴드 PEQ, 전체 게인, 마이크 게인. product string으로 식별, VID 추정) | Unverified |
| BUNNY G (앱의 BUNNY FOR GAMING) | USB HID | [tanchjim/ttgk-wired.md](tanchjim/ttgk-wired.md) | L2 구현 (OLA II DSP와 같음) | Unverified |
| DSP M | USB HID | [tanchjim/ttgk-wired.md](tanchjim/ttgk-wired.md) | L2 구현 (공식 Android 앱 2.5.8 기준: 8밴드 PEQ, 전체 게인. 마이크 없음) | Unverified |

프로토콜: [TANCHJIM KT Micro](tanchjim/ktmicro.md) (`ktmicro.rs`, 리포트 `0x4B`, 10바이트 레지스터 프레임). 모델: `dsp_earphones.rs`, 문서 하나에 모델 표.

| 모델 | 전송 | 문서 | 단계 | 검증 |
| --- | --- | --- | --- | --- |
| ONE DSP | USB HID | [tanchjim/dsp-earphones.md](tanchjim/dsp-earphones.md) | L2 구현 (공식 Android 앱 2.5.8 기준: 5밴드 PEQ와 필터 종류, 마이크 게인. 주파수 절반 저장) | Unverified |
| ZERO DSP | USB HID | [tanchjim/dsp-earphones.md](tanchjim/dsp-earphones.md) | L2 구현 (같음. PID 모름) | Unverified |
| TANYA DSP | USB HID | [tanchjim/dsp-earphones.md](tanchjim/dsp-earphones.md) | L2 구현 (같음. PID 모름) | Unverified |
| ZERO ULTIMA | USB HID | [tanchjim/dsp-earphones.md](tanchjim/dsp-earphones.md) | L2 구현 (5밴드 PEQ와 필터 종류, 마이크 게인. PID 모름) | Unverified |
| BUNNY | USB HID | [tanchjim/dsp-earphones.md](tanchjim/dsp-earphones.md) | L2 구현 (5밴드 PEQ와 필터 종류, 마이크 게인) | Unverified |
| FISSION | USB HID | [tanchjim/dsp-earphones.md](tanchjim/dsp-earphones.md) | L2 구현 (5밴드 PEQ와 필터 종류) | Unverified |
| FISSION Rational HiFi Edition | USB HID | [tanchjim/dsp-earphones.md](tanchjim/dsp-earphones.md) | L2 구현 (5밴드 PEQ와 필터 종류. PID 모름) | Unverified |
| EA FORCE | USB HID | [tanchjim/dsp-earphones.md](tanchjim/dsp-earphones.md) | L2 구현 (같음. PID 모름) | Unverified |
| FOLA | USB HID | [tanchjim/dsp-earphones.md](tanchjim/dsp-earphones.md) | L2 구현 (같음. PID 모름. 가상 채널 프리셋 없음) | Unverified |
| ORIGIN Lost Manor | USB HID | [tanchjim/dsp-earphones.md](tanchjim/dsp-earphones.md) | L2 구현 (5밴드 PEQ와 필터 종류. PID 모름) | Unverified |
| DSP S | USB HID | [tanchjim/dsp-earphones.md](tanchjim/dsp-earphones.md) | L2 구현 (같음. PID 모름) | Unverified |

PID를 모르는 모델은 product string으로 찾지만, 장치 선택 창의 필터가 실기기에서 본 KT Micro PID 세 개(`0x0111`, `0x1112`, `0x1119`)뿐이라 다른 PID의 장치는 선택 창에 나오지 않습니다 ([KT Micro 식별](tanchjim/ktmicro.md#식별)).

지원하지 않는 모델 (product string은 공식 앱의 것. 이 문자열의 장치를 고르면 웹앱이 아래 이유를 알려 줌):

| 모델 | 이유 | 출처 |
| --- | --- | --- |
| LUNA (`TANCHJIM-LUNA`) | 공식 앱이 HID 리포트가 아니라 USB 벤더 제어 요청(7바이트 `C1 A5 …` 프레임을 bmRequestType `0x43`, bRequest `0xA0`, wIndex `0x09A0`로 쓰고 `0xC3`/`0xA1`로 읽음)으로 제어합니다. dacctl 웹앱은 WebHID만 씁니다 | 공식 Android 앱 2.5.8 정적 분석 (`LUNACommand`, `UsbConnectProvider`), 2026-12-07 ([TTGK 전송 계층](tanchjim/ttgk.md#전송-계층)) |
| LUNA AT (`TANCHJIM-LUNA AT`, 공식 앱 표시 이름 LUNA SILVER SWORD, 중국어 LUNA浅野天琪银之剑限定版) | LUNA와 같음 | 같음 |
| SPACE (`TANCHJIM-SPACE`, 첫 SPACE. SPACE II·SPACE PRO와 다른 제품) | LUNA와 같음 (공식 앱이 LUNA와 같은 명령 클래스로 제어) | 같음 |

### MOONDROP

프로토콜: [MOONDROP HID](moondrop/hid.md) (`hid.rs`, 리포트 `0x4B`, 공식 웹앱 MOONDROP HUB). 코어: `crates/dacctl-core/src/devices/moondrop/`.

프로토콜: [MOONDROP KTMicro 레지스터](moondrop/ktmicro.md) (`ktmicro.rs`, 리포트 `0x4B`의 10바이트 레지스터 프레임, 같은 공식 웹앱): CHU II DSP, OLD FASHIONED.

프로토콜: [MOONDROP 파라미터 HID](moondrop/param-hid.md) (`param_hid.rs`, 같은 리포트와 프레임, 밴드 값만 보내고 계수는 장치가 계산): MM3A, GM01 Pro, GM01.

| 모델 | 전송 | 문서 | 단계 | 검증 |
| --- | --- | --- | --- | --- |
| MOONRIVER3 | USB HID | [moondrop/moonriver-3.md](moondrop/moonriver-3.md) | L2 구현 (공식 웹앱 1.11.2 기준: 8밴드 PEQ와 필터 종류, 전체 게인, 자동 프리게인, 장치에 저장) | Unverified |
| DAWN PRO 2 | USB HID | [moondrop/dawn-pro-2.md](moondrop/dawn-pro-2.md) | L2 구현 (공식 웹앱 1.11.2 기준: 8밴드 PEQ와 필터 종류, 전체 게인, 자동 프리게인, 장치에 저장) | Unverified |
| FREEDSP PRO | USB HID | [moondrop/freedsp-pro.md](moondrop/freedsp-pro.md) | L2 구현 (공식 웹앱 1.11.2 기준: 장치 프리셋 5개, 8밴드 PEQ와 필터 종류, 전체 게인, 펌웨어 0.6부터 자동 프리게인, 장치에 저장) | Unverified |
| FreeDSP Mini | USB HID | [moondrop/freedsp-mini.md](moondrop/freedsp-mini.md) | L2 구현 (공식 웹앱 1.11.2 기준: 장치 프리셋 5개, 8밴드 PEQ와 필터 종류, 전체 게인, 자동 프리게인, 장치에 저장) | Unverified |
| DHA15 | USB HID | [moondrop/dha15.md](moondrop/dha15.md) | L2 구현 (공식 웹앱 1.11.2 기준: 8밴드 PEQ와 필터 종류, 전체 게인, 자동 프리게인(쓰기만), 장치에 저장) | Unverified |
| RAYS | USB HID | [moondrop/rays.md](moondrop/rays.md) | L2 구현 (공식 웹앱 1.11.2 기준: 장치 프리셋 5개, 8밴드 PEQ(셸프 없음), 전체 게인, 펌웨어 0.2부터 자동 프리게인, 장치에 저장) | Unverified |
| Marigold | USB HID | [moondrop/marigold.md](moondrop/marigold.md) | L2 구현 (공식 웹앱 1.11.2 기준: 장치 프리셋 3개, 8밴드 PEQ(셸프 없음), 전체 게인, 자동 프리게인, 장치에 저장) | Unverified |
| POSITION | USB HID | [moondrop/position.md](moondrop/position.md) | L2 구현 (공식 웹앱 1.11.2 기준: 장치 프리셋 1개, 8밴드 PEQ(셸프 없음), 전체 게인, 자동 프리게인, 장치에 저장) | Unverified |
| E.S. combo | USB HID | [moondrop/es-combo.md](moondrop/es-combo.md) | L2 구현 (공식 웹앱 1.11.2 기준: 장치 프리셋 4개, PEQ 칸 4, 8밴드 PEQ(셸프 없음), 전체 게인, 자동 프리게인, 장치에 저장) | Unverified |
| CHU II DSP | USB HID | [moondrop/chu-ii-dsp.md](moondrop/chu-ii-dsp.md) | L2 구현 (공식 웹앱 1.11.2 기준, KTMicro 레지스터: 5밴드 PEQ 피킹만, 장치에 저장. KTMicro 공용 id `0x31B2:0x0113`이면서 product string "Chu2 DSP"인 장치만) | Unverified |
| OLD FASHIONED | USB HID | [moondrop/old-fashioned.md](moondrop/old-fashioned.md) | L2 구현 (공식 웹앱 1.11.2 기준, KTMicro 레지스터: 5밴드 PEQ 피킹만, 장치에 저장) | Unverified |
| MM3A | USB HID | [moondrop/mm3a.md](moondrop/mm3a.md) | L2 구현 (공식 웹앱 1.11.2 기준: 액티브 스피커, 장치 프리셋 4개(PEQ 겹치기), 8밴드 PEQ와 필터 종류, 자동 프리게인, 장치에 저장. 펌웨어 1.2.3 미만이면 EQ 없음) | Unverified |
| GM01 Pro | USB HID (2.4 GHz 수신기) | [moondrop/gm01-pro.md](moondrop/gm01-pro.md) | L2 구현 (공식 웹앱 1.11.2 기준: 무선 게이밍 헤드셋, 10밴드 PEQ와 필터 종류, 자동 프리게인, 장치에 저장, 단계마다 헤드셋 연결 확인) | Unverified |
| GM01 | USB HID (2.4 GHz 수신기) | [moondrop/gm01.md](moondrop/gm01.md) | L2 구현 (GM01 Pro와 같음) | Unverified |

### Fosi Audio

프로토콜: [Fosi Audio XMOS HID](fosi/hid.md). 코어: `crates/dacctl-core/src/devices/fosi/`.

| 모델 | 전송 | 문서 | 단계 | 검증 |
| --- | --- | --- | --- | --- |
| DS3 | USB HID | [fosi/ds3.md](fosi/ds3.md) | L2 구현 (공식 웹앱 기준: 볼륨, 게인, 디지털 필터, 업샘플링, LED, EQ 켬/끔, 모드, 8밴드 PEQ Custom1–3, 전체 게인. 응답은 기능 리포트) | Unverified |
| C1 | USB HID | [fosi/c1.md](fosi/c1.md) | L2 구현 (공식 웹앱 기준: 볼륨, 게인, 마이크 켬/끔·볼륨·모니터·소음 감소. 게임 엔진·음성 변조·EQ는 뺌) | Unverified |
| ZH3 | USB HID | [fosi/zh3.md](fosi/zh3.md) | L2 구현 (공식 웹앱 기준: EQ 켬/끔, 프리셋 ROCK·VOCAL·BASS·TREBLE·CLEAR·SOFT·Custom, 커스텀 슬롯의 8밴드 PEQ와 전체 게인·저장. 볼륨·필터는 공식 화면에 없어 뺌. product string으로만 식별) | Unverified |
| ZH1 | USB HID | [fosi/zh1.md](fosi/zh1.md) | L2 구현 (공식 웹앱 기준: 볼륨, RCA 게인, 출력, 디지털 필터, 화면 밝기·꺼짐 시간, EQ 켬/끔, 프리셋, 사용자 모드 PEQ 1–3의 8밴드 PEQ와 전체 게인. 설정은 `55 AA` PARAMETER 프레임. 조명·AI PEQ·룸 보정·펌웨어 업데이트는 뺌) | Unverified |

지원하지 않는 모델:

| 모델 | 이유 | 출처 |
| --- | --- | --- |
| MD3 (뒷면 화면이 있는 휴대용 DAC) | 공식 웹앱의 MD3 화면은 장치 화면에 넣을 사진을 자르고 변환해 파일로 내보내는 도구일 뿐, 장치에 아무것도 보내지 않고 오디오 설정이 없습니다. USB ID와 product string도 공식 웹앱에 없습니다 | 공식 웹앱 정적 분석 (번들 `index-BFhAKBy3.js`의 `Md3View`와 문구 묶음, 2026-12-07) |
| C3 (StepSense 게이밍 사운드카드·DAC·앰프) | 공식 웹앱은 볼륨·게인·필터를 쓰지 않습니다 (장치의 슬라이더). 펌웨어마다 화면이 셋이고, EQ는 USB 모드(UAC 2.0만)와 게임 모드(켜고 끌 때 장치가 다시 연결되기도 함)에 묶여 있으며, 연결할 때 값을 다시 쓰고, 마이크 스위치는 UAC 1.0에서만 다시 읽지 않고 씁니다. 안전하게 내놓을 부분이 없습니다 ([공통 문서](fosi/hid.md#c3-지원하지-않음)) | 공식 웹앱 정적 분석 (번들 `index-BFhAKBy3.js`의 `c3Store`, `C3View`, `C3PageContent`, `C3PageContentV141`, `C3NextPage`, 2026-12-07) |

### SHANLING

공식 제어 소프트웨어는 Android용 Eddict Player의 "USB Control" 화면 하나입니다. 모델별 전송과 출처는 [SHANLING 개요](shanling/overview.md)에 있습니다.
코어: `crates/dacctl-core/src/devices/shanling/`. VID `0x20B1`은 XMOS의 것이라 모델마다 공식 앱이 받는 PID와 product string으로 찾습니다.

프로토콜: [SHANLING AA 55 HID](shanling/aa55.md) (`aa55.rs`, 리포트 `0x01`의 40바이트 `AA 55` 프레임).

| 모델 | 전송 | 문서 | 단계 | 검증 |
| --- | --- | --- | --- | --- |
| UA6 | USB HID | [shanling/ua6.md](shanling/ua6.md) | L2 구현 (공식 Android 앱 Eddict Player 2.3.8 기준: 볼륨, 게인, DAC 모드, 디지털 필터, 밸런스, 동축 출력, 버튼 기능, 화면 설정. 글꼴·글꼴 색은 뺌) | Unverified |
| UA6 II | USB HID | [shanling/ua6-ii.md](shanling/ua6-ii.md) | L2 구현 (같은 앱 기준: 볼륨, 게인, DAC 모드, 디지털 필터, 밸런스, 버튼 기능, 화면 설정) | Unverified |
| UA7 | USB HID | [shanling/ua7.md](shanling/ua7.md) | L2 구현 (같은 앱 기준: 볼륨, 게인, 앰프 모드(진공관·트랜지스터), 디지털 필터, 밸런스, 버튼 기능, 화면 설정. 글꼴과 앱이 숨긴 DRE는 뺌) | Unverified |
| UA1 II | USB HID | [shanling/ua1-ii.md](shanling/ua1-ii.md) | L2 구현 (같은 앱 기준: 볼륨, 게인, 디지털 필터, 밸런스, 화면 설정. 화면 오프셋은 뺌) | Unverified |
| EH50 | USB HID | [shanling/eh50.md](shanling/eh50.md) | L2 구현 (같은 앱 기준, 리포트 `0x03`: 볼륨, 켤 때 볼륨, 게인, 디지털 필터, 밸런스, 화면 설정, LED. PEQ·스테레오 강화·크로스피드(리포트 `0x01` 텍스트 명령)는 구현하지 않음) | Unverified |

프로토콜: [SHANLING C7 A3 HID](shanling/c7a3.md) (`c7a3.rs`, 리포트 ID 없는 8바이트 `C7 A3` 프레임. 모두 PID `0x301F`라서 product string으로 구분).

| 모델 | 전송 | 문서 | 단계 | 검증 |
| --- | --- | --- | --- | --- |
| H7 | USB HID (추정) | [shanling/h7.md](shanling/h7.md) | L2 구현 (공식 Android 앱 Eddict Player 2.3.8 기준: 볼륨, 게인, 디지털 필터, 밸런스, 자동 전원 끄기, 화면 설정. SyncLink·재생 모드는 뺌) | Unverified |
| H5 | USB HID (추정) | [shanling/h5.md](shanling/h5.md) | L2 구현 (같은 앱 기준: H7과 같고 싱글·듀얼 DAC 추가) | Unverified |
| H2 | USB HID (추정) | [shanling/h2.md](shanling/h2.md) | L2 구현 (같은 앱 기준: 볼륨, 게인, 디지털 필터, 밸런스, 자동 전원 끄기, 화면 설정. 재생 모드는 뺌) | Unverified |
| H0 | USB HID (추정) | [shanling/h0.md](shanling/h0.md) | L2 구현 (같은 앱 기준: 볼륨, 게인, 디지털 필터, 밸런스, 화면 설정) | Unverified |
| EH3 | USB HID (추정) | [shanling/eh3.md](shanling/eh3.md) | L2 구현 (같은 앱 기준: 볼륨, 게인, 디지털 필터, 밸런스, 화면 밝기. SRC·출력 선택·I2S 입력·SyncLink·재생 모드는 뺌) | Unverified |

지원하지 않는 모델 (product string은 공식 앱의 것. 이 문자열의 장치를 고르면 웹앱이 아래 이유를 알려 줌):

| 모델 | 이유 | 출처 |
| --- | --- | --- |
| UA1, UA1 Pro, UA2, UA3, UA1s, UA1 Plus, UA2 Plus, UA4, UA5 | 공식 앱이 USB HID가 아니라 USB 제어 전송의 벤더 요청(`bmRequestType 0x43`/`0xC3`, `bRequest 0xA0`/`0xA1`, `wIndex 0x09A0`)으로 제어합니다. WebHID로는 보낼 수 없고 dacctl에는 WebUSB 전송이 없습니다 | 공식 앱 Eddict Player 2.3.8 정적 분석, 2026-12-07 ([SHANLING 개요](shanling/overview.md#usb-벤더-요청-ua1-ua1-pro-ua2-ua3-ua1s-ua1-plus-ua2-plus-ua4-ua5)) |
| UA Mini | 공식 앱이 HID 클래스 SET_REPORT로 코덱(I2C 주소 `0x60`) 레지스터와 USB 칩 EEPROM에 값을 직접 씁니다. dacctl은 레지스터 명령을 보내지 않습니다 | 같음 ([SHANLING 개요](shanling/overview.md#ua-mini-코덱-레지스터와-eeprom-직접-쓰기)) |

## 공통 프로토콜 문서

- [iBasso HID8](ibasso/hid8.md): DC-Tonfa, DC-Elite, DC07 Pro, DC07 Ultra, DC-Nunchaku가 쓰는 8바이트 HID 프로토콜
- [iBasso HID64](ibasso/hid64.md): DC04 Ultra, Macchiato, D18이 쓰는 리포트 `0x4B` 프로토콜 (63바이트, 명령 `0x3F`가 HID8 그룹 명령을 실어 나름)
- [WalkPlay HID](walkplay/hid.md): NiceHCK Octave 등 여러 브랜드의 DSP 동글이 쓰는 리포트 `0x4B` 프로토콜
- [FiiO HID](fiio/hid.md): FiiO BTR25 등 FiiO·JadeAudio·SNOWSKY 장비가 쓰는 프로토콜 (`AA 0A` / `BB 0B` 프레임, CRC-8, 리포트 `0x07` 등). 장치는 product string으로 식별
- [TOPPING HID](topping/hid.md): TOPPING Home WEB 공식 웹앱이 제어하는 TOPPING 장비(`152A:8750`)의 16바이트 프레임 (`22 33 … 66 77`, CRC-16), 여러 프레임 값, PEQ 설정 형식, 하트비트. 장치는 product string으로 식별
- [TANCHJIM TTGK](tanchjim/ttgk.md): TANCHJIM STARGATE II 등 공식 TANCHJIM 앱의 TTGK 장비가 쓰는 리포트 `0x4B` 프로토콜 (WalkPlay 계열, 63바이트 프레임, 400 ms 간격)
- [TANCHJIM KT Micro](tanchjim/ktmicro.md): TANCHJIM ONE DSP 등 공식 TANCHJIM 앱의 DSP 이어폰(KT Micro 칩, VID `0x31B2`)이 쓰는 리포트 `0x4B` 레지스터 프로토콜 (10바이트 프레임, EQ 레지스터 `0x26`–`0x2F`, 마이크 게인 `0x65`, 커밋 `53`)
- [MOONDROP HID](moondrop/hid.md): MOONDROP HUB가 MOONRIVER3, DAWN PRO 2, FREEDSP PRO, FreeDSP Mini, DHA15 등에 쓰는 리포트 `0x4B` 프로토콜 (WalkPlay HID에서 갈라진 형태, 패딩한 프레임, EQ 번호와 자동 프리게인)
- [MOONDROP KTMicro 레지스터](moondrop/ktmicro.md): MOONDROP HUB가 CHU II DSP, OLD FASHIONED에 쓰는 리포트 `0x4B`의 10바이트 레지스터 프레임 (밴드 레지스터 `0x26` ~ `0x2F` 읽기·쓰기와 저장만)
- [MOONDROP 파라미터 HID](moondrop/param-hid.md): MOONDROP HUB가 MM3A 스피커와 Gaming Maestro 헤드셋(GM01 Pro, GM01)에 쓰는 같은 계열의 프로토콜 (밴드 값만 보내고 계수는 장치가 계산, 스피커의 펌웨어 조건, 헤드셋의 단계별 연결 확인)
- [Fosi Audio XMOS HID](fosi/hid.md): Fosi Audio DS3, C1, ZH3, ZH1 (그리고 같은 프레임을 쓰는 C3)의 프로토콜 (`77 <명령>` 63바이트 출력 리포트 `0x01`, 응답은 기능 리포트 `0x01`. ZH1의 설정은 `55 AA` PARAMETER 프레임, 응답은 입력 리포트)
- [SHANLING AA 55 HID](shanling/aa55.md): SHANLING UA6, UA6 II, UA7, UA1 II, EH50이 쓰는 40바이트 `AA 55` 프레임 (리포트 `0x01`, EH50은 `0x03`)
- [SHANLING C7 A3 HID](shanling/c7a3.md): SHANLING H7, H5, H2, H0, EH3이 쓰는 리포트 ID 없는 8바이트 `C7 A3` 프레임

## 작성 규칙

- 새 장비는 [`_template.md`](_template.md)를 복사해서 시작합니다. 여러 모델이 같은 프로토콜을 쓰면 공통 문서와 모델별 문서로 나눕니다.
- 바이트는 16진수 대문자 두 자리로 씁니다 (`19 30 CF 00`). 10진수가 필요하면 괄호로 함께 적습니다.
- 모든 사실에 **출처와 검증 상태**를 붙입니다. 추정은 "추정", 확인 안 된 것은 "미확인"이라고 명시합니다.
- 제조사 코드나 바이너리를 옮겨 적지 않습니다. 동작을 사실관계(바이트 표, 순서, 규칙)로 기술합니다.
- 알 수 없는 것은 각 문서의 "미해결 항목"에 모아 둡니다.
