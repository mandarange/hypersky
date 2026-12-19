# HyperSky: early development / 초기 개발 기록

These two changes were merged in the previous repository. The headings describe features, not pull request numbers in this repository.

아래 두 변경은 이전 저장소에서 병합됐습니다. 현재 저장소의 PR 번호와 혼동하지 않도록 기능별로 정리했습니다.

## Desktop shell and local preview / 데스크톱 앱 골격과 로컬 미리보기

The Rust/Tauri desktop window opens the same local page you can view in a browser. The page displays a short message in English or Korean. An offline check verifies the preview files and their references. The preview does not read the screen or control the computer.

Rust와 Tauri로 만든 데스크톱 창에서 브라우저와 같은 로컬 페이지를 열도록 했습니다. 영어와 한국어로 짧은 안내문을 볼 수 있습니다. 미리보기 파일과 파일 간 참조를 확인하는 오프라인 검사도 추가했습니다. 화면을 읽거나 컴퓨터를 조작하는 기능은 없습니다.

## F2 Overdrive icons / F2 Overdrive 아이콘

The web header uses different symbols for light and dark backgrounds. Browser tabs use 16 px and 32 px icons. The desktop project includes PNG, ICNS and ICO icons. The offline check allows the two local header symbols and rejects external image sources.

웹 상단에는 밝은 배경과 어두운 배경에 맞춰 다른 심볼을 표시합니다. 브라우저 탭에는 16px와 32px 아이콘을, 데스크톱 프로젝트에는 PNG·ICNS·ICO 아이콘을 적용했습니다. 오프라인 검사에서는 로컬 헤더 심볼 두 개를 허용하고 외부 이미지 주소를 거부합니다.
