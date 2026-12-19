---
title: Release packaging
description: How Chirpy's releases are built and published.
nav_order: 20
---

Releases are built by `.github/workflows/release.yml` when a `v*` tag is
pushed, and published as a GitHub release. For now they cover Windows (x64
and arm64: MSI installer and portable ZIP) and macOS (universal DMG). Linux
packages, code signing and notarization come in Phase 9. See
[PACKAGING.md](../../PACKAGING.md) for the maintainer steps.
