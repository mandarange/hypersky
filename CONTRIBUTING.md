# Contributing / 기여 안내

Start a focused branch from the latest `origin/dev` and target `dev` with a pull request. Do not push directly to `dev` or `main`, or force-push. Keep both [English](README.md) and [Korean](README.ko.md) guidance in sync.

최신 `origin/dev`에서 한 가지 변경을 위한 브랜치를 만들고 `dev` 대상으로 PR을 제출하세요. `dev`와 `main`에 직접 푸시하거나 강제 푸시하지 마세요. 한영 안내를 함께 갱신하세요.

## Local checks / 로컬 검사

Run `sh scripts/smoke.sh` from the repository root. For UI changes, check English and Korean in both themes. Keep images local and include all referenced files. Report the results and any skipped checks with reasons. Remove personal details from screenshots and logs.

저장소 루트에서 `sh scripts/smoke.sh`를 실행하세요. 화면 변경 시 한영 두 언어를 밝은 테마와 어두운 테마에서 확인하세요. 이미지는 로컬 파일만 사용하고 참조한 파일을 모두 포함하세요. 검사 결과와 생략한 항목의 이유를 적고 캡처와 로그에서 개인정보를 지우세요.

Desktop checks require Rust, Cargo, rustfmt, Clippy and the [Tauri platform prerequisites](https://v2.tauri.app/start/prerequisites/). Run the following from the same directory with the locked dependencies cached. On a fresh machine, allow dependency downloads by omitting `--offline` on the first pass. Keep `--locked`.

데스크톱 검사에는 Rust, Cargo, rustfmt, Clippy와 [운영체제별 Tauri 준비 사항](https://v2.tauri.app/start/prerequisites/)이 필요합니다. 의존성이 캐시에 있다면 같은 위치에서 아래 명령을 실행하세요. 처음 설치할 때는 다운로드가 가능하도록 첫 실행에서 `--offline`만 빼고 `--locked`는 유지하세요.

```sh
cargo fmt --all -- --check
cargo check --workspace --all-targets --locked --offline
cargo clippy --workspace --all-targets --locked --offline -- -D warnings
cargo build --workspace --locked --offline
cargo test --workspace --locked --offline
```

Keep `Cargo.lock` tracked. Exclude generated files, credentials, private links and machine-specific paths. For security concerns, follow [SECURITY.md](SECURITY.md).

`Cargo.lock`은 추적 대상입니다. 생성 파일, 인증 정보, 내부 링크, 개인 컴퓨터의 절대 경로는 제외하세요. 보안 문제는 [보안 안내](SECURITY.md)를 따르세요.
