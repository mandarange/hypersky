# HyperSky 개발 미리보기 | Apple Silicon Mac 전용 (미게시 초안)

한국어와 영어로 안내문을 표시하는 텍스트 전용 시험판입니다. 실제 키보드·마우스 입력 연동을 시험하는 버전이 아닙니다.

**신뢰된 시험자 전용, 미게시 ad hoc 임시 서명, Apple 공증 아님.** 서명은 배포자의 신원을 증명하지 않으며, macOS가 실행을 차단할 수 있습니다. 이 문서는 공식 릴리스가 아닙니다.

- 파일: `HyperSky-macos-arm64.zip`
- 공식 릴리스 태그: 없음. 태그가 생기기 전 게시·배포하지 마세요.
- 소스 커밋: `d729b14d770c1e3bf368ab896276514a9e2d9b7c`
- 외부 GitHub Actions artifact digest: `sha256:28acbdaeaa8732ca4a6833e10fdeec92b307791635b166efb04c71363942c644`
- 내부 앱 ZIP SHA-256: `c91dbb00f412c5d1d43e022612f5a3ea5f485982ddd0c26f1a653f33e7369106`
- 검증 run: [GitHub Actions run 50218451249](https://github.com/mandarange/hypersky/actions/runs/50218451249)
- artifact/자산: [artifact 17192790690](https://github.com/mandarange/hypersky/actions/runs/50218451249/artifacts/17192790690)
- manifest 및 자산은 위 run의 `HyperSky-macos-arm64` artifact에서 확인하세요.

다운로드한 공식 릴리스가 생기면, 압축을 풀기 전에 앱 ZIP의 SHA-256을 해당 릴리스에 게시된 값과 대조하세요. 값이 없거나 다르면 열지 마세요. 일치한 신뢰된 시험자만 압축을 풀고 `HyperSky.app`을 응용 프로그램 폴더로 옮기세요.

- **macOS 14 Sonoma:** Finder에서 앱을 우클릭한 뒤 **열기**를 선택하세요. 보안 경고가 뜨면 ‘열기’를 다시 누르지 말고 **취소**하세요. macOS 14 이전 버전의 지원 여부는 확인되지 않았습니다.
- **macOS 15 Sequoia 이상:** 앱을 이중 클릭하세요. 우클릭 > 열기로 보안 차단을 해제할 수 없습니다.

차단되거나 악성·손상·암호·권한 경고가 표시되면 무조건 중단하세요. macOS 보안 설정을 바꾸거나 예외를 추가·저장하지 마세요. 자세한 공식 안내는 [Apple의 안전하게 앱 열기 안내](https://support.apple.com/ko-kr/102445)를 따르되, 이 미공증 시험판이 차단되면 현재 범위에서는 실행하지 않습니다.

### 빌드별 권한

이 소스의 검증된 텍스트 전용 미리보기(`d729b14`)는 실제 키보드·마우스 입력과 화면 캡처를 수행하지 않으므로 손쉬운 사용 및 화면 기록 권한이 필요하지 않습니다. 권한을 요청하면 중단하세요. 이후 빌드는 해당 릴리스 문서에서 기능별 필요성을 별도로 확인하고, 사용하지 않는 기능에 권한을 미리 허용하지 마세요.
