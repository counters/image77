#!/bin/sh
# image77 installer for Linux (x86_64) and macOS (Intel / Apple Silicon).
#
# What this script does:
#   1. Fetches the latest release manifest from GitHub over HTTPS.
#   2. Chooses the newest Linux build whose glibc requirement is satisfied by
#      the system, or the matching macOS build.
#   3. Downloads the archive and verifies its SHA-256 checksum.
#   4. Installs the app into the user's home directory (no sudo):
#        Linux: ~/.local/bin/image77
#               ~/.local/share/applications/image77.desktop
#        macOS: ~/Applications/Image77.app
#
# This script does not use sudo, does not change shell profiles, and does not
# write outside the user's home directory and a temporary directory.
#
# Optional environment overrides (mainly for testing):
#   IMAGE77_MANIFEST_URL  Release manifest URL.
#   IMAGE77_INSTALL_DIR   Linux binary directory (default: ~/.local/bin).

set -eu

APP_NAME="image77"
APP_TITLE="Image77"
DEFAULT_MANIFEST_URL="https://github.com/counters/image77/releases/latest/download/latest.json"
MANIFEST_URL="${IMAGE77_MANIFEST_URL:-$DEFAULT_MANIFEST_URL}"

OS=""
ARCH=""
TMP_DIR=""
MANIFEST_FILE=""
VERSION=""
HOST_GLIBC=""
PLATFORM_KEY=""
PLATFORM_URL=""
PLATFORM_FILE=""
PLATFORM_SHA256=""
ARCHIVE_PATH=""
EXTRACT_DIR=""
BINARY_PATH=""
DESKTOP_FILE=""
LINUX_INSTALL_DIR=""

log() {
  printf '==> %s\n' "$*"
}

warn() {
  printf 'warning: %s\n' "$*" >&2
}

die() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}

cleanup() {
  if [ -n "${TMP_DIR:-}" ] && [ -d "$TMP_DIR" ]; then
    rm -rf "$TMP_DIR"
  fi
}

trap cleanup 0
trap 'exit 1' HUP INT TERM

require_command() {
  command -v "$1" >/dev/null 2>&1 || die "required command not found: $1"
}

detect_platform() {
  os_name=$(uname -s)
  arch_name=$(uname -m)

  case "$os_name" in
    Linux) OS="linux" ;;
    Darwin) OS="macos" ;;
    *) die "unsupported operating system: $os_name (supported: Linux, macOS)" ;;
  esac

  case "$arch_name" in
    x86_64|amd64) ARCH="x86_64" ;;
    arm64|aarch64) ARCH="aarch64" ;;
    *) die "unsupported architecture: $arch_name" ;;
  esac

  if [ "$OS" = "linux" ] && [ "$ARCH" != "x86_64" ]; then
    die "Linux $ARCH builds are not published; only Linux x86_64 is supported"
  fi
}

download_file() {
  dl_url=$1
  dl_dest=$2
  dl_max_time=$3

  # Allow HTTPS only, including redirects.
  curl --fail --location --silent --show-error \
    --proto '=https' --proto-redir '=https' --tlsv1.2 \
    --connect-timeout 15 --max-time "$dl_max_time" \
    --retry 3 --retry-delay 2 \
    --output "$dl_dest" "$dl_url" || die "download failed: $dl_url"
}

# Read a top-level string field from latest.json.
# The manifest is generated with two-space indentation and one field per line.
manifest_top_field() {
  mtf_field=$1
  sed -n "s/^  \"$mtf_field\": \"\\([^\"]*\\)\",*$/\\1/p" "$MANIFEST_FILE" | head -n 1
}

# Read a string field from one platform object in latest.json.
manifest_platform_field() {
  mpf_key=$1
  mpf_field=$2
  sed -n "/^    \"$mpf_key\": {$/,/^    }/p" "$MANIFEST_FILE" \
    | sed -n "s/^      \"$mpf_field\": \"\\([^\"]*\\)\",*$/\\1/p" \
    | head -n 1
}

version_ge() {
  # Succeeds when dotted numeric version $1 is greater than or equal to $2.
  vg_left=$1
  vg_right=$2
  awk -v left="$vg_left" -v right="$vg_right" 'BEGIN {
    n = split(left, a, ".")
    m = split(right, b, ".")
    limit = (n > m) ? n : m
    for (i = 1; i <= limit; i++) {
      x = (i <= n) ? a[i] + 0 : 0
      y = (i <= m) ? b[i] + 0 : 0
      if (x > y) exit 0
      if (x < y) exit 1
    }
    exit 0
  }'
}

detect_glibc() {
  glibc_line=$(getconf GNU_LIBC_VERSION 2>/dev/null || true)
  glibc_version=$(printf '%s\n' "$glibc_line" | awk '{print $2}')

  if [ -z "$glibc_version" ]; then
    # Fallback for minimal systems where getconf is not available.
    glibc_line=$(ldd --version 2>/dev/null | head -n 1 || true)
    case "$glibc_line" in
      *GLIBC*) glibc_version=$(printf '%s\n' "$glibc_line" | awk '{print $NF}') ;;
      *) glibc_version="" ;;
    esac
  fi

  [ -n "$glibc_version" ] || die "could not detect glibc; Linux builds require a glibc-based system (Ubuntu, Debian, etc.)"
  HOST_GLIBC=$glibc_version
}

load_platform_details() {
  lpd_key=$1
  PLATFORM_URL=$(manifest_platform_field "$lpd_key" url)
  PLATFORM_FILE=$(manifest_platform_field "$lpd_key" file)
  PLATFORM_SHA256=$(manifest_platform_field "$lpd_key" sha256)

  [ -n "$PLATFORM_URL" ] || die "manifest has no url for platform $lpd_key"
  [ -n "$PLATFORM_FILE" ] || die "manifest has no file name for platform $lpd_key"
  [ -n "$PLATFORM_SHA256" ] || die "manifest has no sha256 for platform $lpd_key"
}

select_linux_platform() {
  detect_glibc
  log "System glibc: $HOST_GLIBC"

  primary_glibc=$(manifest_platform_field linux-x86_64 glibc)
  [ -n "$primary_glibc" ] || die "release manifest has no glibc metadata; publish a newer release"

  selected=""
  selected_glibc=""

  # Newest build first; pick the first build compatible with this system.
  for key in linux-x86_64 linux-x86_64-legacy-24.04 linux-x86_64-legacy; do
    required=$(manifest_platform_field "$key" glibc)
    [ -n "$required" ] || continue
    if version_ge "$HOST_GLIBC" "$required"; then
      selected=$key
      selected_glibc=$required
      break
    fi
  done

  [ -n "$selected" ] || die "no published Linux build supports glibc $HOST_GLIBC"
  PLATFORM_KEY=$selected
  log "Selected build: $PLATFORM_KEY (requires glibc $selected_glibc)"
}

select_macos_platform() {
  PLATFORM_KEY="darwin-$ARCH"
  log "Selected build: $PLATFORM_KEY"
}

download_manifest() {
  MANIFEST_FILE="$TMP_DIR/latest.json"
  log "Fetching release manifest"
  download_file "$MANIFEST_URL" "$MANIFEST_FILE" 120
  [ -s "$MANIFEST_FILE" ] || die "release manifest is empty"
  grep -q '"platforms"' "$MANIFEST_FILE" || die "release manifest has an unexpected format"

  VERSION=$(manifest_top_field version)
  [ -n "$VERSION" ] || die "release manifest has no version"
}

sha256_file() {
  sf_file=$1
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$sf_file" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$sf_file" | awk '{print $1}'
  elif command -v openssl >/dev/null 2>&1; then
    openssl dgst -sha256 "$sf_file" | awk '{print $NF}'
  else
    die "no SHA-256 tool found (need sha256sum, shasum, or openssl)"
  fi
}

verify_sha256() {
  vs_file=$1
  vs_expected=$2

  case "$vs_expected" in
    ""|*[!0-9a-f]*) die "invalid SHA-256 in manifest: $vs_expected" ;;
  esac
  [ "${#vs_expected}" -eq 64 ] || die "invalid SHA-256 length in manifest"

  vs_actual=$(sha256_file "$vs_file")
  if [ "$vs_actual" != "$vs_expected" ]; then
    die "SHA-256 mismatch for $vs_file (expected $vs_expected, got $vs_actual)"
  fi
  log "SHA-256 verified"
}

fetch_archive() {
  ARCHIVE_PATH="$TMP_DIR/$PLATFORM_FILE"
  log "Downloading $PLATFORM_FILE"
  download_file "$PLATFORM_URL" "$ARCHIVE_PATH" 600
  verify_sha256 "$ARCHIVE_PATH" "$PLATFORM_SHA256"
}

extract_archive() {
  EXTRACT_DIR="$TMP_DIR/unpacked"
  mkdir -p "$EXTRACT_DIR" || die "cannot create $EXTRACT_DIR"

  # Reject absolute paths and parent-directory traversal before extracting.
  tar -tzf "$ARCHIVE_PATH" > "$TMP_DIR/archive.list" || die "cannot list archive: $ARCHIVE_PATH"
  if grep -Eq '(^/|(^|/)\.\.(/|$))' "$TMP_DIR/archive.list"; then
    die "archive contains an unsafe path"
  fi

  tar -xzf "$ARCHIVE_PATH" -C "$EXTRACT_DIR" || die "cannot extract archive: $ARCHIVE_PATH"
  BINARY_PATH="$EXTRACT_DIR/$APP_NAME"
  [ -f "$BINARY_PATH" ] || die "archive does not contain the $APP_NAME binary"
  [ ! -L "$BINARY_PATH" ] || die "archive binary is a symbolic link"
}

create_desktop_entry() {
  cde_bin=$1
  cde_data_home="${XDG_DATA_HOME:-$HOME/.local/share}"
  cde_apps_dir="$cde_data_home/applications"
  DESKTOP_FILE="$cde_apps_dir/$APP_NAME.desktop"

  mkdir -p "$cde_apps_dir" || die "cannot create $cde_apps_dir"

  {
    printf '[Desktop Entry]\n'
    printf 'Type=Application\n'
    printf 'Name=%s\n' "$APP_TITLE"
    printf 'Comment=Minimal image browser\n'
    printf 'Exec="%s"\n' "$cde_bin"
    printf 'Icon=image-x-generic\n'
    printf 'Terminal=false\n'
    printf 'Categories=Graphics;Viewer;\n'
    printf 'StartupNotify=true\n'
  } > "$DESKTOP_FILE"

  chmod 0644 "$DESKTOP_FILE"
  log "Created desktop entry: $DESKTOP_FILE"

  if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$cde_apps_dir" >/dev/null 2>&1 || true
  fi
}

write_info_plist() {
  wip_path=$1
  cat > "$wip_path" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleDisplayName</key>
  <string>$APP_TITLE</string>
  <key>CFBundleExecutable</key>
  <string>$APP_NAME</string>
  <key>CFBundleIdentifier</key>
  <string>com.github.counters.image77</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>$APP_TITLE</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>$VERSION</string>
  <key>CFBundleVersion</key>
  <string>$VERSION</string>
  <key>LSApplicationCategoryType</key>
  <string>public.app-category.graphics-design</string>
  <key>LSMinimumSystemVersion</key>
  <string>11.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
</dict>
</plist>
EOF
  chmod 0644 "$wip_path"
}

install_linux() {
  select_linux_platform
  load_platform_details "$PLATFORM_KEY"
  fetch_archive
  extract_archive

  install_dir=$LINUX_INSTALL_DIR
  installed_bin="$install_dir/$APP_NAME"

  mkdir -p "$install_dir" || die "cannot create $install_dir"

  # Install atomically so a running copy does not block the update.
  cp "$BINARY_PATH" "$install_dir/.$APP_NAME.new" || die "cannot copy binary to $install_dir"
  chmod 0755 "$install_dir/.$APP_NAME.new"
  mv -f "$install_dir/.$APP_NAME.new" "$installed_bin" || die "cannot install $installed_bin"
  log "Installed binary: $installed_bin"

  create_desktop_entry "$installed_bin"

  case ":$PATH:" in
    *":$install_dir:"*) ;;
    *) warn "$install_dir is not in PATH; launch $APP_TITLE from the application menu" ;;
  esac

  log "$APP_TITLE $VERSION installed"
  log "Uninstall: rm -f \"$installed_bin\" \"$DESKTOP_FILE\""
}

install_macos() {
  select_macos_platform
  load_platform_details "$PLATFORM_KEY"
  fetch_archive
  extract_archive

  mac_apps_dir="$HOME/Applications"
  mac_app_dir="$mac_apps_dir/$APP_TITLE.app"
  mac_stage="$mac_apps_dir/.$APP_TITLE.app.new.$$"

  mkdir -p "$mac_apps_dir" || die "cannot create $mac_apps_dir"
  rm -rf "$mac_stage"
  mkdir -p "$mac_stage/Contents/MacOS" || die "cannot create app bundle"
  cp "$BINARY_PATH" "$mac_stage/Contents/MacOS/$APP_NAME" || die "cannot copy binary into app bundle"
  chmod 0755 "$mac_stage/Contents/MacOS/$APP_NAME"
  write_info_plist "$mac_stage/Contents/Info.plist"

  # Replace the previous bundle only after the new one is ready.
  rm -rf "$mac_app_dir" || die "cannot replace $mac_app_dir"
  mv "$mac_stage" "$mac_app_dir" || die "cannot install $mac_app_dir"

  # Ad-hoc signing keeps Launch Services happy with the locally built bundle.
  if command -v codesign >/dev/null 2>&1; then
    codesign --force --sign - "$mac_app_dir" >/dev/null 2>&1 \
      || warn "ad-hoc code signing failed; the app should still open"
  fi

  log "Installed app: $mac_app_dir"
  log "$APP_TITLE $VERSION installed"
  log "Open with: open \"$mac_app_dir\""
  log "Uninstall: rm -rf \"$mac_app_dir\""
}

main() {
  [ -n "${HOME:-}" ] || die "HOME is not set"
  LINUX_INSTALL_DIR="${IMAGE77_INSTALL_DIR:-$HOME/.local/bin}"

  require_command curl
  require_command tar
  require_command awk
  require_command sed
  require_command grep

  detect_platform

  tmp_root=${TMPDIR:-/tmp}
  tmp_root=${tmp_root%/}
  [ -n "$tmp_root" ] || tmp_root="/"
  TMP_DIR=$(mktemp -d "$tmp_root/image77.XXXXXX") || die "cannot create temporary directory"

  download_manifest
  log "$APP_TITLE $VERSION"

  case "$OS" in
    linux) install_linux ;;
    macos) install_macos ;;
  esac
}

main "$@"
