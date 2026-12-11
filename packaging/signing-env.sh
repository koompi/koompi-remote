# Source this file (bash or zsh) before a release build, so `pnpm tauri build` and
# packaging/windows/build-in-docker.sh sign the updater artifacts (docs/ARCHITECTURE.md §5.5):
#
#   source packaging/signing-env.sh
#
# Exports TAURI_SIGNING_PRIVATE_KEY (the contents of ~/.tauri/koompi-remote.key) and
# TAURI_SIGNING_PRIVATE_KEY_PASSWORD (from the macOS Keychain, service
# koompi-remote-updater). Never prints either value. Fails, exporting nothing, when the key
# file or the Keychain item is missing. packaging/RELEASING.md says how to create them.

if (return 0 2>/dev/null); then :; else
  echo "signing-env.sh: source it instead: source packaging/signing-env.sh" >&2
  exit 1
fi

__kr_signing_env() {
  local key_file="$HOME/.tauri/koompi-remote.key"
  local service="koompi-remote-updater"
  local key password
  if [ ! -s "$key_file" ]; then
    echo "signing-env.sh: no updater private key at $key_file" >&2
    echo "  create it: (cd apps/desktop && pnpm tauri signer generate -w \"$key_file\")" >&2
    return 1
  fi
  if ! command -v security >/dev/null 2>&1; then
    echo "signing-env.sh: the macOS 'security' tool is missing (the key password is in the Keychain)" >&2
    return 1
  fi
  if ! password="$(security find-generic-password -s "$service" -w 2>/dev/null)" || [ -z "$password" ]; then
    echo "signing-env.sh: no Keychain item '$service' with the key's password" >&2
    echo "  add it: security add-generic-password -s $service -a \"\$USER\" -w" >&2
    return 1
  fi
  if ! key="$(cat "$key_file")" || [ -z "$key" ]; then
    echo "signing-env.sh: cannot read $key_file" >&2
    return 1
  fi
  export TAURI_SIGNING_PRIVATE_KEY="$key"
  export TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$password"
  echo "signing-env.sh: updater signing key loaded (TAURI_SIGNING_PRIVATE_KEY, TAURI_SIGNING_PRIVATE_KEY_PASSWORD)" >&2
}

__kr_signing_env
__kr_signing_env_status=$?
unset -f __kr_signing_env
if [ "$__kr_signing_env_status" -ne 0 ]; then
  unset __kr_signing_env_status
  return 1
fi
unset __kr_signing_env_status
