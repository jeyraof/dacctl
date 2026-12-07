# MOONDROP Gaming Maestro (GM01)

공통 프레임 형식, 명령, 응답 해석, 적용 순서는 [MOONDROP 파라미터 HID 공통 문서](param-hid.md)를 따릅니다.
프로토콜, 설정, 순서는 [GM01 Pro](gm01-pro.md)와 **모두 같고**, PID와 이름, 그림만 다릅니다. 이 문서는 다른 점과 이 모델을 따로 넣은 근거를 다룹니다.

## 요약

| 항목 | 값 |
| --- | --- |
| 제품 | MOONDROP Gaming Maestro 시리즈의 표준형 무선 게이밍 헤드셋 **GM01** (GM01 Pro의 아래 모델, 중국 JD.com 전용, 199 RMB). Pro와 같은 네 가지 연결, 같은 2.4 GHz 연결, 같은 온라인 DSP. 진동판과 외관이 다름. 색상 검정·빨강, 흰색·파랑 (공개 제품 정보) |
| 전송 | USB HID, 리포트 `0x4B` ([전송 계층](param-hid.md#전송-계층)). dacctl이 여는 것은 2.4 GHz 수신기 |
| 식별 정보 | VID `0x35D8` / PID `0x012D` (301). product string은 쓰지 않음 |
| 이름 | moondroplab.com에 제품 페이지가 없어 공식 웹앱의 표기 **"Gaming Maestro"** (시리즈 이름이기도 함. 제품 이름은 GM01) |
| 계열 | 헤드셋 계열 (GM01 Pro와 같은 클래스, 같은 설정 묶음 `gaming-maestro`) |
| 공식 웹앱의 차이 | USB 연결 이벤트 뒤 1000 ms 기다렸다가 연결 (`connectEventSettleDelay`, GM01 Pro는 기본값 200 ms). 장치 그림(검정·빨강, 흰색·파랑). 그 밖의 설정은 GM01 Pro와 같음 |
| 단계 | **L2 (Unverified)**: 공식 웹앱 기준으로 구현, 실기기 미확인. 시뮬레이터 `?demo=moondrop.gaming-maestro` |

## 이 모델을 따로 넣은 근거

공식 웹앱 1.11.2는 PID 301을 "Gaming Maestro", PID 307을 "GM01 Pro"로 따로 등록하고, 두 클래스가 같은 설정 묶음(`sharedConfigGroupId: "gaming-maestro"`)과 같은 기능을 씁니다.
"Gaming Maestro"가 GM01 Pro의 다른 판(지역판, 수신기 id)인지, 따로 공개된 제품인지, 발표되지 않은 제품인지를 공개 자료로 확인했습니다 (2026-12-07).

| 근거 | 내용 |
| --- | --- |
| [Gotham Pro Audio, 2026-08-22](https://www.gothamproaudio.com/en/notices/moondrop-2026-autumn-new-products/) | "MOONDROP Gaming Maestro Series GM01 PRO & GM01". GM01 PRO와 함께 JD.com 전용 "Gaming Maestro GM 01"을 발표: Pro와 같은 네 가지 연결, 같은 2.4G 연결, 같은 온라인 DSP, 다른 진동판(나노 티타늄 결정 복합), 다른 외관, 199 RMB. GM01 PRO의 색상은 Black/Gold와 Platinum |
| [吉吉国王Pro, 搜狐, 2026-09-28](https://www.sohu.com/a/1081930161_122433433) | "左边的黑红和白蓝是GM01的配色，右边的黑金和白金是GM01Pro的配色": GM01은 검정·빨강과 흰색·파랑, GM01 Pro는 검정·금색과 흰색·금색. GM01 표준판 199, Pro 299 RMB |
| 공식 웹앱의 장치 그림 | PID 301("Gaming Maestro")의 SKU 그림은 검정·빨강, 흰색·파랑. PID 307("GM01 Pro")은 검정·금색, 흰색·금색 |

**결론:** PID 301 "Gaming Maestro"는 **따로 공개된 제품인 표준형 GM01**입니다 (색상이 공개 자료의 GM01과 일치, 같은 DSP를 쓴다는 발표와 공식 웹앱의 같은 설정 묶음이 일치). 같은 제품의 다른 판이 아니므로 GM01 Pro와 별도 모델로 넣었습니다.
이름은 규칙대로 moondroplab.com에 없으니 공식 웹앱의 "Gaming Maestro"를 씁니다. 사용자가 찾기 쉽게 이름을 "GM01"로 바꿀지는 검토가 필요합니다.

## 설정 필드, EQ, 연결과 적용

[GM01 Pro](gm01-pro.md)와 같습니다: 10밴드 PEQ, EQ 번호 99(늘 PEQ), 자동 프리게인, 전체 게인 없음, 단계마다 `80 31 00` 링크 확인, 저장 `01 01 00` + `01 04 00`.

## 안전 수칙

[공통 문서](param-hid.md#안전-수칙)와 같습니다.

## 실기기 확인 기록

없음.

## 미해결 항목

- 실기기 확인 전부 ([공통 문서의 미해결 항목](param-hid.md#미해결-항목)).
- GM01이 중국 밖에서도 PID 301로 팔리는지, 다른 PID의 판이 있는지.
- 연결 이벤트 뒤 1000 ms 대기가 필요한 이유 (수신기 초기화로 추정).
