#!/bin/sh
# Builds the installation package: console -> single release binary -> tar.gz with checksums.
#
#   packaging/build-package.sh                       # package for this machine
#   TARGET=x86_64-unknown-linux-gnu packaging/build-package.sh   # cross-compile (toolchain required)
#
# Release packages for customers are built on Linux. The output is target/package/.
set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"

die() { echo "error: $*" >&2; exit 1; }

sha256() {
    if command -v sha256sum >/dev/null 2>&1; then sha256sum "$@"; else shasum -a 256 "$@"; fi
}

VERSION=$(awk -F'"' '/^version *=/ { print $2; exit }' Cargo.toml)
[ -n "$VERSION" ] || die "cannot read the workspace version from Cargo.toml"

echo "==> Building the console"
npm --prefix console ci
npm --prefix console run typecheck
npm --prefix console test
npm --prefix console run build
npm --prefix console run check:csp

echo "==> Building the server (console is embedded at compile time)"
touch server/crates/api/build.rs   # force re-embedding of the console just built
if [ -n "${TARGET:-}" ]; then
    cargo build --release --locked -p synapse-lab-api --bin synapse-lab-console --target "$TARGET"
    BIN="target/$TARGET/release/synapse-lab-console"
    NAME="$TARGET"
else
    cargo build --release --locked -p synapse-lab-api --bin synapse-lab-console
    BIN="target/release/synapse-lab-console"
    NAME="$(uname -s | tr '[:upper:]' '[:lower:]')-$(uname -m)"
fi
[ -x "$BIN" ] || die "release binary missing: $BIN"
# The package must serve the console on its own; refuse a binary built without it.
grep -aq 'id="root"' "$BIN" || die "the console is not embedded in $BIN"

PKG="synapse-lab-console-$VERSION-$NAME"
OUT="target/package"
STAGE="$OUT/$PKG"
rm -rf "$STAGE" "$OUT/$PKG.tar.gz"
mkdir -p "$STAGE/bin"

cp "$BIN" "$STAGE/bin/synapse-lab-console"
cp packaging/install.sh "$STAGE/install.sh"
cp packaging/synapse-lab-console.service packaging/synapse-lab-console.env.example \
   packaging/nginx-synapse-lab-console.conf.example packaging/INSTALL.md "$STAGE/"
chmod 0755 "$STAGE/install.sh" "$STAGE/bin/synapse-lab-console"
echo "$VERSION" > "$STAGE/VERSION"

(cd "$STAGE" && sha256 bin/synapse-lab-console install.sh synapse-lab-console.service \
    synapse-lab-console.env.example nginx-synapse-lab-console.conf.example INSTALL.md VERSION > SHA256SUMS)

tar -C "$OUT" -czf "$OUT/$PKG.tar.gz" "$PKG"
(cd "$OUT" && sha256 "$PKG.tar.gz" > "$PKG.tar.gz.sha256")

echo "==> Done: $OUT/$PKG.tar.gz"
cat "$OUT/$PKG.tar.gz.sha256"
