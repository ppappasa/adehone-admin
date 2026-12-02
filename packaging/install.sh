#!/bin/sh
# Installs or upgrades adehone-admin on a Linux host with systemd. Run as root from the
# unpacked package directory:  sudo ./install.sh
#
# New install: creates the service user and directories, writes the settings file, creates the
# master key and database (`init`), and installs the systemd unit WITHOUT starting it, because
# the first administrator must be created first (see INSTALL.md).
# Disaster recovery: `sudo ./install.sh --no-init` installs everything except a new key and
# database, so `restore` can bring back the old ones (see INSTALL.md).
# Upgrade: replaces the binary and unit, keeps settings, keys and data, and restarts the service.
set -eu

APP=adehone-admin
USER_NAME=adehone
PREFIX=/opt/$APP
CONF_DIR=/etc/$APP
KEY_DIR=$CONF_DIR/keys
DATA_DIR=/var/lib/$APP
ENV_FILE=$CONF_DIR/$APP.env
UNIT=/etc/systemd/system/$APP.service
CTL=/usr/local/bin/$APP-ctl

die() { echo "error: $*" >&2; exit 1; }

INIT=yes
for arg in "$@"; do
    case "$arg" in
        --no-init) INIT=no ;;
        *) die "unknown option: $arg (supported: --no-init)" ;;
    esac
done

[ "$(id -u)" -eq 0 ] || die "run as root (sudo ./install.sh)"
[ "$(uname -s)" = Linux ] || die "this installer supports Linux only"
command -v systemctl >/dev/null 2>&1 || die "systemd is required (see INSTALL.md for containers)"
command -v runuser >/dev/null 2>&1 || die "runuser (util-linux) is required"

HERE=$(cd "$(dirname "$0")" && pwd)
[ -x "$HERE/bin/$APP" ] || die "bin/$APP not found next to install.sh"

# Refuse a damaged or modified download.
if [ -f "$HERE/SHA256SUMS" ]; then
    (cd "$HERE" && sha256sum --check --quiet SHA256SUMS) || die "package checksum mismatch"
fi

UPGRADE=no
[ -f "$ENV_FILE" ] && UPGRADE=yes

if ! id "$USER_NAME" >/dev/null 2>&1; then
    useradd --system --home-dir "$DATA_DIR" --shell /usr/sbin/nologin "$USER_NAME"
fi

install -d -m 0755 "$PREFIX" "$PREFIX/bin"
install -d -m 0750 -o "$USER_NAME" -g "$USER_NAME" "$DATA_DIR" "$DATA_DIR/blobs"
install -d -m 0755 "$CONF_DIR"
# The key directory is owner-only; the key file is created by `init` with mode 0600.
install -d -m 0700 -o "$USER_NAME" -g "$USER_NAME" "$KEY_DIR"

if [ "$UPGRADE" = yes ]; then
    systemctl stop "$APP" 2>/dev/null || true
fi

install -m 0755 "$HERE/bin/$APP" "$PREFIX/bin/$APP.new"
mv -f "$PREFIX/bin/$APP.new" "$PREFIX/bin/$APP"
[ -f "$HERE/INSTALL.md" ] && install -m 0644 "$HERE/INSTALL.md" "$PREFIX/INSTALL.md"
install -m 0644 "$HERE/nginx-$APP.conf.example" "$PREFIX/nginx-$APP.conf.example"
install -m 0644 "$HERE/$APP.service" "$UNIT"

if [ ! -f "$ENV_FILE" ]; then
    install -m 0640 -o root -g "$USER_NAME" "$HERE/$APP.env.example" "$ENV_FILE"
fi

# Operator wrapper: runs subcommands as the service user with the installed settings.
cat > "$CTL.new" <<'EOF'
#!/bin/sh
# Usage: sudo adehone-admin-ctl <subcommand> [args]   (init, bootstrap-admin, backup, restore, ...)
set -eu
[ "$(id -u)" -eq 0 ] || { echo "run with sudo" >&2; exit 1; }
set -a
. /etc/adehone-admin/adehone-admin.env
set +a
exec runuser -u adehone -- /opt/adehone-admin/bin/adehone-admin "$@"
EOF
chmod 0755 "$CTL.new"
mv -f "$CTL.new" "$CTL"

systemctl daemon-reload

if [ "$UPGRADE" = yes ]; then
    systemctl enable --now "$APP"
    echo "Upgraded to $("$PREFIX/bin/$APP" version). Check: curl -fsS http://127.0.0.1:8080/readyz"
    exit 0
fi

if [ "$INIT" = no ]; then
    systemctl enable "$APP"
    cat <<EOF

adehone-admin is installed WITHOUT keys or a database (--no-init); it is not started.
Bring back the master key from its separate backup, then restore:
  sudo install -m 0600 -o $USER_NAME -g $USER_NAME /path/to/master.key $KEY_DIR/master.key
  sudo $APP-ctl restore /path/to/backup
  sudo systemctl start $APP
EOF
    exit 0
fi

"$CTL" init
systemctl enable "$APP"

cat <<EOF

adehone-admin is installed but NOT started.

Next steps:
  1. Back up the master key file NOW, to a place separate from the database and blobs:
       $KEY_DIR/master.key
     Without it, stored skills and artifacts cannot be recovered.
  2. Create the first system administrator (the password is read from stdin, not the command line):
       sudo $APP-ctl bootstrap-admin <loginId> "<name>" -
  3. Review $ENV_FILE, then start:
       sudo systemctl start $APP
       curl -fsS http://127.0.0.1:8080/readyz
  4. Put TLS in front of it: $PREFIX/nginx-$APP.conf.example
  5. Give the linked edition its settings from:  sudo $APP-ctl show-lease-public-key
EOF
