---
title: Release packaging
description: How Chirpy's releases are built and published.
nav_order: 20
---

Releases are built by `.github/workflows/release.yml` when a `v*` tag is
pushed, and published as a GitHub release. They cover Windows (x64 and arm64:
MSI installer and portable ZIP), macOS (universal DMG), and Linux (`.deb`,
`.rpm`, AppImage, Flatpak and a tarball). Every package carries the one
`chirpy` executable. Code signing and notarization wait for certificates. See
[PACKAGING.md](../../PACKAGING.md) for the maintainer steps.
