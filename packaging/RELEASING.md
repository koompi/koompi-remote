# Releasing KOOMPI Remote

Installed apps (0.1.5 and later) update themselves from `updates/latest.json` on `main`
(docs/ARCHITECTURE.md §5.5, `apps/desktop/src-tauri/src/updater.rs`). An update reaches
users only when that file changes, so the order is: build, publish the release, test it,
then commit the manifest.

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

(cd apps/desktop && pnpm tauri build)  # Mac: .app.tar.gz + .sig and the .dmg
packaging/windows/build-in-docker.sh   # Windows: setup .exe + .sig in packaging/windows/out

mkdir -p "$out"
cp "target/release/bundle/macos/KOOMPI Remote.app.tar.gz"{,.sig} "$out/"
cp "target/release/bundle/dmg/KOOMPI Remote_${v}_aarch64.dmg" "$out/KOOMPI_Remote_${v}_aarch64.dmg"
cp "packaging/windows/out/KOOMPI_Remote_${v}_x64-setup.exe"{,.sig} "$out/"

# Renames the Mac archive to KOOMPI_Remote_X.Y.Z_aarch64.app.tar.gz, verifies every
# signature against tauri.conf.json's key and version, writes updates/latest.json.
python3 packaging/update-manifest.py "$v" "$out"

(cd "$out" && shasum -a 256 KOOMPI_Remote_${v}_aarch64.dmg KOOMPI_Remote_${v}_x64-setup.exe \
  KOOMPI_Remote_${v}_aarch64.app.tar.gz > SHA256SUMS.txt)
gh release create "v$v" --prerelease --title "KOOMPI Remote $v" \
  "$out/KOOMPI_Remote_${v}_aarch64.dmg" "$out/KOOMPI_Remote_${v}_x64-setup.exe" \
  "$out/KOOMPI_Remote_${v}_aarch64.app.tar.gz" "$out/SHA256SUMS.txt"
```

Then:

1. Test the release: install the `.dmg` and the setup by hand; check that every `url` in
   `updates/latest.json` downloads (`curl -sIL <url> | grep -i '^HTTP'`).
2. Commit `updates/latest.json` and push it to `main`. Installed apps find the update at
   their next check (10 s after start, then every 6 hours, or Settings › About › Check for
   updates), download it in the background, and install it when the user says so.
3. Close the shell that sourced `signing-env.sh` (or `unset TAURI_SIGNING_PRIVATE_KEY TAURI_SIGNING_PRIVATE_KEY_PASSWORD`).

Notes:

- The CI workflow (`.github/workflows/build-windows.yml`) has no key and builds without
  updater signatures: its installers are for testing, never for the manifest.
- Without the key in the environment, `build-in-docker.sh` builds an unsigned setup and
  removes any older `.sig` next to it; `update-manifest.py` then refuses that setup.
- `update-manifest.py` needs both platforms; `--partial` leaves one out, but the users on
  the missing platform then get an update error instead of "up to date".
- 0.1.5 is the first version with the updater: earlier versions are updated by hand once.
  Until `updates/latest.json` exists on `main`, each check of an installed 0.1.5 ends in
  `error` / `failed` (the manifest is a 404), so commit the 0.1.5 manifest as part of
  that release.
