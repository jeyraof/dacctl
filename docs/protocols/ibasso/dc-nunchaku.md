# iBasso DC-Nunchaku

공통 프레임 형식, 응답 매칭, 쓰기 규칙은 [HID8 공통 문서](hid8.md)를 따릅니다.
DC-Nunchaku는 [DC07 Pro](dc07-pro.md)와 거의 같고, **게인이 2단계이며 Screen 그룹 F3에 Work Mode(진공관 / AB급)가 있습니다.** 이 문서는 차이만 적습니다.
명령 목록, 공통 필드, 연결 절차는 [DC07 Pro 문서](dc07-pro.md)를 보세요.

## 요약

| 항목 | 값 |
| --- | --- |
| 전송 | USB HID, [iBasso HID8](hid8.md) (8바이트, report ID 없음) |
| 식별 정보 | VID `0x2FC6` / PID `0xF0B9` (61625), USB product string `iBasso DC-Nunchaku` |
| 설정이 장치에 저장됨 | 예로 보임 (공식 웹앱 `persistsSettings: true`, 미확인) |
| 단계 | **L2 (Unverified)**: 공식 웹앱대로 구현하고 테스트를 통과했지만 실기기로 확인하지 않음 |

제품 이름은 iBasso Nunchaku (USB DAC & 진공관 앰프)입니다. 공식 웹앱은 "Nunchaku"로, 내부 분류명은 `DC09`로 부릅니다.
dacctl의 이름 "DC-Nunchaku"는 USB product string을 따른 것입니다.

## 출처와 검증 상태

| 출처 | 내용 | 신뢰도 |
| --- | --- | --- |
| 공식 iBasso UAC 웹앱 `https://ibasso.com/uac/`, 번들 `assets/index-CGS7YA-J.js` (HTTP Last-Modified 2026-11-24 09:37:53 GMT, 번들에 버전 문자열 없음)와 화면 `Dc09View-dNuraZ_s.js`, 2026-12-06 내려받음 | 장치 식별, 초기 조회, 프레임 바이트, 필드 배치, 값 범위와 라벨 | 높음 (제조사 구현). **실기기 미확인** |
| [dum1pr0/ibasso-control](https://github.com/dum1pr0/ibasso-control) (Android 앱 2.1.9 정적 분석) | 같은 필드 배치 (게인 2단계, Screen F3 Work Mode `0` Tube, `1` AB) | 중간 (교차 확인만) |
| 실기기 테스트 | 없음 | — |

## 앱별 메뉴 이름

DC07 Pro의 [표](dc07-pro.md#앱별-메뉴-이름)와 같고, 아래 항목이 다릅니다. 출처: 공식 웹앱 번들 (2026-12-06).

| 필드 | 공식 웹앱 (영어) | 공식 웹앱 (중국어) | 공식 웹앱 (일본어) | dacctl |
| --- | --- | --- | --- | --- |
| Codec F2 | Gain Level (Low / High) | 增益档位 (低增益 / 高增益) | (영어) | Gain |
| Screen F1 | Volume Key Control (**켬 = `1`**) | 灭屏音量旋钮调节音量 | 音量キー制御 | Lock Volume Knob When Screen Off (켬 = `1`) |
| Screen F3 | Work Mode (Tube / Class AB) | 工作模式 (胆机 / AB 类) | 動作モード (真空管 / AB級) | Work Mode |

웹앱은 게인과 Work Mode를 한 카드에 보여 줍니다.

## 설정 필드

DC07 Pro와 같은 규칙입니다. "쓰기"가 `00`인 필드는 항상 `00`으로, 나머지는 마지막으로 조회한 값으로 씁니다.

### Filter 그룹 (`0x20`)

DC07 Pro와 같습니다: F0 디지털 필터 (다섯 가지), F1 HP 필터 (`0` 끔, `1` 켬), F2와 F3은 항상 `00`.

### Codec 그룹 (`0x30`), 조회는 CMD `0x60`

| 필드 | 설정 (`SettingId`) | 값 | 쓰기 |
| --- | --- | --- | --- |
| F0 | `coaxial_output` | `0` 끔, `1` 켬 | 설정 값 |
| F1 | `balance` | 장치 `0`..`20` (가운데 `10`). dacctl은 `-10`..`+10` | 설정 값 |
| F2 | `gain` | `0` Low, `1` High | 설정 값 |
| F3 | — | — | `00` |

- 게인은 2단계입니다 (웹앱 `gainLevels: 2`). 웹앱은 응답 값이 `0`보다 크면 High로 표시하고, `0` 또는 `1`만 보냅니다.
  dacctl은 `0`과 `1`만 보냅니다. 장치가 `2` 이상을 보고하면 dacctl은 그 값을 선택지에 없는 값으로 둡니다.

### Screen 그룹 (`0x40`), 조회는 CMD `0x61`

| 필드 | 설정 (`SettingId`) | 값 | 쓰기 |
| --- | --- | --- | --- |
| F0 | `screen_rotation` | `0` 기본 (0°), `1` 180° | 설정 값 |
| F1 | `screen_off_key_lock` | `0` 노브 동작, `1` 잠금 (**추정**) | 설정 값 (장치 값 그대로) |
| F2 | `screen_timeout` | `0` 10초, `1` 20초, `2` 30초, `3` 항상 켜짐 | 설정 값 |
| F3 | `amp_mode` | `0` Tube (진공관), `1` Class AB | 설정 값 |

- **Work Mode**: 앰프 단을 진공관과 AB급 중에서 고릅니다 (라벨 기준. 소리가 실제로 어떻게 바뀌는지는 미확인).
  공식 웹앱은 Screen 응답의 네 필드를 모두 읽어 두고, 화면 설정을 바꿀 때도 Work Mode를 그대로 다시 씁니다.
- **Screen F1**: 이 모델의 웹앱 화면은 Tonfa처럼 **장치 값 `1`일 때 켬**으로 표시합니다 (DC07 Pro·Ultra 화면과 반대).
  같은 중국어 이름("화면이 꺼진 상태에서 볼륨 노브로 음량 조절")을 쓰는데 표시 방향만 다르므로, 어느 쪽이 맞는지는 웹앱만으로 알 수 없습니다.
  dacctl은 Tonfa 실기기 동작에 맞춰 `1` = 잠금으로 봅니다 (**추정**). 자세한 내용은 [DC07 Pro 문서](dc07-pro.md#screen-f1-화면이-꺼졌을-때-볼륨-노브-잠금)를 보세요.

## 명령 목록

DC07 Pro와 같은 조회 5개와 설정 4종입니다. Screen 설정만 네 필드를 모두 씁니다:

```
19 40 BF 00 <회전> <키 잠금> <꺼짐 시간> <Work Mode>
```

## 연결 절차

DC07 Pro와 같습니다 (`58` → `59` → `42` → `60` → `61`, 각 500 ms, dacctl은 1회 재시도).

## 예시

현재 Screen 그룹이 `회전 0, 키 잠금 1, 30초, Class AB`일 때 화면을 항상 켜짐으로 바꾸는 경우 (Work Mode는 그대로):

```
조회 응답: 61 xx xx xx 00 01 02 01
설정 전송: 19 40 BF 00 00 01 03 01
```

이어서 Work Mode를 Tube로 바꾸면 `19 40 BF 00 00 01 03 00`을 보냅니다.

## 안전 수칙

- [DC07 Pro](dc07-pro.md#안전-수칙)와 같습니다.

## 미해결 항목

- 실기기로 확인한 것이 없습니다. 첫 보고에서 볼 것: 조회 응답 `byte1..3`, Screen 그룹 F3의 실제 값.
- Screen F1의 켬/끔 방향. 웹앱 화면이 DC07 Pro·Ultra와 반대로 표시하므로 특히 확인이 필요합니다.
- Work Mode를 바꿀 때 소리가 끊기거나 지연이 있는지 (진공관 예열 등).
- HP Filter의 뜻 ([DC07 Pro](dc07-pro.md#미해결-항목)와 같음).
- 자발 보고를 보내는지.
