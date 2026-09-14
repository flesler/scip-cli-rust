#!/usr/bin/env bash
# Bump version (optional), test, tag, push, GitHub release, crates.io publish,
# then smoke-test cargo install, verify version, uninstall, restore local mapping.
set -euo pipefail

if [ ! -t 1 ]; then
    echo "Error: publish.sh must be run unfiltered (stdout is piped)" >&2
    echo "Run directly without | tail, | head, etc." >&2
    exit 1
fi

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT}"

BUMP="${1:-}"
VERSION_FILE="Cargo.toml"
CRATE_NAME="scip-cli"
SMOKE_ATTEMPTS="${SCIP_CLI_PUBLISH_SMOKE_ATTEMPTS:-12}"
SMOKE_SLEEP_SEC="${SCIP_CLI_PUBLISH_SMOKE_SLEEP_SEC:-15}"
GH_SCRIPTS="${GH_SCRIPTS:-${HOME}/.claude/skills/gh/scripts}"
SYNC_RELEASE="${GH_SCRIPTS}/sync-github-release.sh"

usage() {
	cat <<'EOF'
Usage: scripts/publish.sh [patch|minor|major]

  patch|minor|major  Bump Cargo.toml version, commit, then publish
  (no argument)      Publish the current version without bumping

Runs scripts/test.sh and scripts/build.sh, creates git tag vX.Y.Z, pushes,
creates a GitHub release, publishes to crates.io, then:
  cargo install scip-cli --version X.Y.Z
  scip-cli --version  (must report scip-cli X.Y.Z)
  cargo uninstall scip-cli
  cargo install --path .   (only if that mapping existed before publish)

Requires crates.io auth: ~/.cargo/credentials.toml (cargo login), or
CARGO_REGISTRY_TOKEN / CRATES_IO_TOKEN in the environment or .env.
EOF
	exit 1
}

case "${BUMP}" in
"" | patch | minor | major) ;;
-h | --help) usage ;;
*)
	echo "Error: unknown bump level '${BUMP}' (expected patch, minor, or major)" >&2
	usage
	;;
esac

read_version() {
	grep -E '^version = ' "${VERSION_FILE}" | head -1 | sed -E 's/.*"([^"]+)".*/\1/'
}

bump_version() {
	local level="$1"
	local current major minor patch new
	current="$(read_version)"
	IFS=. read -r major minor patch <<<"${current}"
	case "${level}" in
	patch) patch=$((patch + 1)) ;;
	minor)
		minor=$((minor + 1))
		patch=0
		;;
	major)
		major=$((major + 1))
		minor=0
		patch=0
		;;
	*)
		echo "Error: invalid bump level: ${level}" >&2
		exit 1
		;;
	esac
	new="${major}.${minor}.${patch}"
	sed -i "s/^version = \".*\"/version = \"${new}\"/" "${VERSION_FILE}"
	cargo check --quiet
	printf '%s' "${new}"
}

has_local_mapping() {
	cargo install --list 2>/dev/null | grep -F "${CRATE_NAME} " | grep -qF "(${ROOT})"
}

ensure_crates_io_auth() {
	if [[ -f "${ROOT}/.env" ]]; then
		set -a
		# shellcheck disable=SC1091
		source "${ROOT}/.env"
		set +a
	fi
	if [[ -z "${CARGO_REGISTRY_TOKEN:-}" && -n "${CRATES_IO_TOKEN:-}" ]]; then
		export CARGO_REGISTRY_TOKEN="${CRATES_IO_TOKEN}"
	fi
	if [[ -n "${CARGO_REGISTRY_TOKEN:-}" ]]; then
		return 0
	fi

	local creds="${CARGO_HOME:-${HOME}/.cargo}/credentials.toml"
	if [[ -f "${creds}" ]] && grep -qE '^\s*token\s*=' "${creds}"; then
		# cargo publish reads credentials.toml natively; no export needed
		return 0
	fi

	echo "Error: crates.io auth not found. Run: cargo login" >&2
	echo "  or set CARGO_REGISTRY_TOKEN / CRATES_IO_TOKEN in the environment or ${ROOT}/.env" >&2
	exit 1
}

"${ROOT}/scripts/test.sh"

if [[ -n "${BUMP}" ]]; then
	if [[ -n "$(git status --porcelain --untracked-files=no)" ]]; then
		echo "Error: working tree has uncommitted changes; commit or stash before bumping" >&2
		git status --short
		exit 1
	fi

	echo "Bumping ${BUMP} version..."
	NEW_VERSION="$(bump_version "${BUMP}")"
	echo "New version: ${NEW_VERSION}"

	git add "${VERSION_FILE}" Cargo.lock
	git commit -m "v${NEW_VERSION}"
fi

"${ROOT}/scripts/build.sh"

VERSION="$(read_version)"
echo "Publishing version ${VERSION}..."

LOCAL_OUT="$(cargo run --quiet -- --version)"
if [[ "${LOCAL_OUT}" != "${CRATE_NAME} ${VERSION}" ]]; then
	echo "Error: local binary version mismatch: ${LOCAL_OUT}" >&2
	exit 1
fi

if git rev-parse "v${VERSION}" >/dev/null 2>&1; then
	echo "Error: tag v${VERSION} already exists" >&2
	exit 1
fi

HAD_LOCAL_MAPPING=0
if has_local_mapping; then
	HAD_LOCAL_MAPPING=1
	echo "Detected local mapping: cargo install --path ${ROOT}"
fi

echo "Creating git tag v${VERSION}..."
git tag -a "v${VERSION}" -m "v${VERSION}"
git push origin HEAD "v${VERSION}"

REPO="$(gh repo view --json nameWithOwner -q .nameWithOwner 2>/dev/null || true)"
if [[ -z "${REPO}" ]]; then
	REPO="flesler/scip-cli-rust"
fi

"${SYNC_RELEASE}" "${REPO}" "${VERSION}" --install "$(cat <<EOF
\`\`\`bash
cargo install ${CRATE_NAME} --version {{VERSION}}
\`\`\`
EOF
)" --execute

ensure_crates_io_auth

echo "Uploading to crates.io..."
cargo publish

echo "Smoke testing crates.io install ${CRATE_NAME}==${VERSION}..."
installed=0
for ((i = 1; i <= SMOKE_ATTEMPTS; i++)); do
	if cargo install "${CRATE_NAME}" --version "${VERSION}" --force; then
		installed=1
		break
	fi
	if [[ "${i}" -eq "${SMOKE_ATTEMPTS}" ]]; then
		echo "Error: cargo install failed after ${SMOKE_ATTEMPTS} attempts (crates.io index may be slow)" >&2
		exit 1
	fi
	echo "Waiting for crates.io index (attempt ${i}/${SMOKE_ATTEMPTS})..."
	sleep "${SMOKE_SLEEP_SEC}"
done

if [[ "${installed}" -ne 1 ]]; then
	echo "Error: cargo install smoke test failed" >&2
	exit 1
fi

INSTALLED_OUT="$(scip-cli --version)"
if [[ "${INSTALLED_OUT}" != "${CRATE_NAME} ${VERSION}" ]]; then
	echo "Error: unexpected installed version: ${INSTALLED_OUT}" >&2
	exit 1
fi
echo "Smoke test OK: ${INSTALLED_OUT}"

echo "Removing crates.io install..."
cargo uninstall "${CRATE_NAME}"

if [[ "${HAD_LOCAL_MAPPING}" -eq 1 ]]; then
	echo "Restoring local mapping (cargo install --path .)..."
	cargo install --path . --force
	RESTORED_OUT="$(scip-cli --version)"
	if [[ "${RESTORED_OUT}" != "${CRATE_NAME} ${VERSION}" ]]; then
		echo "Error: restored local version mismatch: ${RESTORED_OUT}" >&2
		exit 1
	fi
	echo "Local mapping restored: ${RESTORED_OUT}"
else
	echo "No local cargo install --path mapping to restore"
fi

echo "Published v${VERSION} successfully!"
echo "View at: https://crates.io/crates/${CRATE_NAME}/${VERSION}"
echo "Release: https://github.com/${REPO}/releases/tag/v${VERSION}"
