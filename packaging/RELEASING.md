# Releasing KOOMPI Remote

Installed apps (0.1.5 and later) update themselves (docs/ARCHITECTURE.md §5.5,
`apps/desktop/src-tauri/src/updater.rs`). Versions after 0.1.5 ask KOOMPI's admin first
(`https://dash.lab.koompi.com/api/public/remote/latest.json`, the onelab repository) and
read `updates/latest.json` on `main` only when the admin can't be reached or fails;
0.1.5 itself reads only that file. So the order is: build, publish the release, test it,
commit the manifest, then import the release on the admin.

## Once per release machine

- Updater key: `~/.tauri/koompi-remote.key`, made with
  `(cd apps/desktop && pnpm tauri signer generate -w ~/.tauri/koompi-remote.key)`.
  Its public half (`.key.pub`) is `plugins.updater.pubkey` in `tauri.conf.json`. Keep a
  backup of the private key and its password somewhere safe: without them no installed
  app can be updated again.
- Its password in the Keychain: `security add-generic-password -s koompi-remote-updater -a "$USER" -w`
  (asks for the password, so it stays out of the shell history).

## Each release (version `X.Y.Z`, already set in `Cargo.toml` and `tauri.conf.json`)

```sh
v=X.Y.Z
out=packaging/release/out/v$v        # ignored by git
source packaging/signing-env.sh      # exports the key for this shell, prints no secret
unset KR_USAGE_URL                   # a test address would be built in (usage counts, ARCHITECTURE §5.6)
unset KR_PROBLEMS_URL                # the same for problem reports (Report a Problem…, ARCHITECTURE §5.7)

(cd apps/desktop && pnpm tauri build)  # Mac: .app.tar.gz + .sig and the .dmg
# The whole Mac app must carry a valid signature (ad-hoc, signingIdentity "-"): with only the
# linker's signature macOS calls a downloaded copy "damaged" and offers no Open Anyway.
codesign --verify --deep --strict "target/release/bundle/macos/KOOMPI Remote.app"
packaging/windows/build-in-docker.sh   # Windows: setup .exe + .sig in packaging/windows/out
packaging/linux/build-in-docker.sh     # Linux: .AppImage + .sig in packaging/linux/out

mkdir -p "$out"
cp "target/release/bundle/macos/KOOMPI Remote.app.tar.gz"{,.sig} "$out/"
cp "target/release/bundle/dmg/KOOMPI Remote_${v}_aarch64.dmg" "$out/KOOMPI_Remote_${v}_aarch64.dmg"
cp "packaging/windows/out/KOOMPI_Remote_${v}_x64-setup.exe"{,.sig} "$out/"
cp "packaging/linux/out/KOOMPI_Remote_${v}_amd64.AppImage"{,.sig} "$out/"

# Renames the Mac archive to KOOMPI_Remote_X.Y.Z_aarch64.app.tar.gz, verifies every
# signature against tauri.conf.json's key and version, writes updates/latest.json.
python3 packaging/update-manifest.py "$v" "$out"

(cd "$out" && shasum -a 256 KOOMPI_Remote_${v}_aarch64.dmg KOOMPI_Remote_${v}_x64-setup.exe \
  KOOMPI_Remote_${v}_amd64.AppImage KOOMPI_Remote_${v}_aarch64.app.tar.gz > SHA256SUMS.txt)
gh release create "v$v" --prerelease --title "KOOMPI Remote $v" \
  "$out/KOOMPI_Remote_${v}_aarch64.dmg" "$out/KOOMPI_Remote_${v}_x64-setup.exe" \
  "$out/KOOMPI_Remote_${v}_amd64.AppImage" \
  "$out/KOOMPI_Remote_${v}_aarch64.app.tar.gz" "$out/SHA256SUMS.txt"
```

Then:

1. Test the release: install the `.dmg` and the setup, and run the AppImage, by hand; check that every `url` in
   `updates/latest.json` downloads (`curl -sIL <url> | grep -i '^HTTP'`).
2. Commit `updates/latest.json` and push it to `main`. Apps that read it (0.1.5, and newer
   ones while the admin can't be reached) find the update at their next check (10 s after
   start, then every 6 hours, or Settings › About › Check for updates), download it in the
   background, and install it when the user says so.
3. Import the release on the admin: as a super admin, KOOMPI Remote › Releases › Import
   from GitHub, which reads `updates/latest.json` from `main`. Apps that reach the admin
   get the update from their next check.
4. Close the shell that sourced `signing-env.sh` (or `unset TAURI_SIGNING_PRIVATE_KEY TAURI_SIGNING_PRIVATE_KEY_PASSWORD`).

Pausing a release: a super admin can pause it on the admin's Releases page, and the admin
offers the newest release that isn't paused instead (`204 No Content`, no update, when
every release is paused; before any release is imported it answers `404` and apps go on to
GitHub). That stops only the apps that reach the admin. 0.1.5 reads only GitHub, and while
the admin is unreachable every app gets `updates/latest.json`, so to stop a bad release
fully, also commit the previous `updates/latest.json` back to `main` (apps that already
installed it stay on it until a newer release).

Notes:

- Keep committing `updates/latest.json` for every release: 0.1.5 reads nothing else, it is
  every app's fallback while the admin is unreachable, and the admin imports from it.
- The Mac app is signed ad-hoc, not by an Apple Developer ID, and not notarised: the first
  launch of a downloaded copy needs System Settings › Privacy & Security › Open Anyway.
  Notarisation needs KOOMPI's Apple Developer Program membership (the same item as OneLab
  Control's D7); Tauri then signs and notarises with `APPLE_SIGNING_IDENTITY`, `APPLE_ID`,
  `APPLE_PASSWORD` and `APPLE_TEAM_ID`.
- The CI workflow (`.github/workflows/build-windows.yml`) has no key and builds without
  updater signatures: its installers are for testing, never for the manifest.
- Without the key in the environment, `build-in-docker.sh` builds an unsigned setup and
  removes any older `.sig` next to it; `update-manifest.py` then refuses that setup.
- `update-manifest.py` needs all three platforms; `--partial` leaves one out, but the users on
  the missing platform then get an update error instead of "up to date".
- 0.1.5 is the first version with the updater: earlier versions are updated by hand once.
  Until `updates/latest.json` exists on `main`, each check of an installed 0.1.5 ends in
  `error` / `failed` (the manifest is a 404), so commit the 0.1.5 manifest as part of
  that release.
