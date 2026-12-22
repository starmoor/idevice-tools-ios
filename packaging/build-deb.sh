#!/usr/bin/env bash
set -euo pipefail

# Build Debian packages for rootless (iphoneos-arm64) or roothide (iphoneos-arm64e).
# Usage:
#   ./packaging/build-deb.sh rootless
#   ./packaging/build-deb.sh roothide

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
TARGET="${1:-rootless}"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT_DIR/Cargo.toml" | head -n 1)"
PKG_ID="com.starmoor.idevice-tools"
RUST_TARGET="aarch64-apple-ios"

case "$TARGET" in
    rootless)
        DEB_ARCH="iphoneos-arm64"
        PREFIX="/var/jb"
        ;;
    roothide)
        DEB_ARCH="iphoneos-arm64e"
        PREFIX=""
        ;;
    *)
        echo "Usage: $0 <rootless|roothide>" >&2
        exit 2
        ;;
esac

echo "[*] Building idevice-tools & libidevicetools.a ($TARGET)..."
make -C "$ROOT_DIR" all

STAGE="$ROOT_DIR/dist/stage-$TARGET"
OUT_DEB="$ROOT_DIR/dist/${PKG_ID}_${VERSION}_${DEB_ARCH}.deb"
rm -rf "$STAGE"
mkdir -p \
    "$STAGE/DEBIAN" \
    "$STAGE${PREFIX}/usr/bin" \
    "$STAGE${PREFIX}/usr/include/idt" \
    "$STAGE${PREFIX}/usr/share/idevice-tools-ios/entitlements"

cp "$ROOT_DIR/target/$RUST_TARGET/release/idevice-tools" "$STAGE${PREFIX}/usr/bin/idevice-tools"
chmod 0755 "$STAGE${PREFIX}/usr/bin/idevice-tools"

cp "$ROOT_DIR/include/idt/idevice_tools.h" "$STAGE${PREFIX}/usr/include/idt/idevice_tools.h"
cp "$ROOT_DIR/include/idt/module.modulemap" "$STAGE${PREFIX}/usr/include/idt/module.modulemap"
cp "$ROOT_DIR/entitlements/idevice-tools.plist" \
   "$STAGE${PREFIX}/usr/share/idevice-tools-ios/entitlements/idevice-tools.plist"

if command -v ldid >/dev/null 2>&1; then
    echo "[*] Signing idevice-tools with ldid..."
    ldid -Cadhoc -S"$ROOT_DIR/entitlements/idevice-tools.plist" "$STAGE${PREFIX}/usr/bin/idevice-tools" 2>/dev/null \
        || ldid -S"$ROOT_DIR/entitlements/idevice-tools.plist" "$STAGE${PREFIX}/usr/bin/idevice-tools"
fi

cat > "$STAGE/DEBIAN/control" <<EOF
Package: ${PKG_ID}
Name: idevice-tools-ios
Version: ${VERSION}
Architecture: ${DEB_ARCH}
Maintainer: Starmoor
Section: Development
Depends: ldid, usbmuxd
Description: iOS/iPadOS device management library (C ABI) and CLI for jailbroken iOS
 Inspect, manage files (AFC/House Arrest), install apps, stream syslog, and
 control another iPhone or iPad over USB or Wi-Fi/Tailscale from a jailbroken iOS host.
 Ships both the idevice-tools CLI and libidevicetools.a + idt/idevice_tools.h.
EOF

cat > "$STAGE/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
PREFIX="__PREFIX__"
ENT="${PREFIX}/usr/share/idevice-tools-ios/entitlements/idevice-tools.plist"
LDID_BIN="${PREFIX}/usr/bin/ldid"
[ -x "$LDID_BIN" ] || LDID_BIN="$(command -v ldid 2>/dev/null || true)"
if [ -n "$LDID_BIN" ] && [ -x "$LDID_BIN" ]; then
    "$LDID_BIN" -Cadhoc -S"$ENT" "${PREFIX}/usr/bin/idevice-tools" || true
fi
exit 0
EOF
sed -i '' "s|__PREFIX__|${PREFIX}|g" "$STAGE/DEBIAN/postinst"
chmod 0755 "$STAGE/DEBIAN/postinst"

cat > "$STAGE/DEBIAN/postrm" <<'EOF'
#!/bin/sh
set -e
PREFIX="__PREFIX__"
case "$1" in
    purge)
        rm -rf /var/mobile/.config/idevice-tools /var/root/.config/idevice-tools
        if [ -n "$PREFIX" ]; then
            rm -rf "${PREFIX}/var/mobile/.config/idevice-tools" \
                   "${PREFIX}/var/root/.config/idevice-tools"
        fi
        rmdir "${PREFIX}/usr/share/idevice-tools-ios/entitlements" 2>/dev/null || true
        rmdir "${PREFIX}/usr/share/idevice-tools-ios" 2>/dev/null || true
        ;;
    remove|upgrade|failed-upgrade|abort-install|abort-upgrade|disappear)
        ;;
esac
exit 0
EOF
sed -i '' "s|__PREFIX__|${PREFIX}|g" "$STAGE/DEBIAN/postrm"
chmod 0755 "$STAGE/DEBIAN/postrm"

mkdir -p "$ROOT_DIR/dist"
if command -v dpkg-deb >/dev/null 2>&1; then
    dpkg-deb --root-owner-group -b -Zxz "$STAGE" "$OUT_DEB"
    echo "[+] Built $OUT_DEB"
else
    echo "[!] dpkg-deb not found; staged at $STAGE"
fi
