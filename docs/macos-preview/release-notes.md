# HyperSky macOS preview (Apple Silicon)

**Audience:** trusted testers only. This is an unnotarized macOS preview. Its ad hoc signature does not verify the publisher. macOS may block the app; if it does, it cannot be run within this guidance.

- Source/target commit: `d729b14d770c1e3bf368ab896276514a9e2d9b7c`
- Artifact: `HyperSky-macos-arm64.zip`
- Internal app ZIP SHA-256: `c91dbb00f412c5d1d43e022612f5a3ea5f485982ddd0c26f1a653f33e7369106`
- Signature: `ad-hoc`
- Notarized: `false`
- Manifest and asset: [manifest](manifest.txt)
- Workflow run: https://github.com/mandarange/hypersky/actions/runs/50218451249
- Apple guidance: https://support.apple.com/ko-kr/102445

Check the official distribution source and the ZIP SHA-256 before extracting. On macOS 14 Sonoma, use Finder **right-click > Open**. If Apple presents its official **Open Anyway** confirmation, trusted testers may select it only after checking the hash again. This can save an exception. Stop unconditionally for malware, corruption, credential, or permission warnings. Do not weaken macOS security or add another exception.

The `d729b14` build is text-only and does not need Accessibility or Screen Recording access. Later builds must state these separately: Accessibility only for real keyboard/mouse input, Screen Recording only for screen capture. Do not pre-authorize unused features.
