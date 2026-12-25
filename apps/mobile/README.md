# KOOMPI Remote for iOS and Android

See and control a computer from a phone or tablet. This app is a viewer: it can't
share its own screen, and it has one session at a time.

It is written with [Exact](https://exact.expo.dev), Expo's toolchain for native apps
(beta). There is no React Native, no `package.json` and no `ios/` or `android/` project.

| Path | What |
|---|---|
| `app.contract` | Routes, the commands and what follows each answer |
| `home` `session` `settings` `ui` `.contract` | Screens and shared parts |
| `app.forma` | Colours (from `DESIGN.md`), radii, icons |
| `app.test.contract` | Screen tests, run without a device |
| `text/` | Khmer and English. Generated: edit `build.ts` or the desktop's `en.ts`/`km.ts` |
| `modules/remote/` | The native module: `module.contract`, Swift and Kotlin |
| `native/build.sh` | Builds the Rust core, `crates/kr-mobile`, into the module |
| `release/` | Packaging, app icon, privacy manifest, the pinned Exact revision |

The core holds every fact and setting. It sends one document, `RemoteState`, and takes
commands that answer `""` or a code. Gestures, zoom and decoding are Rust too
(`crates/kr-mobile/src/touch.rs`, `video.rs`), so both platforms behave the same.

## Set up

1. Rust, Bun, Xcode; for Android a JDK 17+, the SDK, the NDK and `ANDROID_HOME`.
2. Clone Exact at the revision in `release/EXACT_REVISION` and install its CLI as in
   <https://exact.expo.dev/docs/start.md>. `EXACT_CHECKOUT` below is that clone.
3. `rustup target add aarch64-apple-ios aarch64-apple-ios-sim aarch64-linux-android`

## Work on it

```sh
cd apps/mobile
bun text/build.ts            # after changing texts
native/build.sh              # after changing crates/ (or: ios-sim, ios, android)
exact fmt && exact check ios && exact check android && exact test
```

A computer to connect to, without touching a real screen:

```sh
cargo run -p kr-mobile --example demo_host -- --password secret123
```

Then set the server in the app's Settings to `<this machine>:47810`
(`10.0.2.2:47810` from an Android emulator).

For the iOS Simulator, build with Exact's own tool; `exact dev ios` can't build this app:

```sh
cd "$EXACT_CHECKOUT"
cargo run --locked -p exact-apple-tool -- build simulator --app <repo>/apps/mobile/app.contract development
```

For Android, `exact build android --profile app-drop` makes `.exact/build/android/app.apk`.
Don't change `modules/` while a build runs.

Rules that are easy to break:

- A column with `height` or `min-height="100%"` and padding needs `box-sizing="border-box"`.
  Without it the padding comes on top, and the screen scrolls although everything fits.
- Timers (`task`) belong in `app.contract`: Exact refuses them on a route's screen.
- `session` is a pushed page, not `fullscreen`. On iOS that would take the root out of its
  window, and the page would never hear of the keyboard or a rotation.
- The root has `interactive-widget="overlays-content"`: the page keeps its size and
  `keyboardHeight` says what the keyboard covers, on both platforms.
- Set `color` on every label in a filled button. Android's own button colour wins otherwise.

## In the background

Android 15 closes an app's connections a few seconds after it leaves the screen, also while
it shows the system's file picker; iOS suspends it. A foreground service would prevent that
on Android, but Exact accepts no `<service>` in a manifest. So the core brings a lost session
back when the person returns within five minutes (`crates/kr-mobile/src/app.rs`,
`Shared::resume`): same password, chat and files, and files picked meanwhile are sent then.
Without a password, the person at the computer is asked to accept again.

## Rust on Android

Exact packages no native library but its own. So `native/build.sh` puts the core into
`kr-core.aar` as a raw resource, and `KrCore.kt` copies it to the app's private folder and
loads it. Exact doesn't support this officially, and two things follow:

- R8 **reorders the parameters of native methods by type**. They are declared in that order
  already (`KrCore.kt`, `jni.rs`). `release/check-android.sh` compares a built package with
  the list it expects; `package.sh` runs it.
- Google Play forbids downloading code. This core is part of the package, but a review may ask.

If Exact learns to package `lib/*.so`, drop the resource and load the library normally.

## Release

Needed once, and not in this repository:

- [ ] **Privacy policy**: publish it and set `"privacy_policy"` (https) in `app.json`, then run
      `bun text/build.ts`. It shows under Settings › About, and `package.sh` stops refusing.
- [ ] **Khmer** marked `REVIEW: new (mobile)` in `text/build.ts`, read by a native speaker.
- [ ] **Store accounts** with the app ID `org.koompi.remote`, screenshots, age rating, and
      the privacy forms. `release/PrivacyInfo.xcprivacy` declares a device ID, used for
      the app to work, not linked to a person and not for tracking.
- [ ] **Export compliance**: sessions are encrypted end to end by the app itself (Noise, crate
      `snow`), not only by iOS. Decide the answer once; App Store Connect asks at each upload,
      because this Exact revision can't write `ITSAppUsesNonExemptEncryption` into the app.
- [ ] **A computer for the reviewers**: an address and password that work during review.
- [ ] **Signing**: an Apple distribution certificate and App Store profile; a Play upload key.

`package.sh` takes several minutes. Don't change this folder while it runs: it stops at the end
if a file differs. Each release, with the version in `Cargo.toml` and `app.json` and a higher `buildNumber`:

```sh
cd apps/mobile
export EXACT_CHECKOUT=~/Developer/exact ANDROID_HOME=~/Library/Android/sdk
release/package.sh android          # prints "expect"; --rehearsal needs no commit or policy
release/package.sh ios
in=~/koompi-remote-release/<version>-<build>
```

Then sign. This uploads nothing:

```sh
# Android: JDK 17+, and bundletool-all-1.18.3.jar in EXACT_BUNDLETOOL
#   EXACT_STORE_KEYSTORE  EXACT_STORE_ALIAS  EXACT_STORE_PASSWORD  EXACT_STORE_CERT_SHA256
exact release android --store-input $in-android --expect <expect> --out $in-android-signed --json
# iOS: EXACT_APPLE_TEAM  EXACT_APPLE_PROFILE  EXACT_STORE_CERT_SHA256
exact release ios --store-input $in-ios --expect <expect> --out $in-ios-signed --json
```

Upload the signed `.aab` in Play Console and the `.ipa` with Transporter, first to internal
testing and TestFlight. Keep `symbols.zip` and `receipt.json` with each release. More, with
EAS Submit: `toolchain/guides/store.md` in the Exact checkout.
