# Third-party code and dependencies in `native/`

## Copied or adapted code

None that we know of. We read other open-source projects for ideas. We have not compared this code with theirs line by line.

## Dependencies

All come from crates.io, with the exact versions and checksums of `native/Cargo.lock`, and are used on
macOS only. Apart from `bitflags` and `libc` they are bindings to parts of macOS.

### Already in the `Cargo.lock` of the app, same version

| Package | Version | Licence | Source | Asked for by |
| --- | --- | --- | --- | --- |
| `bitflags` | 2.13.2 | MIT OR Apache-2.0 | https://github.com/bitflags/bitflags | another package here |
| `block2` | 0.6.2 | MIT | https://github.com/madsmtm/objc2 | `mac-capture` |
| `dispatch2` | 0.3.1 | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 | `mac-capture` |
| `libc` | 0.2.191 | MIT OR Apache-2.0 | https://github.com/rust-lang/libc | `mac-capture` |
| `objc2` | 0.6.5 | MIT | https://github.com/madsmtm/objc2 | `mac-capture` |
| `objc2-app-kit` | 0.3.2 | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 | `mac-capture` |
| `objc2-core-foundation` | 0.3.2 | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 | `mac-capture` |
| `objc2-core-graphics` | 0.3.2 | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 | `mac-capture` |
| `objc2-encode` | 4.1.0 | MIT | https://github.com/madsmtm/objc2 | another package here |
| `objc2-foundation` | 0.3.2 | MIT | https://github.com/madsmtm/objc2 | `mac-capture` |
| `objc2-io-surface` | 0.3.2 | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 | another package here |

### New with `native/`

| Package | Version | Licence | Source | Asked for by |
| --- | --- | --- | --- | --- |
| `objc2-core-audio` | 0.3.2 | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 | another package here |
| `objc2-core-audio-types` | 0.3.2 | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 | another package here |
| `objc2-core-media` | 0.3.2 | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 | `mac-capture` |
| `objc2-core-video` | 0.3.2 | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 | `mac-capture` |
| `objc2-screen-capture-kit` | 0.3.2 | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 | `mac-capture` |
