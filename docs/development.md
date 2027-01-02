# Development

```sh
cargo run            # open the app
cargo run -p am-cli  # list the commands of `am`
cargo xtask verify   # run every check, and render the app to target/verify/
cargo xtask package  # make the packages for this system in target/package/
```

[AGENTS.md](../AGENTS.md) has the layout of the code and its rules.

## Packages

`cargo xtask package` builds the app and `am` for release and packs for the system it runs on:

| System | Packages |
| --- | --- |
| Linux (x86_64) | `.deb`, `.AppImage`, `.tar.gz` |
| macOS | `.dmg` |
| Windows | `.exe` installer, `.zip` |

Pass `--target x86_64-apple-darwin` on an Apple silicon Mac to package for Intel.

On Linux you need `ar`, `curl` and `tar`. The command installs a pinned `cargo-packager` into `target/package-tools/`, and downloads the AppImage tools there after checking their SHA-256. A package built on your machine needs a glibc at least as new as yours, so give people the ones from a release.

The names, icons and dependencies are in `Cargo.toml`, under `[package.metadata.packager]`. The icons in `packaging/icons/` come from `app-icon.svg`. The `.icns` keeps the wide margin macOS expects, and the other files are cropped closer to the body.

## Where `am` is

- `.deb`: on the `PATH`.
- `.AppImage`: link to it with the name `am`, as in `ln -s ~/Apps/agent-manager.AppImage ~/.local/bin/am`.
- `.tar.gz`: `usr/bin/am`.
- macOS: `/Applications/Agent Manager.app/Contents/MacOS/am`.
- Windows: next to `agent-manager.exe`.

## Cut a release

1. Set `version` under `[workspace.package]` in `Cargo.toml`, run `cargo xtask verify`, and commit it with the updated `Cargo.lock`.
2. Tag that commit with the version, `v0.2.0` for `0.2.0`, and push the tag.

`.github/workflows/release.yml` stops if the tag and the version differ. Otherwise it packages for every system, installs and starts what it can, and publishes a GitHub release with the packages and `SHA256SUMS`. A version such as `0.2.0-beta.1` becomes a prerelease.

To try it without publishing, run the Release workflow by hand from the Actions tab. The packages are attached to the run.

## Sign for macOS

Without these repository secrets the app is signed ad hoc, and macOS warns people who download it:

- `APPLE_CERTIFICATE`: the Developer ID Application certificate as a base64 `.p12`, and `APPLE_CERTIFICATE_PASSWORD`.
- `APPLE_SIGNING_IDENTITY`: its name, such as `Developer ID Application: Name (TEAMID)`.
- `APPLE_API_KEY`, `APPLE_API_ISSUER` and `APPLE_API_KEY_BASE64`: the App Store Connect key that notarizes the app, as its ID, its issuer and the base64 `.p8`.

## Sign for Windows

[SignPath](https://docs.signpath.io) signs the programs before they are packed, and then the installer. The uninstaller is not signed. Without any of these settings nothing is:

- `SIGNPATH_API_TOKEN`: a repository secret, the token of a SignPath user who may submit requests.
- `SIGNPATH_ORGANIZATION_ID`, `SIGNPATH_PROJECT_SLUG` and `SIGNPATH_SIGNING_POLICY_SLUG`: repository variables.

Make `packaging/signpath/artifact-configuration.xml` the default artifact configuration of the SignPath project. After the first signed release, remove the line that says Windows downloads are not signed yet from [code-signing.md](code-signing.md) and the README.

Only a pushed tag is signed, and it fails if some of the settings are missing. A run started by hand never asks for a signature. Each release makes two requests, one after the other, and an approver has two and a half hours to approve each in SignPath. The release notes say whether the Windows downloads are signed.
