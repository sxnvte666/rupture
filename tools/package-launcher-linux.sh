#!/usr/bin/env bash
# Build the signed Linux release: signed AppImage (it is also the update payload) and latest.json.
# Needs: cargo install tauri-cli --version '^2' --locked
# Environment: TAURI_SIGNING_PRIVATE_KEY (key text or file path), TAURI_SIGNING_PRIVATE_KEY_PASSWORD,
#              MAKO_UPDATE_ENDPOINT (https URL of latest.json), MAKO_UPDATE_PUBKEY (public key text).
#              Without them it uses ~/.mako/mako-update.key, ~/.mako/mako-update.key.pub and the stable channel.
# Optional: --config-extra FILE  extra Tauri config merged last, and --skip-manifest (both used by
#           a local http server).
#           --unsigned  build a plain AppImage without updater signing or self-update. Needs no environment.
# Releases: the Linux release workflow builds signed AppImages with the Linux-only update key (GitHub
# environment linux-release, public half tools/linux-update.key.pub) and the GitHub release feed as endpoint.
#           --v3  also ship an x86-64-v3 (AVX2) client; the launcher uses it on CPUs that support it (x86-64 only).
#           --pgo  build the client with profile-guided optimization (needs cargo-pgo, the Minecraft files and a GPU or
#           software Vulkan, see tools/build-client-fast.py).
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
extra=""
skip_manifest=0
unsigned=0
v3=0
pgo=0
while [ $# -gt 0 ]; do
  case "$1" in
    --v3) v3=1; shift ;;
    --pgo) pgo=1; shift ;;
    --config-extra) extra="${2:?--config-extra needs a file}"; shift 2 ;;
    --skip-manifest) skip_manifest=1; shift ;;
    --unsigned) unsigned=1; skip_manifest=1; shift ;;
    *) echo "Unknown argument: $1" >&2; exit 2 ;;
  esac
done

if [ "$unsigned" = 0 ]; then
  # Like tools/package-launcher-windows.ps1: the update key pair in ~/.mako and the stable endpoint are the
  # defaults, so a signed build needs no environment on the founder's machines.
  keys="$HOME/.mako"
  : "${MAKO_UPDATE_ENDPOINT:=https://updates.makoclient.com/stable/latest.json?target={{target}}&arch={{arch}}&current_version={{current_version}}}"
  export MAKO_UPDATE_ENDPOINT
  if [ -z "${MAKO_UPDATE_PUBKEY:-}" ] && [ -f "$keys/mako-update.key.pub" ]; then
    MAKO_UPDATE_PUBKEY="$(tr -d '\r\n' < "$keys/mako-update.key.pub")"
    export MAKO_UPDATE_PUBKEY
  fi
  if [ -z "${TAURI_SIGNING_PRIVATE_KEY:-}" ] && [ -f "$keys/mako-update.key" ]; then
    export TAURI_SIGNING_PRIVATE_KEY="$keys/mako-update.key"
  fi
  for name in TAURI_SIGNING_PRIVATE_KEY MAKO_UPDATE_ENDPOINT MAKO_UPDATE_PUBKEY; do
    if [ -z "${!name:-}" ]; then echo "$name is not set and ~/.mako has no key pair (mako-update.key, mako-update.key.pub)." >&2; exit 1; fi
  done
else
  unset TAURI_SIGNING_PRIVATE_KEY MAKO_UPDATE_ENDPOINT MAKO_UPDATE_PUBKEY
fi
command -v cargo-tauri >/dev/null || { echo "Install the Tauri CLI first: cargo install tauri-cli --version '^2' --locked" >&2; exit 1; }
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD="${TAURI_SIGNING_PRIVATE_KEY_PASSWORD-}"

cd "$root"
target="$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')"
version="$(python3 - "$extra" <<'PY'
import json, sys
config = json.load(open('crates/mako-launcher/tauri.conf.json'))
if sys.argv[1]:
    config.update(json.load(open(sys.argv[1])))
print(config['version'])
PY
)"
out="$root/.local/release/$version"
work="$root/.local/release-work"
rm -rf "$out" "$work"
mkdir -p "$out" "$work"

if [ "$v3" = 1 ] || [ "$pgo" = 1 ]; then
  fast=(--out "$work/client-fast")
  [ "$v3" = 1 ] && fast+=(--v3)
  [ "$pgo" = 1 ] && fast+=(--pgo)
  python3 "$root/tools/build-client-fast.py" "${fast[@]}"
  client="$work/client-fast/mako-client"
  client_v3="$work/client-fast/mako-client-v3"
else
  cargo build --release -p mako-client
  client="$target/release/mako-client"
  client_v3=""
fi
python3 - "$client" "$work/tauri.linux.json" "$unsigned" "$client_v3" <<'PY'
import json, os, sys
signed = sys.argv[3] == "0"
resources = {sys.argv[1]: "mako-client"}
if sys.argv[4]:
    resources[sys.argv[4]] = "mako-client-v3"
config = {
    "bundle": {"active": True, "targets": ["appimage"], "createUpdaterArtifacts": signed,
               "resources": resources},
}
if signed:
    config["plugins"] = {"updater": {"pubkey": os.environ["MAKO_UPDATE_PUBKEY"], "requireSignedVersion": True}}
json.dump(config, open(sys.argv[2], "w"))
PY
configs=(--config "$work/tauri.linux.json")
[ -n "$extra" ] && configs+=(--config "$extra")

manifest="$root/crates/mako-launcher/Cargo.toml"
backup="$work/Cargo.toml.orig"
cp "$manifest" "$backup"
restore() { cp "$backup" "$manifest"; }
trap restore EXIT
(cd crates/mako-launcher && NO_STRIP=true cargo tauri build --bundles appimage "${configs[@]}" >"$work/build.log" 2>&1) || {
  echo "Build failed. Last lines of $work/build.log:" >&2
  tail -n 40 "$work/build.log" >&2
  exit 1
}

bundle="$target/release/bundle/appimage"
appimage="$(find "$bundle" -maxdepth 1 -name '*.AppImage' -printf '%T@ %p\n' | sort -rn | head -n1 | cut -d' ' -f2-)"
[ -f "$appimage" ] || { echo "No AppImage in $bundle" >&2; exit 1; }
[ "$unsigned" = 1 ] || [ -f "$appimage.sig" ] || { echo "Bundle output is incomplete in $bundle" >&2; exit 1; }
host_arch="$(uname -m)"
case "$host_arch" in
  x86_64) linux_platform=linux-x86_64 ;;
  aarch64|arm64) linux_platform=linux-aarch64 ;;
  *) echo "Unsupported Linux architecture: $host_arch" >&2; exit 1 ;;
esac
name="MakoClient-$version-$linux_platform"
cp "$appimage" "$out/$name.AppImage"
[ "$unsigned" = 1 ] || cp "$appimage.sig" "$out/$name.AppImage.sig"
(cd "$out" && sha256sum "$name.AppImage" > "SHA256SUMS-linux")

if [ "$skip_manifest" = 0 ]; then
  python3 "$root/tools/release-manifest.py" --version "$version" --endpoint "$MAKO_UPDATE_ENDPOINT" --out "$out" \
  --artifact "$out/$name.AppImage" --platform "$linux_platform" --platform "${linux_platform}-appimage"
fi

if [ "$unsigned" = 1 ]; then
  echo "Unsigned AppImage: $out/$name.AppImage"
  exit 0
fi
base="${MAKO_UPDATE_ENDPOINT%%\?*}"
base="${base%/*}"
echo
echo "Release folder: $out"
echo "Upload by hand:"
echo "  $name.AppImage, $name.AppImage.sig, SHA256SUMS-linux  ->  $base/$version/"
echo "  latest.json  ->  ${MAKO_UPDATE_ENDPOINT%%\?*}   (upload last, after the artifacts)"
