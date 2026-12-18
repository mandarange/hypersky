# S-07 호스트 시험 계약 v1.2 부록

이 부록은 v1.1 정본을 대체하지 않는다. 제품 조합판에서만 공유 중지 제어기의 의존성 경계를 명시한다.

## 허용 그래프

```text
hypersky-host-check -> hypersky-mock -> hypersky-emergency
```

- `hypersky-host-check`는 동일 workspace의 `crates/mock-supervisor`에 대한 정상 로컬 의존성 한 건만 가진다.
- `hypersky-mock`는 동일 workspace의 `crates/emergency`에 대한 `hypersky-emergency` 정상 로컬 의존성 한 건만 가진다.
- `hypersky-emergency`는 정상 의존성이 없다.
- 별칭, `optional`, target-specific, dev/build, registry, Git, 외부 경로, 추가 기능 의존성은 거부한다.
- 각 패키지는 동일 workspace member ID와 manifest/source 경로를 사용해야 한다. lockfile의 resolved package ID와 source도 대조한다.
- `hypersky-emergency`는 edition 2021, `publish = false`, 기능 선언 없음(`features = {}`)이며 lib와 `mac_input_stop` 시험만 허용한다. Desktop과 mock이 해석한 emergency ID는 같아야 한다.
- `tests/s07/pins`는 잠금 파일·manifest·시험 목록의 SHA-256을 고정한다. `tests/s07/names` 순서는 Desktop 6, emergency 8+5, host 21, mock 2+14+3+4+3+4+21(`decision_boundary`)이다. 기존 70건과 추가 21건을 합쳐 11개 대상 91건을 모두 요구한다. 각 대상별로 목록·실행 이름을 대조한다. 고정값과 검사기 변경은 별도 QA·Security 검수와 Lead 승인이 필요하다.

## 유지되는 v1.1 경계

host의 단일 lib target, `--no-default-features`, 목록과 실행 집합의 정확한 일치, 정적 금지 패턴, 중복·무시·누락 시험 거부, fail-closed checkout/부모/tree 검사를 그대로 유지한다. 앱 실행, 실제 입력, 권한, IPC, 서명, 공증, Gatekeeper, 배포는 이 계약의 성공 범위가 아니다.

## 검사 요구

CI는 위 폐쇄 허용목록을 metadata와 manifest에서 확인하고, emergency 의존성 0건과 mock 의존성 정확히 1건을 확인한다. 외부 의존성, 별칭·옵션·target 조건·추가 target·build script·lock 변조를 부정 시험으로 거부한다. 이 부록은 `a0d3dbfe97b3f8b894b73f20f479ae05563548e9` 로컬 후보에 적용한 기준이며, 원격 PR 반영은 별도 승인 대상이다.
