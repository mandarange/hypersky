# HyperSky

[한국어](README.ko.md)

HyperSky is a local, text-only preview with a Rust/Tauri desktop shell. It shows a short message in English or Korean and follows your system’s light or dark theme. It does not capture the screen, send keyboard or mouse input, or run automation.

## Try the preview

1. Keep the entire [apps/web](apps/web/) directory together. Open `apps/web/index.html` from your local copy in a browser. No build or server is required.
2. The page starts in English. Choose **한국어** to see **텍스트 전용**, then **English** to return to **Text only**.
3. Change the system color scheme. The header symbol and text should stay visible against both backgrounds.

## Apple Silicon preview

Check **Apple menu > About This Mac** for your chip and macOS version. This text-only preview is for Apple Silicon, not Intel. Its **ad hoc signature does not verify the publisher**. Apple has not notarized it. **Trusted testers only.** The [build record](docs/mac-preview-release.md) is unpublished evidence, not a download page. Do not install before an official release.

**Stop immediately for malware or corruption warnings, any permission request, or any password prompt except the one below.** Stop if an app or website asks for a password or if the prompt appears again.

1. When available, download `HyperSky-macos-arm64.zip` from the official release. Before extracting, run this in Terminal if you saved it in Downloads:

   ```sh
   shasum -a 256 "$HOME/Downloads/HyperSky-macos-arm64.zip"
   ```

2. Compare all 64 characters at the start of the output with the **app ZIP SHA-256** in that release. Stop if it is missing or different.
3. In Finder, double-click the ZIP and move `HyperSky.app` to **Applications**.
4. For the first launch from Applications:
   - **macOS 14 Sonoma:** Right-click (or Control-click) the app and choose **Open**. Cancel any warning dialog. Support before macOS 14 is unverified.
   - **macOS 15 Sequoia or later:** Double-click the app. Right-click > Open cannot override a security block.

5. If macOS blocks the app solely because it cannot verify the developer or notarization, recheck the official source and the app ZIP SHA-256. Only trusted testers may follow [Apple’s guidance](https://support.apple.com/102445) and choose **System Settings > Privacy & Security > Security > Open Anyway**. Stop if the option is missing. You may enter your [Mac login password](https://support.apple.com/guide/mac-help/mh40616/mac) **once**, only if macOS itself prompts you in a system dialog immediately after you choose Open Anyway. The one-time limit is a HyperSky project rule. The app does not receive your password. Confirming that you want to open the app **saves an exception for this app**.

The text-only build `d729b14` needs neither Accessibility nor Screen Recording access.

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
