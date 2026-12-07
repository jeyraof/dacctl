# SHANLING 개요

SHANLING USB DAC·앰프를 무엇으로 제어하는지, 모델마다 어떤 전송과 프로토콜을 쓰는지 정리한 문서입니다.
프로토콜별 문서는 [AA 55 HID](aa55.md) (UA6, UA6 II, UA7, UA1 II)이고, 모델별 문서는 [UA6](ua6.md), [UA6 II](ua6-ii.md), [UA7](ua7.md), [UA1 II](ua1-ii.md)입니다.
장비 표와 검증 상태는 [장비 목록](../README.md#shanling) 하나에만 적습니다.

## 공식 제어 소프트웨어

| 항목 | 내용 | 출처·검증 |
| --- | --- | --- |
| 공식 앱 | **Eddict Player (Android) 2.3.8**의 "USB Control"(중문 "USB耳放控制") 화면. SHANLING 공식 다운로드 페이지 https://shanling.com/download/76 의 APK(http://openwin.shanling.com:9000/pdf/sms/EddictPlayer.apk, SHA-256 `fb0a33ec74684298cad0fd6e3f09c66c75f80ead2d513bd27735fd89b36181b2`) | 브랜드 조사, 공식 앱 정적 분석 (jadx), 2026-12-07 |
| iOS | 제품 페이지: "iOS version of the app does not offer this feature due to the limitations by Apple" (UA6 제품 페이지의 Eddict Player 소개 그림) | 공식 제품 페이지 https://en.shanling.com/product/463 , 2026-12-07 |
| 공식 웹앱, Windows 제어 앱 | 찾지 못함 | 브랜드 조사, 2026-12-07 |
| Shanling Controller, Eddict Controller | 블루투스 앰프·스트리머용. USB DAC는 다루지 않음 | 브랜드 조사, 2026-12-07 |
| WalkPlay, KTMicro | 이 앱의 SHANLING 모델 중 WalkPlay·KTMicro 칩을 쓰는 것은 없음. devicePEQ, Contour도 SHANLING을 지원하지 않음 | 브랜드 조사, 2026-12-07 |

## 공식 앱이 장비를 고르는 방식

공식 앱 정적 분석 (`USBHeadphoneAmplifierList`, 각 화면의 `getDevice()`·`readyEndpoint()`), 2026-12-07.

1. 목록 화면은 USB 장치 중 device subclass가 2인 것(UA Mini PID `0x3024`, 펌웨어 업데이트 모드의 EH50·YBA P1은 예외)에서
   manufacturer 문자열에 `Shanling`, `ONIX`, `YBA`, `EarFun` 중 하나가 들어 있고 `FS`가 없으며, product string에 `UP`이 없는 장치를 고릅니다.
2. product string으로 제어 화면을 고릅니다 (아래 표). 각 화면은 다시 VID·PID와 manufacturer(`Shanling` 포함)로 장치를 찾습니다.
3. 모든 SHANLING USB DAC의 VID는 `0x20B1`(XMOS. 앱의 `Config.USB_SHANLING_VID = 8369`)입니다. XMOS VID는 여러 브랜드가 함께 쓰고, `0x301F`처럼 여러 SHANLING 모델이 같은 PID를 씁니다.
   그래서 dacctl은 `0x20B1` 전체를 장치 선택 창 필터에 넣지 않고, 공식 앱이 그 모델에 받아들이는 PID 필터(`name_filters`)와 product string(`product_names`)으로 찾습니다.

## 모델별 화면과 전송

출처: 공식 앱 정적 분석 (`USBHeadphoneAmplifierList.onItemClickListener`, 각 화면의 `getDevice()`·`readyEndpoint()`, `Config`), 2026-12-07. 실기기로 확인한 것은 없습니다.

| 모델 | product string | 공식 앱이 받는 PID | 화면 / 매니저 | 전송 | dacctl |
| --- | --- | --- | --- | --- | --- |
| UA6, UA6 II | `Shanling UA6`, `Shanling UA6 II` | `0x3039`, `0x303A` (두 모델 모두 둘 다 받음. product string으로 구분, `isUa6II`) | `UA6Activity` (`UA6Manager`는 보내는 데 쓰지 않음) | 인터페이스 2의 인터럽트 엔드포인트, 41바이트 `01 AA 55 …` 프레임, 9바이트 입력 ([AA 55 HID](aa55.md)) | **지원 (L2)** |
| UA7 | `Shanling UA7` | `0x3021` | `Xi2Activity` (ONIX XI2와 함께 씀) | AA 55 (같은 프레임, [UA7](ua7.md)) | **지원 (L2)** |
| UA1 II | `Shanling UA1 II` | `0x3033` | `UA1SecActivity` | AA 55 ([UA1 II](ua1-ii.md)) | **지원 (L2)** |
| H7, H5, H2, H0, EH3 | `Shanling H7`, `Shanling H5`, `Shanling H2`, `Shanling H0`, `Shanling EH3` | `0x301F` (함께 씀) | `H7_USBControl`/`H7Manager`(H7, H5, H2), `H0Activity`/`H0Manager`, `EH3_USBActivity`/`EH3Manager` | 인터페이스 4(H2는 3)의 인터럽트 엔드포인트, 리포트 ID 없는 8바이트 `C7 A3 …` 프레임 ([C7 A3 HID](c7a3.md)) | **지원 (L2)**: [H7](h7.md), [H5](h5.md), [H2](h2.md), [H0](h0.md), [EH3](eh3.md) |
| EH50 | `Shanling EH50` | `0x301F` | `P1Activity`/`P1UsbController` | 인터페이스 3, 리포트 3(41바이트 `03 AA 55 …`, AA 55와 같은 틀에 byte 5가 `00`) + 리포트 1(64바이트 텍스트 명령, PEQ) | **지원 (L2)**, 간단한 설정만. PEQ·효과는 구현하지 않음 ([EH50](eh50.md)) |
| UA1 | `Shanling UA1` | `0x302F` | `UA1Control` | USB 벤더 요청 (아래) | 지원하지 않음 |
| UA1 Pro | `Shanling UA1 Pro` | `0x302E` | `UA1ProControl` | USB 벤더 요청 | 지원하지 않음 |
| UA2 | `Shanling UA2` | `0x303F` | `UA2Control` | USB 벤더 요청 | 지원하지 않음 |
| UA3 | `Shanling UA3` | `0x302B` | `UA3NewActivity`/`UA3NewManager` | USB 벤더 요청 (인터페이스 6의 인터럽트 IN은 "다시 읽기" 알림으로만 읽음) | 지원하지 않음 |
| UA1s | `Shanling UA1s` | `0x301F` | `UA3NewActivity` | USB 벤더 요청 | 지원하지 않음 |
| UA1 Plus | `Shanling UA1 Plus` | `0x3027` | `UA3NewActivity` | USB 벤더 요청 | 지원하지 않음 |
| UA2 Plus | `Shanling UA2 Plus` | `0x3028` | `UA3NewActivity` | USB 벤더 요청 | 지원하지 않음 |
| UA4 | `Shanling UA4` | `0x3026` | `UA4Control`/`UA4Manager` | USB 벤더 요청 (HID 인터페이스 2가 있지만 앱은 쓰지 않음) | 지원하지 않음 |
| UA5 | `Shanling UA5` | `0x302D` | `UA5Control`/`UA5Manager` (옛 펌웨어는 `UA3Control`/`UA3Manager`) | USB 벤더 요청 | 지원하지 않음 |
| UA Mini | `Shanling UA Mini` (앞부분 일치) | `0x3024`, `0x3025` | `UaMiniActivity`/`UaMiniManager` | HID 클래스 SET_REPORT로 코덱(I2C 주소 `0x60`) 레지스터와 USB 칩 EEPROM에 값을 직접 씀 (아래) | 지원하지 않음 |

## 지원하지 않는 전송

### USB 벤더 요청 (UA1, UA1 Pro, UA2, UA3, UA1s, UA1 Plus, UA2 Plus, UA4, UA5)

공식 앱 정적 분석 (`UA1Control`, `UA1ProControl`, `UA2Control`, `UA3NewManager`, `UA4Manager`, `UA5Manager`, `UA3Manager`), 2026-12-07.

| 방향 | bmRequestType | bRequest | wValue | wIndex | 데이터 |
| --- | --- | --- | --- | --- | --- |
| 쓰기 | `0x43` (host→device, vendor, recipient "other") | `0xA0` | `0` | `0x09A0` | 7바이트(일부는 5바이트) `C7 A3 <명령> <값> …` |
| 읽기 | `0xC3` (device→host, vendor, recipient "other") | `0xA1` | `0` | `0x09A0` | 7, 8, 12, 16바이트 응답 |

HID 리포트가 아니라 USB 제어 전송의 벤더 요청이라서 WebHID로는 보낼 수 없고, dacctl에는 WebUSB 전송이 없습니다. 그래서 이 모델들은 `UNSUPPORTED`에 둡니다.
UA4는 HID 인터페이스가 있지만 공식 앱은 그것을 쓰지 않으므로, 그 인터페이스로 무엇이 통하는지는 알 수 없습니다 (아래 USB 설명자).

### UA Mini: 코덱 레지스터와 EEPROM 직접 쓰기

공식 앱 정적 분석 (`UaMiniActivity`, `UaMiniManager`), 2026-12-07.

- 모든 명령이 HID 클래스 SET_REPORT(`bmRequestType 0x21`, `bRequest 0x09`, `wValue 0x0200`, 인터페이스 0)로 가는 16바이트 프레임입니다.
  byte 0은 순번, byte 1–3은 읽기·쓰기와 대상(I2C 장치 주소 `0x60`/`0x61`, EEPROM)이고, byte 7–9는 24비트 레지스터 주소입니다.
- 볼륨은 코덱 레지스터 `0x090001`(앱의 `I2C_VOLUME_ITEM`)과 EEPROM 주소 `0x10`에, 디지털 필터는 코덱 레지스터 `0x090000`(`I2C_FILTER_ITEM`)과 EEPROM `0x202`에 쓰고,
  EEPROM `0x47`, `0x48`에도 씁니다 (무슨 설정인지는 확인하지 않음). 읽기도 같은 방식의 레지스터·EEPROM 읽기입니다.
- dacctl은 레지스터 명령을 보내지 않으므로 ([장비 안전 수칙](../../../CLAUDE.md#장비-안전-수칙), KTMicro·I2C 레지스터 프로토콜 규칙) 지원하지 않습니다.

## USB 설명자

공식 앱은 제어 인터페이스를 번호로 고르고(`getId() == 2`, `3`, `4`), 그 인터페이스를 claim한 뒤 엔드포인트 0을 IN, 1을 OUT으로 써서
`bulkTransfer`(Android는 인터럽트 엔드포인트에도 이것을 씀)와 `UsbRequest`로 바이트를 주고받습니다 (공식 앱 정적 분석, 2026-12-07).
그 인터페이스가 HID 인터페이스이고 바이트 0이 리포트 ID라는 것은 **추정**입니다. 근거:

| 근거 | 내용 | 출처 |
| --- | --- | --- |
| UA4 `20b1:3026` | 인터페이스 0 Audio Control, 1 Audio Streaming, **2 HID (class 3/0/0), 인터럽트 IN `0x82`, 인터럽트 OUT `0x03`**, 16바이트 패킷, 리포트 설명자 80바이트 | linux-hardware.org 공개 프로브 `97dbd9a004`, 2026-12-07 받음 |
| UA1 Plus `20b1:3027` | 같은 구성, 64바이트 패킷, 리포트 설명자 76바이트 | linux-hardware.org 공개 프로브 `f950ee0d79`, 2026-12-07 받음 |
| EH50 (`P1UsbController`) | 같은 AA 55 틀을 byte 0 = `0x03`으로, 텍스트 명령을 byte 0 = `0x01`로 보냄. 한 인터페이스에서 byte 0이 둘로 나뉘는 것은 번호 붙은 HID 리포트의 모양 | 공식 앱 정적 분석, 2026-12-07 |
| 체크섬 | AA 55 프레임의 체크섬은 byte 0이 `00`일 때 계산하고 그 뒤에 byte 0을 `01`로 바꿈. 즉 체크섬이 byte 0을 빼고 계산됨 | 같음 |

두 프로브의 리포트 설명자 내용(리포트 ID, 길이)은 공개되지 않았고, UA6 계열의 프로브는 찾지 못했습니다.
엔드포인트 순서(IN 먼저)는 프로브의 `0x82`, `0x03` 순서와 맞습니다.

## 넣지 않은 것

| 항목 | 이유 | 출처 |
| --- | --- | --- |
| EH1 | `Eh1Activity`는 펌웨어 버전(AA 55 page 0)만 읽고 OTA 업데이트만 함. 바꿀 설정이 없음 | 공식 앱 정적 분석, 2026-12-07 |
| EH2 | `Eh2Activity`가 있지만 목록 화면에서 열리지 않음 | 같음 |
| ONIX XI1, XI2, XP1, XP10, YBA P1, EarFun UA100 | 다른 브랜드 (같은 앱의 같은 화면을 씀) | 같음 |
| UP 시리즈, BA1, MW200 | 블루투스로만 제어 (목록 화면이 product string에 `UP`이 있는 장치를 뺌) | 같음, 브랜드 조사 |
| DAP | USB DAC가 아님 | 브랜드 조사 |

## 미해결 항목

- 모든 SHANLING 모델의 HID 리포트 설명자(리포트 ID, 입력·출력 리포트 길이). AA 55 모델은 출력 리포트 `0x01` 40바이트, 입력 8바이트로 추정합니다 ([AA 55 HID](aa55.md#전송-계층)).
- UA6와 UA6 II가 각각 `0x3039`, `0x303A` 중 어느 PID인지.
- 한 장치에 HID 인터페이스가 여럿이면 Chrome은 인터페이스마다 장치를 따로 보여 줍니다. 장치 선택 창에 같은 이름이 둘 나오면 어느 쪽이 제어 인터페이스인지.
