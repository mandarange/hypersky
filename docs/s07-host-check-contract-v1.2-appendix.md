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
- `tests/s07/pins`는 잠금 파일·manifest·시험 목록의 SHA-256을 고정한다. `tests/s07/names` 순서는 Desktop 6, emergency 8+5, host 36, mock 2+14+3+4+3+4+21(`decision_boundary`)이다. 기존 91건과 호스트의 승인·관측·기록 10건, 계획 검증 5건을 합쳐 11개 대상 106건을 모두 요구한다. 각 대상별로 목록·실행 이름을 대조한다. 고정값과 검사기 변경은 별도 QA·Security 검수와 Lead 승인이 필요하다.

## 유지되는 v1.1 경계

host의 단일 lib target, `--no-default-features`, 목록과 실행 집합의 정확한 일치, 정적 금지 패턴, 중복·무시·누락 시험 거부, fail-closed checkout/부모/tree 검사를 그대로 유지한다. 앱 실행, 실제 입력, 권한, IPC, 서명, 공증, Gatekeeper, 배포는 이 계약의 성공 범위가 아니다.

## 검사 요구

CI는 위 폐쇄 허용목록을 metadata와 manifest에서 확인하고, emergency 의존성 0건과 mock 의존성 정확히 1건을 확인한다. 외부 의존성, 별칭·옵션·target 조건·추가 target·build script·lock 변조를 부정 시험으로 거부한다. 모의 호스트의 추가 계약은 아래와 같다.

- `HostPort::commit(job)`은 호출자가 관측이나 허용 여부를 넘길 수 없다. `start_mock_owner`를 초기화할 때만 합성 관측원을 지정한다. 기본 데스크톱 경로에는 관측을 쓰는 주체가 없다. 표시·승인·실행에서 근거가 없거나 관측 세대가 바뀌면 실행하지 않는다.
- 시작 시각부터 30틱을 적용한다. 합성 호스트에서만 단조 시계 1초를 1틱으로 환산한다. 승인 전후와 읽기 모두 기한 이상이면 종료하며, 실제 기기의 시간 정책은 정하지 않는다.
- 세션에서 접수된 요청 번호는 4,096개까지 보관하고 이후 접수를 거절한다. 감사·입력·대체 호출 이력은 각각 최근 256개만 유지하고 누적 입력 수는 별도 보존한다. 영속 저장이나 재시작 시 복원은 없으며 `Send`·`Navigate`·일반 요청의 `P0`는 접수하지 않는다.
- `HostPort::submit_plan`은 같은 우선순위의 합성 제안 1~20개만 읽기 전용으로 검증한다. 호출자는 자원 상황을 모의한다. 저사양·메모리 압박·과열 시 동시 검증을 1개로 줄인다. 시간 초과·요청 제한·서버 오류·스트림 단절에서만 동일 역할과 일치하는 미리보기로 한 번 대체한다. 이는 실제 모델 호출이나 효과 재시도가 아니다. 소유자에게 원래 순서로 접수하며 개별 승인·정지 규칙은 바뀌지 않는다.
