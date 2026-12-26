# Releasing

1. Set the version in `Cargo.toml` and in `MARKETING_VERSION` in `ios/project.yml`, and run
   `cargo check` to update `Cargo.lock`.
2. Add a `## <version>` entry to `CHANGELOG.md`. It becomes the release notes.
3. Merge to `main` with a green Check run.
4. Tag that commit with `v<version>` and push the tag.

The Release workflow checks that the versions agree, runs the Rust checks, builds the signed APK
and the unsigned `.ipa`, and publishes both with `SHA256SUMS`, an SBOM and a build attestation. Then it
downloads the release and verifies every file. Run it by hand to rehearse a release without
publishing. The steps for the checksums and the verification are shared by the apps and live in
[proton-rs](https://github.com/narrrl/proton-rs/tree/main/.github/actions).

The Android version code is major × 1,000,000 + minor × 1,000 + patch.

`scripts/build-signed-android.py` builds the signed APK locally. The key lives outside the
repository; the workflow file names the secrets it needs.
