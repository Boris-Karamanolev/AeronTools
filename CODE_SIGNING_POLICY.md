# Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

The Windows release, `Aeron-Tools-Windows.exe`, is signed from the first release after SignPath Foundation approves the project. It is built from this repository's source by the [Build & Release workflow](.github/workflows/cross-platform.yml) on GitHub-hosted runners, from a version tag (`v*`). Only that build is submitted for signing, and each release is approved by hand before it is signed.

## Team roles

- **Committers and reviewers:** [Boris-Karamanolev](https://github.com/Boris-Karamanolev). Changes from anyone else arrive as pull requests and are reviewed before they are merged.
- **Approvers:** [Boris-Karamanolev](https://github.com/Boris-Karamanolev), who approves every signing request.

Everyone in these roles uses multi-factor authentication for GitHub and SignPath.

## Privacy policy

This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.

Its local API listens on `127.0.0.1` only, so other machines can't reach it.

## Maintainers

Setting up and approving signing: [docs/SIGNPATH_SETUP.md](docs/SIGNPATH_SETUP.md).
