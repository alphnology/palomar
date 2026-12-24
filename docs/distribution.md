# Release distribution

Stable `vX.Y.Z` tags run the **Release** workflow. After all six binary targets
have uploaded successfully, two independent jobs publish a container image and open
a Homebrew tap PR. Neither job runs for a manual Release build. A failed publishing
job leaves the binary release available; rerun the failed job after fixing its cause.

These channels become available when the workflows are merged, configured and run
for a release. Older releases are not automatically backfilled.

## Docker images

The **Publish container** workflow uses the two Linux musl archives from the same
release, verifies their SHA-256 checksums, and packages them with
`Dockerfile.release`. It smoke-tests both AMD64 and ARM64 images (using QEMU where
needed) before publishing the same multi-platform image to Docker Hub at
`alphnology/palomar` and GHCR at `ghcr.io/alphnology/palomar`. The release binary
contains the portal and simulator; the image runs as UID/GID 65532.

Both registries receive `X.Y.Z` tags without the Git release tag's `v` prefix.
The latest GitHub release also receives the mutable `latest` alias; rerunning an
older release does not move that alias backward. For a published version:

```sh
docker run --rm -p 127.0.0.1:4590:4590 alphnology/palomar:X.Y.Z
# Or use the latest published release:
docker run --rm -p 127.0.0.1:4590:4590 alphnology/palomar:latest
# Or pull the same release from GHCR:
docker run --rm -p 127.0.0.1:4590:4590 ghcr.io/alphnology/palomar:X.Y.Z
```

Create the public Docker Hub repository `alphnology/palomar` and set the **Palomar
GitHub repository's Actions secrets** `DOCKERHUB_USERNAME` and `DOCKERHUB_TOKEN`.
Use a Docker Hub account/token with push permission on that repository; the username
is the credential's account, which need not be the `alphnology` organization name.
Missing credentials fail explicitly before either registry login or push. Manual
validation runs require neither secret and never log in.

GHCR uses `GITHUB_TOKEN` with `packages: write`. Allow Actions to create packages in
the organization. After the first
push, check that the GHCR package has **public** visibility if anonymous pulls are
intended; public source repositories do not automatically make new packages public.
The OCI metadata links the package to this repository; BuildKit adds provenance
and SBOM attestations.

Registry pushes are not atomic across providers. If one push fails after the other
succeeds, rerun the failed job to complete both registries for that version.

The source-build `Dockerfile` and **Container** PR checks remain available for
development. They do not push images. See [Containers](containers.md) for probes,
network configuration and writable persistence mounts.

## Homebrew

The **Publish Homebrew formula** workflow downloads the four macOS/Linux release
archives, verifies every archive against its checksum, and generates `palomar.rb`.
The formula selects ARM64 or x86-64 for the host and installs the embedded-UI binary;
it does not compile Rust or require Node. It is installed and tested on the macOS
runner before a PR is opened in `alphnology/homebrew-tap`. The generated formula is
also retained as a workflow artifact if tap publishing fails.

Merge the tap PR to make the version available:

```sh
brew install alphnology/tap/palomar
palomar --version
palomar
```

Subsequent releases use `brew update && brew upgrade palomar`. The automation opens
one `feat/palomar-vX.Y.Z` PR per version and never merges it automatically. Review
version ordering before merging an older release's rerun. All four checksums are
verified, but automatic installation testing currently covers the macOS runner's
architecture; Linux and Intel macOS installation tests are not claimed.

### One-time tap setup

1. Initialize `alphnology/homebrew-tap` with a signed, signed-off commit on `main`
   (a README is sufficient). An empty repository cannot receive an update PR.
2. Create a personal access token for **`alphnology/homebrew-tap`** with
   **Contents: read/write** and **Pull requests: read/write**. For a fine-grained
   token, select the `alphnology` resource owner and this repository; complete any
   organization approval required for the token. Its account must have tap access.
3. In the **Palomar** repository, save the token as the Actions secret `GH_TOKEN`.
   This matches the token-based Homebrew flow in `floci-cli`; no GitHub App or
   App private key is needed. The normal `GITHUB_TOKEN` cannot write to the
   separate tap repository.
4. Merge the generated tap PR after validation. Automated tap commits include a
   sign-off; this PAT-based workflow does not add a cryptographic signature.

The tap was empty when this workflow was implemented. The token is supplied through
Actions secrets, never committed. Missing configuration fails the publishing
step explicitly after retaining and testing the formula.

## Validate without publishing

Run the generator contract tests and workflow lint locally:

```sh
python3 scripts/test-homebrew-formula.py
go run github.com/rhysd/actionlint/cmd/actionlint@v1.7.12
```

Both publishing workflows accept **manual** runs with an existing stable release
tag. Manual container runs build and smoke-test both architectures without logging
in or pushing. Manual Homebrew runs verify, install, test and retain the formula
without accessing the tap or its token. These are separate from the Release
workflow's manual build matrix, which does not upload release assets.

For a local formula preview, download a published release and render it under the
ignored temporary directory:

```sh
mkdir -p local/tmp/artifacts/homebrew
gh release download vX.Y.Z --repo alphnology/palomar \
  --pattern '*.tar.gz' --pattern '*.sha256' --dir local/tmp/artifacts/homebrew
python3 scripts/homebrew-formula.py --tag vX.Y.Z \
  --assets local/tmp/artifacts/homebrew --output local/tmp/artifacts/homebrew/palomar.rb
ruby -c local/tmp/artifacts/homebrew/palomar.rb
```
