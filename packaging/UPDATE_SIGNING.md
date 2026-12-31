# Update signatures

> **Status:** Chirpy has its own key since 2026-12-23. `release.yml` signs
> `checksums.txt` with `packaging/sign-checksums.sh` from the
> `release-signing` environment's `CHIRPY_UPDATE_SIGNING_KEY`, and checks the
> signature against `assets/update-public-key.hex` before it publishes.
> 0.1.0-beta.9 is the first release built with that key and the first one
> signed. Copies up to 0.1.0-beta.8 carry ZapFast's key, verify no Chirpy
> release, and are replaced by hand once; from beta.9 on a copy updates
> itself. The first install from inside the app, beta.9 to beta.10, went
> through on macOS on 2026-12-31; Windows and Linux have not been tried.

## Making Chirpy's key

The maintainer did this once (and does it again for a rotation), on a
machine they trust, never in CI and never through an agent: the private key
must not pass through anything that logs. Only the public halves, the two
`.hex` files, are handed over to be committed.

```sh
openssl genpkey -algorithm ed25519 -out chirpy-update-key.pem
openssl pkey -in chirpy-update-key.pem -pubout -outform DER \
  | tail -c 32 | od -An -tx1 | tr -d ' \n' > assets/update-public-key.hex
```

Then put the PEM's text in the `release-signing` environment as
`CHIRPY_UPDATE_SIGNING_KEY` (restricted to `v*` tags, with required
reviewers), back it up outside GitHub, and commit only the `.hex`. Make the
next key the same way into `assets/update-public-key-next.hex`, keeping its
private half offline. The first release built with the new `.hex` is the
first one copies can update to; earlier ones carry ZapFast's key and must be
replaced by hand.

Chirpy verifies `checksums.txt.sig`, a raw 64-byte Ed25519 signature over the
exact bytes of `checksums.txt`, before parsing checksums or downloading a package.
The trusted 32-byte public key is embedded from `assets/update-public-key.hex`
as the `publisher_key` of Chirpy's configuration for
[fastframe-update](https://github.com/crmne/fastframe/tree/main/crates/fastframe-update),
which performs the verification.
Missing, truncated, or invalid signatures fail closed. There is no unsigned
fallback, runtime key override, or key fetched from the release being verified.
Exact filenames bind each signed checksum to its version and platform.

The `release-signing` GitHub environment holds `CHIRPY_UPDATE_SIGNING_KEY`
(an Ed25519 PKCS#8 PEM private key). It is restricted to `v*` tags and requires
maintainer approval. Only the final signing/publishing job uses it, never PR
builds or compilation. Approve the candidate's exact commit and build results
before allowing that job to run. Do not bypass the approval gate.

`packaging/sign-checksums.sh` signs with OpenSSL (pure Ed25519, the form
ring verifies) and then verifies its output against the embedded public key,
so a secret that does not match the key in the app stops the release. The
key reaches OpenSSL through a pipe; no private-key file is written. Never
enable shell tracing in that step or print the secret.

The publish job also records GitHub artifact attestations. These identify the
repository, workflow and commit that built each file; they do not replace the
updater's publisher-signature check or prove the source is safe. Consumers can
run `gh attestation verify FILE -R cacacuil/chirpy`. See
[GitHub's attestation documentation](https://docs.github.com/en/actions/how-tos/secure-your-work/use-artifact-attestations/use-artifact-attestations).

## Key custody and rotation

Keep a protected backup of the private key outside the checkout, and back it up
in a password manager or encrypted storage. GitHub does not permit retrieving
an uploaded secret. Never commit a private key, including a retired one.

The current format trusts one key. Before planned rotation, implement and test
a backward-compatible multi-key/signature transition. Ship an old-key-authorized
bridge version that also trusts the new key, and retain old-key signatures while
older clients migrate. Do not simply replace the secret: already-installed
clients only trust the key embedded in their binary.

If the key is lost or compromised, stop publishing automatic updates, revoke
the environment secret, investigate the affected builds, and publish an
independently verified manual installer with a new key. Old clients cannot
safely discover a replacement trust root from unsigned release metadata.

The initial signature-enforcing version must itself be obtained through a
trusted installation. Older clients that only checked hashes do not gain
signature protection until upgraded. This is separate from Apple notarization
and Windows Authenticode. CI-held signing also remains dependent on GitHub and
the protected workflow, unlike a genuinely offline signing authority.
