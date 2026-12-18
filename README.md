# HyperSky

[한국어](README.ko.md)

HyperSky is a local, text-only preview with a Rust/Tauri desktop shell. It shows a short message in English or Korean and follows your system’s light or dark theme. It does not capture the screen, send keyboard or mouse input, or run automation.

## Try the preview

1. Keep the entire [apps/web](apps/web/) directory together. Open `apps/web/index.html` from your local copy in a browser. No build or server is required.
2. The page starts in English. Choose **한국어** to see **텍스트 전용**, then **English** to return to **Text only**.
3. Change the system color scheme. The header symbol and text should stay visible against both backgrounds.

## Apple Silicon preview

This unnotarized preview is for **trusted testers only**. Its ad hoc signature does not verify the publisher. **macOS may block the app; if it does, it cannot be run within this guidance.** See [Apple’s app download security guidance](https://support.apple.com/ko-kr/102445).

Only extract the app after checking the official distribution source and the app ZIP SHA-256 against the official release notes. On macOS 14 Sonoma, start the first launch from Finder with **right-click > Open**. Select Apple’s official **“Open Anyway”** confirmation only as a trusted tester after checking the hash again. This may save an exception. Stop unconditionally for malware, corruption, credential, or permission warnings. Do not run if the hash differs or macOS blocks it. Do not weaken macOS security or add another exception.

- Source/target SHA: `d729b14d770c1e3bf368ab896276514a9e2d9b7c`
- Internal app ZIP SHA-256: `c91dbb00f412c5d1d43e022612f5a3ea5f485982ddd0c26f1a653f33e7369106`
- External asset/run: [manifest](docs/macos-preview/manifest.txt) · [workflow run](https://github.com/mandarange/hypersky/actions/runs/50218451249)

This `d729b14` text-only build does not need Accessibility or Screen Recording access. Later builds may need Accessibility only for real keyboard/mouse input and Screen Recording only for screen capture. Do not pre-authorize unused features.

## Check locally

From the repository root, run the static check with a POSIX shell, `grep` and `sed`:

```sh
sh scripts/smoke.sh
```

Expected output: `Offline preview smoke passed`. This checks files and references, not rendering. For desktop build and test commands, see [Contributing](CONTRIBUTING.md). Local build checks cover Apple Silicon macOS. Windows and Linux runtime behavior and installers are unverified. Application bundling is disabled in the current configuration.

## Security and license

Read the [security policy](SECURITY.md) before sharing a security concern. The [MIT License](LICENSE) allows modification and commercial use of the software and associated documentation. Dependencies retain their own licenses.

The HyperSky name and F2 logo are outside the MIT License. You may fork the repository as is and use the unchanged brand to introduce HyperSky. Altering the brand or using it in a modified or commercial app requires permission. See the [brand terms](TRADEMARK.md).
