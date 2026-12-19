#!/usr/bin/env bash
# Updates the translation template and catalogs with the vendored ff-i18n's
# script. Pass --check to change nothing and fail if the template is out of
# date. Requires GNU gettext tools with Rust support; normal Cargo builds do
# not.
set -euo pipefail
cd "$(dirname "$0")/../.."
exec vendor/ff-i18n/scripts/update-translations.sh --package Chirpy --domain chirpy \
    --bugs 'https://github.com/cacacuil/chirpy/issues/new?template=translation.yml' \
    --keyword translated:2 --fuzzy-matching "$@"
