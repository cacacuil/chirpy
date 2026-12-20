#!/usr/bin/env bash
# Signs a release's checksums.txt for the updater and checks the signature
# against the public key the app embeds, so a release signed with the wrong
# key never goes out.
#
#   CHIRPY_UPDATE_SIGNING_KEY=<PKCS#8 PEM> packaging/sign-checksums.sh \
#       dist/checksums.txt assets/update-public-key.hex
#
# Writes checksums.txt.sig: the raw 64-byte Ed25519 signature over the
# file's exact bytes (packaging/UPDATE_SIGNING.md). The private key is read
# from the environment through a pipe and never written to disk; do not run
# this with shell tracing on.
set -euo pipefail

sums=$1 public=$2
: "${CHIRPY_UPDATE_SIGNING_KEY:?the signing key is not set}"

openssl pkeyutl -sign -rawin \
  -inkey <(printf '%s\n' "$CHIRPY_UPDATE_SIGNING_KEY") \
  -in "$sums" -out "$sums.sig"
test "$(wc -c < "$sums.sig")" -eq 64

# The embedded key is 32 bytes in hex; an Ed25519 SubjectPublicKeyInfo is a
# fixed 12-byte header and those bytes.
der=$(mktemp)
trap 'rm -f "$der"' EXIT
hex="302a300506032b6570032100$(tr -d ' \n' < "$public")"
test "${#hex}" -eq 88
printf '%b' "$(printf '%s' "$hex" | sed 's/../\\x&/g')" > "$der"
openssl pkeyutl -verify -pubin -keyform DER -inkey "$der" -rawin \
  -in "$sums" -sigfile "$sums.sig"
