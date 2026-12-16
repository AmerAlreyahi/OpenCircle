#!/usr/bin/env bash
# Submits a PUBLISHED release's Store package to Partner Center (.github/workflows/store-submit.yml).
# Usage: store-submit.sh <tag>. Needs GH_REPO, MSSTORE_TENANT_ID, MSSTORE_CLIENT_ID,
# MSSTORE_CLIENT_SECRET and MSSTORE_SELLER_ID (the owner's Entra application, docs/RELEASING.md),
# and `gh`, `jq`, `msstore` on PATH.
# "Not set up yet" (no secrets, a 0.x tag, an expired artifact) ends in a notice and exit 0. Anything
# that could submit the WRONG package is refused with exit 1: the package is taken only from the
# release workflow's `push` run on the tag's own commit, and its sha256 file must match.
set -eu
tag="${1:?usage: store-submit.sh <tag>}"
store_id=9P2SD5QMXQ35

for v in MSSTORE_TENANT_ID MSSTORE_CLIENT_ID MSSTORE_CLIENT_SECRET MSSTORE_SELLER_ID; do
  if [ -z "${!v:-}" ]; then
    echo "::notice::Store submission skipped: the secret $v is not set (the owner adds it, docs/RELEASING.md)"
    exit 0
  fi
done
dir="$(dirname "$0")"
if ! "$dir/msix-version.sh" "${tag#v}" >/dev/null 2>&1; then
  echo "::notice::Store submission skipped: $tag is not a Store version (X.Y.Z with a first part of 1 or more)"
  exit 0
fi
refuse() { echo "::error::Store submission refused: $*"; exit 1; }

# the commit the tag points at (an annotated tag is dereferenced)
ref=$(gh api "repos/$GH_REPO/git/ref/tags/$tag") || refuse "no tag $tag"
type=$(jq -r .object.type <<<"$ref"); sha=$(jq -r .object.sha <<<"$ref")
for _ in 1 2 3; do
  [ "$type" = tag ] || break
  ref=$(gh api "repos/$GH_REPO/git/tags/$sha") || refuse "cannot read the annotated tag"
  type=$(jq -r .object.type <<<"$ref"); sha=$(jq -r .object.sha <<<"$ref")
done
[ "$type" = commit ] || refuse "$tag does not point at a commit"

# only a tag-push run of release.yml on exactly that commit (never a manual run or a branch of the same name)
runs=$(gh run list --workflow release.yml --commit "$sha" --event push --status success --limit 20 \
  --json databaseId,headSha,event | jq -r --arg sha "$sha" '.[]|select(.event=="push" and .headSha==$sha)|.databaseId')
[ -n "$runs" ] || refuse "no successful tag-push run of release.yml on $sha"

rm -rf store
digests=""
for run in $runs; do
  if ! gh run download "$run" --name store-msix --dir "store/$run"; then
    echo "::warning::Store submission skipped: run $run has no store-msix artifact (expired after 30 days? upload it by hand)"
    exit 0
  fi
  msix=$(ls "store/$run"/*.msix) || refuse "run $run: no .msix in the artifact"
  [ "$(wc -l <<<"$msix")" = 1 ] || refuse "run $run: more than one .msix"
  (cd "store/$run" && sha256sum -c "$(basename "$msix").sha256") || refuse "run $run: the package does not match its sha256 file"
  digests="$digests$(sha256sum "$msix" | cut -d' ' -f1)"$'\n'
done
[ "$(printf %s "$digests" | sort -u | wc -l)" = 1 ] || refuse "several runs on $sha made different packages"
msix=$(ls store/*/*.msix | head -1)

echo "submitting $msix"
msstore reconfigure --tenantId "$MSSTORE_TENANT_ID" --sellerId "$MSSTORE_SELLER_ID" \
  --clientId "$MSSTORE_CLIENT_ID" --clientSecret "$MSSTORE_CLIENT_SECRET"
# the Store publishes it by itself once certified (no --noCommit)
msstore publish "$msix" -id "$store_id"
