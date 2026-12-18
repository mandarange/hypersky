# HyperSky

[한국어](README.ko.md)

HyperSky is a local, text-only preview with a Rust/Tauri desktop shell. It shows a short message in English or Korean and follows your system’s light or dark theme. It does not capture the screen, send keyboard or mouse input, or run automation.

## Try the preview

1. Keep the entire [apps/web](apps/web/) directory together. Open `apps/web/index.html` from your local copy in a browser. No build or server is required.
2. The page starts in English. Choose **한국어** to see **텍스트 전용**, then **English** to return to **Text only**.
3. Change the system color scheme. The header symbol and text should stay visible against both backgrounds.

## Apple Silicon preview

Check **Apple menu > About This Mac** for your chip and macOS version. This text-only preview is for Apple Silicon, not Intel. Its **ad hoc signature does not verify the publisher**. Apple has not notarized it. If macOS blocks it, you cannot launch it using these instructions. See [Apple’s Mac app security guidance](https://support.apple.com/102445).

1. Trusted testers only: download `HyperSky-macos-arm64.zip` from the official release. An Actions artifact is unpublished evidence, not a distribution link. Before extracting, run this in Terminal if you saved it in Downloads:

   ```sh
   shasum -a 256 "$HOME/Downloads/HyperSky-macos-arm64.zip"
   ```

2. Compare all 64 characters at the start of the output with the **app ZIP SHA-256** in that release. Stop if it is missing or different.
3. In Finder, double-click the ZIP and move `HyperSky.app` to **Applications**.
4. For the first launch from Applications:
   - **macOS 14 Sonoma:** Right-click (or Control-click) the app and choose **Open**. If a warning appears, cancel it rather than choosing Open again, which saves an exception. Support before macOS 14 is unverified.
   - **macOS 15 Sequoia or later:** Double-click the app. Right-click > Open cannot override a security block.

**Stop unconditionally if macOS shows a malware, corruption, credential, or permission warning.** Do not add or save exceptions or change security settings. The text-only build `d729b14` needs neither Accessibility nor Screen Recording access. Follow [Apple’s safe app-opening guidance](https://support.apple.com/102445); if this preview is blocked, do not launch it under these instructions.

Check the release notes for each later build. Automated input may require Accessibility. Screen Recording applies only to builds with screen capture. Do not grant access in advance for features you do not use.

## Check locally

From the repository root, run the static check with a POSIX shell, `grep` and `sed`:

```sh
sh scripts/smoke.sh
```

Expected output: `Offline preview smoke passed`. This checks files and references, not rendering. For desktop build and test commands, see [Contributing](CONTRIBUTING.md). Local build checks cover Apple Silicon macOS. Windows and Linux runtime behavior and installers are unverified. Application bundling is disabled in the current configuration.

## Security and license

Read the [security policy](SECURITY.md) before sharing a security concern. The [MIT License](LICENSE) allows modification and commercial use of the software and associated documentation. Dependencies retain their own licenses.

The HyperSky name and F2 logo are outside the MIT License. You may fork the repository as is and use the unchanged brand to introduce HyperSky. Altering the brand or using it in a modified or commercial app requires permission. See the [brand terms](TRADEMARK.md).
