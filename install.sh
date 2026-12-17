#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
SKIP_DEPS=0
SKIP_BUILD=0

for argument in "$@"; do
    case "$argument" in
        --skip-deps)
            SKIP_DEPS=1
            ;;
        --skip-build)
            SKIP_BUILD=1
            ;;
        --help|-h)
            cat <<'USAGE'
Usage: ./install.sh [options]

Options:
  --skip-deps   Do not install missing system packages.
  --skip-build  Only install dependencies and create the launcher.
  --help        Show this help.
USAGE
            exit 0
            ;;
        *)
            printf 'Unknown option: %s\n' "$argument" >&2
            exit 2
            ;;
    esac
done

log() {
    printf '\033[1;32m==>\033[0m %s\n' "$*"
}

warn() {
    printf '\033[1;33m==>\033[0m %s\n' "$*" >&2
}

have() {
    command -v "$1" >/dev/null 2>&1
}

version_ge() {
    local current="$1"
    local required="$2"
    local current_major="${current%%.*}"
    local current_rest="${current#*.}"
    local current_minor="${current_rest%%.*}"
    local required_major="${required%%.*}"
    local required_rest="${required#*.}"
    local required_minor="${required_rest%%.*}"

    if [ "$current_major" -gt "$required_major" ]; then
        return 0
    fi

    if [ "$current_major" -lt "$required_major" ]; then
        return 1
    fi

    [ "$current_minor" -ge "$required_minor" ]
}

node_major() {
    if ! have node; then
        printf '0'
        return
    fi

    node -p 'process.versions.node.split(".")[0]' 2>/dev/null || printf '0'
}

rust_version() {
    if ! have rustc; then
        return 1
    fi

    rustc --version | awk '{print $2}' | cut -d- -f1
}

install_system_packages() {
    local packages=()
    local missing_node=0
    local missing_npm=0
    local missing_thunar=0
    local missing_zenity=0
    local missing_notify=0

    if ! have node || [ "$(node_major)" -lt 20 ]; then
        missing_node=1
    fi

    if ! have npm; then
        missing_npm=1
    fi

    if ! have thunar; then
        missing_thunar=1
    fi

    if ! have zenity && ! have kdialog && ! have yad; then
        missing_zenity=1
    fi

    if ! have notify-send; then
        missing_notify=1
    fi

    if [ "$SKIP_DEPS" -eq 1 ]; then
        if [ "$missing_node" -eq 1 ]; then
            warn "Node.js 20 or newer is required."
        fi

        if [ "$missing_npm" -eq 1 ]; then
            warn "npm is required."
        fi

        if [ "$missing_thunar" -eq 1 ]; then
            warn "Thunar is recommended for Xfce."
        fi

        if [ "$missing_zenity" -eq 1 ]; then
            warn "A graphical file chooser (zenity, kdialog or yad) is required for image sending."
        fi

        if [ "$missing_notify" -eq 1 ]; then
            warn "notify-send (libnotify) is recommended for desktop notifications."
        fi

        return
    fi

    if [ "$missing_node" -eq 1 ]; then
        packages+=("nodejs")
    fi

    if [ "$missing_npm" -eq 1 ]; then
        packages+=("npm")
    fi

    if [ "$missing_thunar" -eq 1 ]; then
        packages+=("thunar")
    fi

    if [ "$missing_zenity" -eq 1 ]; then
        packages+=("zenity")
    fi

    if [ "${#packages[@]}" -eq 0 ] && [ "$missing_notify" -eq 0 ]; then
        return
    fi

    local sudo_cmd=""

    if [ "$(id -u)" -ne 0 ]; then
        if have sudo; then
            sudo_cmd="sudo"
        else
            warn "Missing packages: ${packages[*]}"
            warn "Run the installer as root or install those packages manually."
            return
        fi
    fi

    if have pacman; then
        if [ "$missing_notify" -eq 1 ]; then
            packages+=("libnotify")
        fi

        log "Installing packages with pacman: ${packages[*]}"
        $sudo_cmd pacman -S --needed --noconfirm "${packages[@]}"
    elif have apt-get; then
        if [ "$missing_notify" -eq 1 ]; then
            packages+=("libnotify-bin")
        fi

        log "Installing packages with apt: ${packages[*]}"
        $sudo_cmd apt-get update
        $sudo_cmd apt-get install -y "${packages[@]}"
    elif have dnf; then
        if [ "$missing_notify" -eq 1 ]; then
            packages+=("libnotify")
        fi

        log "Installing packages with dnf: ${packages[*]}"
        $sudo_cmd dnf install -y "${packages[@]}"
    elif have zypper; then
        if [ "$missing_notify" -eq 1 ]; then
            packages+=("libnotify-tools")
        fi

        log "Installing packages with zypper: ${packages[*]}"
        $sudo_cmd zypper --non-interactive install "${packages[@]}"
    else
        warn "No supported package manager found."
        warn "Install these packages manually: ${packages[*]}"
    fi
}

ensure_rust() {
    local current=""

    if current="$(rust_version)"; then
        if version_ge "$current" "1.85"; then
            return
        fi

        warn "Rust $current is older than 1.85; installing the stable toolchain with rustup."
    fi

    if have rustup; then
        rustup update stable
        return
    fi

    if ! have curl; then
        warn "Rust 1.85+ is required. Install rustup from https://rustup.rs and run this script again."
        return
    fi

    log "Installing Rust with rustup..."
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable

    if [ -f "$HOME/.cargo/env" ]; then
        # shellcheck disable=SC1091
        source "$HOME/.cargo/env"
    fi
}

install_system_packages

if [ "$SKIP_DEPS" -eq 0 ]; then
    ensure_rust
fi

if [ "$(node_major)" -lt 20 ]; then
    warn "Node.js 20 or newer is required. Current version: $(node -v 2>/dev/null || printf 'not installed')"
fi

if [ "$SKIP_BUILD" -eq 0 ]; then
    if ! have cargo; then
        warn "cargo was not found; skipping the build."
        exit 1
    fi

    log "Installing bridge dependencies..."
    (
        cd "$ROOT_DIR/bridge"
        npm install --no-audit --no-fund
    )

    log "Building WspTerm..."
    (
        cd "$ROOT_DIR"
        cargo build --release
    )
fi

LAUNCHER_DIR="$HOME/.local/bin"
LAUNCHER="$LAUNCHER_DIR/wspterm"

mkdir -p "$LAUNCHER_DIR"

cat > "$LAUNCHER" <<EOF
#!/usr/bin/env bash
cd "$ROOT_DIR" || exit 1
exec "$ROOT_DIR/target/release/WspTerm" "\$@"
EOF

chmod +x "$LAUNCHER"

log "Installed launcher: $LAUNCHER"

case ":$PATH:" in
    *":$LAUNCHER_DIR:"*)
        ;;
    *)
        warn "$LAUNCHER_DIR is not in your PATH."
        warn "Add this to your shell configuration: export PATH=\"\$HOME/.local/bin:\$PATH\""
        ;;
esac

log "Done. Run 'wspterm' to start WspTerm."
