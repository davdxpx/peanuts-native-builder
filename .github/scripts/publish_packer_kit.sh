#!/usr/bin/env bash
# Developed by @davdxpx
# One packer kit onto this repository's `packer` release, then its system's listing naming it (packer-kit.yml):
#
#   publish_packer_kit.sh <packers.json | packers-linux-x86_64.json> <kit .zip> <Peanuts Native version> <upstream commit>
#
# Needs gh signed in (GH_TOKEN) and GITHUB_REPOSITORY. packer_kit.py add refuses a kit of the other system's listing.
set -euo pipefail
LIST=$1
KIT=$2
VERSION=$3
COMMIT=$4
REPO=$GITHUB_REPOSITORY
if ! gh release view packer --repo "$REPO" > /dev/null 2>&1; then
  gh release create packer --repo "$REPO" --prerelease --title "Packer kits" \
    --notes "The packer kit of each Peanuts Native release, fetched by the builder (packers.json lists the Windows kits, packers-linux-x86_64.json the Linux kits). Not a builder release."
fi
gh release download packer --repo "$REPO" --pattern "$LIST" --output "$LIST" 2> /dev/null || true
python3 "$(dirname "$0")/packer_kit.py" add "$LIST" "$KIT" "$VERSION" "$COMMIT"
# the kit first: a listing never names a file that is not there
gh release upload packer --repo "$REPO" "$KIT"
gh release upload packer --repo "$REPO" "$LIST" --clobber
cat "$LIST"
