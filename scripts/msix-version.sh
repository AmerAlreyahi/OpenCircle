#!/usr/bin/env bash
# The Store package's four-part version from the release's X.Y.Z: X.Y.Z.0. The Store refuses a
# first part of 0 and wants the fourth left 0, so a 0.x release is not a Store release.
set -eu
v="${1:?usage: msix-version.sh X.Y.Z}"
[[ "$v" =~ ^([1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]] || {
  echo "msix-version: '$v' is not X.Y.Z with a first part of 1 or more (the Store refuses 0.x)" >&2
  exit 1
}
echo "$v.0"
