#!/usr/bin/env bash
# Trurlic installer — downloads and installs the trurlic binary.
#
# Usage (recommended — verify before running): the release's copy and its
# minisign signature, checked against the release key, the repository's
# keys/release.minisign.pub.
#
#   curl -fsSLO https://github.com/trurlic-labs/trurlic/releases/latest/download/install.sh
#   curl -fsSLO https://github.com/trurlic-labs/trurlic/releases/latest/download/install.sh.minisig
#   minisign -V -m install.sh -P RWRIH8Kh8EblJnNzGzseyluNI3vqSrLnDhkS0rR7+PWvKLAOSpwI9J1R
#   bash install.sh
#
# Usage (convenience one-liner — not recommended for production):
#
#   curl -fsSL https://raw.githubusercontent.com/trurlic-labs/trurlic/master/install.sh | bash
#
# Options (via environment):
#   TRURLIC_VERSION          Pin to a specific version (default: latest)
#   TRURLIC_INSTALL          Install directory (default: /usr/local/bin or ~/.local/bin)
#   TRURLIC_TARGET           Override target triple (e.g. aarch64-unknown-linux-gnu)
#   TRURLIC_SKIP_SIGNATURE_CHECK  Set to 1 to skip minisign signature verification (NOT recommended)
#
# This script:
#   1. Detects OS and architecture (or uses TRURLIC_TARGET).
#   2. Downloads the release archive from GitHub Releases.
#   3. Verifies the SHA-256 checksum.
#   4. Verifies the minisign signature (requires minisign unless TRURLIC_SKIP_SIGNATURE_CHECK=1).
#   5. Verifies build provenance (if gh CLI is available and logged in).
#   6. Extracts the binary to the install directory.
#   7. Verifies the installed binary runs.
#
# Releases are built for x86_64 and aarch64 Linux alone; any other target is
# refused.
#
# Requirements: curl, sha256sum, tar and minisign; jq unless TRURLIC_VERSION
# names the version, and then wget does where curl is missing.
set -euo pipefail

# ---------------------------------------------------------------------------
# Formatting
# ---------------------------------------------------------------------------

RED='\033[0;31m'
GREEN='\033[0;32m'
BOLD='\033[1m'
DIM='\033[2m'
RESET='\033[0m'

info()  { printf "${BOLD}%s${RESET}\n" "$*"; }
ok()    { printf "  ${GREEN}✓${RESET} %s\n" "$*"; }
warn()  { printf "  ${DIM}! %s${RESET}\n" "$*"; }
fail()  { printf "  ${RED}✗ %s${RESET}\n" "$*" >&2; exit 1; }

# ---------------------------------------------------------------------------
# OS / arch detection
# ---------------------------------------------------------------------------

detect_target() {
    local target="${TRURLIC_TARGET:-}"

    if [ -z "$target" ]; then
        local os arch
        os="$(uname -s)"
        arch="$(uname -m)"
        case "$arch" in
            amd64) arch="x86_64"  ;;
            arm64) arch="aarch64" ;;
        esac
        case "$os" in
            Linux) target="${arch}-unknown-linux-gnu" ;;
            *)     target="${arch}-${os}" ;;
        esac
    fi

    case "$target" in
        x86_64-unknown-linux-gnu|aarch64-unknown-linux-gnu)
            echo "$target" ;;
        *)
            fail "No release for ${target}: releases are built for x86_64-unknown-linux-gnu and aarch64-unknown-linux-gnu alone.
  Build from source instead: cargo install --locked --git https://github.com/trurlic-labs/trurlic" ;;
    esac
}

# ---------------------------------------------------------------------------
# Version resolution
# ---------------------------------------------------------------------------

resolve_version() {
    local version="${TRURLIC_VERSION:-latest}"

    if [ "$version" = "latest" ]; then
        command -v jq >/dev/null 2>&1 \
            || fail "jq is required to resolve the latest version. Install jq or set TRURLIC_VERSION explicitly."

        version=$(curl -fsSL "https://api.github.com/repos/trurlic-labs/trurlic/releases/latest" \
            | jq -r '.tag_name // empty' \
            | sed 's/^v//')

        if [ -z "$version" ]; then
            fail "Could not determine latest version. Set TRURLIC_VERSION explicitly."
        fi
    fi

    # Strip leading 'v' if present.
    version="${version#v}"
    echo "$version"
}

# ---------------------------------------------------------------------------
# Download helpers
# ---------------------------------------------------------------------------

download() {
    local url="$1" dest="$2"

    if command -v curl >/dev/null 2>&1; then
        curl -fsSL -o "$dest" "$url"
    elif command -v wget >/dev/null 2>&1; then
        wget -qO "$dest" "$url"
    else
        fail "Neither curl nor wget found. Install one and try again."
    fi
}

# ---------------------------------------------------------------------------
# Checksum verification
# ---------------------------------------------------------------------------

verify_checksum() {
    local file="$1" expected="$2"

    command -v sha256sum >/dev/null 2>&1 \
        || fail "sha256sum not found. Cannot verify download integrity."

    local actual
    actual="$(sha256sum "$file" | awk '{print $1}')"

    if [ "$actual" != "$expected" ]; then
        fail "Checksum mismatch!
  Expected: $expected
  Got:      $actual
  The download may be corrupted or tampered with."
    fi
}

# ---------------------------------------------------------------------------
# Build provenance verification
# ---------------------------------------------------------------------------

verify_attestation() {
    local file="$1"

    if ! command -v gh >/dev/null 2>&1; then
        warn "gh (GitHub CLI) not found — skipping build provenance verification."
        warn "Install gh to verify artifacts were built by the official CI pipeline."
        return 0
    fi

    # gh exits 4 where a command needs a login it does not have.
    info "  Verifying build provenance..."
    local status=0
    gh attestation verify "$file" --repo "trurlic-labs/trurlic" 2>&1 || status=$?
    case "$status" in
        0) ok "Build provenance verified" ;;
        4)
            warn "gh is not logged in — skipping build provenance verification."
            warn "Run gh auth login to verify artifacts were built by the official CI pipeline."
            ;;
        *) fail "Build provenance verification failed. The artifact may have been tampered with." ;;
    esac
}

# ---------------------------------------------------------------------------
# Minisign signature verification
# ---------------------------------------------------------------------------

# Embedded public key — must match keys/release.minisign.pub in the repo.
TRURLIC_MINISIGN_PUBKEY="RWRIH8Kh8EblJnNzGzseyluNI3vqSrLnDhkS0rR7+PWvKLAOSpwI9J1R"

verify_signature() {
    local file="$1" sig_url="$2"

    if [ "${TRURLIC_SKIP_SIGNATURE_CHECK:-0}" = "1" ]; then
        warn "TRURLIC_SKIP_SIGNATURE_CHECK is set — skipping signature verification."
        warn "This is NOT recommended. Signatures prove the artifact was signed by the Trurlic release key."
        return 0
    fi

    if ! command -v minisign >/dev/null 2>&1; then
        echo ""
        fail "minisign is not installed. Signature verification is required.

  Install minisign:
    Ubuntu: apt install minisign
    Arch:   pacman -S minisign
    Other:  https://jedisct1.github.io/minisign/

  Or (NOT recommended) bypass with:
    TRURLIC_SKIP_SIGNATURE_CHECK=1"
    fi

    local sig_file="${file}.minisig"
    info "  Downloading signature..."
    download "$sig_url" "$sig_file" \
        || fail "Signature download failed."

    info "  Verifying minisign signature..."
    if minisign -V -P "$TRURLIC_MINISIGN_PUBKEY" -m "$file" 2>&1; then
        ok "Minisign signature verified"
    else
        fail "Signature verification failed. The artifact may have been tampered with."
    fi
}

# ---------------------------------------------------------------------------
# Install directory
# ---------------------------------------------------------------------------

resolve_install_dir() {
    local dir="${TRURLIC_INSTALL:-}"

    if [ -n "$dir" ]; then
        echo "$dir"
        return
    fi

    # Prefer /usr/local/bin if writable (or if we can sudo).
    if [ -w "/usr/local/bin" ]; then
        echo "/usr/local/bin"
    elif [ "$(id -u)" = "0" ]; then
        echo "/usr/local/bin"
    else
        # Fallback to user-local directory.
        local user_bin="${HOME}/.local/bin"
        mkdir -p "$user_bin"
        echo "$user_bin"
    fi
}

# ---------------------------------------------------------------------------
# Main
# ---------------------------------------------------------------------------

main() {
    info ""
    info "  Trurlic Installer"
    info ""

    local target version install_dir
    target="$(detect_target)"
    version="$(resolve_version)"
    install_dir="$(resolve_install_dir)"

    local base_url="https://github.com/trurlic-labs/trurlic/releases/download/v${version}"
    local archive="trurlic-v${version}-${target}.tar.gz"
    local checksum_file="trurlic-v${version}-checksums.sha256"

    ok "OS/arch: ${target}"
    ok "Version: ${version}"
    ok "Install: ${install_dir}"
    echo ""

    # --- Download ---

    tmpdir="$(mktemp -d)"
    trap 'rm -rf "$tmpdir"' EXIT

    info "  Downloading ${archive}..."
    download "${base_url}/${archive}" "${tmpdir}/${archive}" \
        || fail "Download failed. Check https://github.com/trurlic-labs/trurlic/releases"

    info "  Downloading checksums..."
    download "${base_url}/${checksum_file}" "${tmpdir}/${checksum_file}" \
        || fail "Checksum file download failed."

    # --- Verify ---

    local expected_checksum
    expected_checksum="$(grep "${archive}" "${tmpdir}/${checksum_file}" | awk '{print $1}')"

    if [ -z "$expected_checksum" ]; then
        fail "Archive not found in checksum file. Release may be incomplete."
    fi

    verify_checksum "${tmpdir}/${archive}" "$expected_checksum"
    ok "Checksum verified (SHA-256)"

    verify_signature "${tmpdir}/${archive}" "${base_url}/${archive}.minisig"

    verify_attestation "${tmpdir}/${archive}"

    # --- Extract ---

    tar xzf "${tmpdir}/${archive}" -C "${tmpdir}"

    local extracted_dir="${tmpdir}/trurlic-v${version}-${target}"
    if [ ! -d "$extracted_dir" ]; then
        fail "Expected directory ${extracted_dir} not found in archive. Release may be malformed."
    fi

    install -m 0755 "${extracted_dir}/trurlic" "${install_dir}/trurlic"

    ok "Installed to ${install_dir}/trurlic"

    # --- Post-install verification ---

    local installed_version
    installed_version="$("${install_dir}/trurlic" --version)" \
        || fail "${install_dir}/trurlic --version failed: a release binary needs glibc 2.35 or newer.
  Build from source instead: cargo install --locked --git https://github.com/trurlic-labs/trurlic"
    ok "${installed_version}"

    if ! command -v trurlic >/dev/null 2>&1; then
        echo ""
        printf "  ${DIM}Add to your PATH:${RESET}\n"
        echo "    export PATH=\"${install_dir}:\$PATH\""
        echo ""
    fi

    # --- Done ---

    echo ""
    info "  Next steps, in your project's root:"
    echo ""
    echo "    trurlic init --placement tracked          # or shared"
    echo "    git add .trurlic                          # tracked: check fails until git tracks the graph"
    echo "    trurlic install claude-code               # Claude Code: the MCP server and the skills"
    echo "    trurlic install claude-code --project     # the protocol in the project's CLAUDE.md"
    echo ""
    echo "    For another MCP client, register \`trurlic serve\` and run \`trurlic install --project\`."
    echo ""
}

main "$@"
