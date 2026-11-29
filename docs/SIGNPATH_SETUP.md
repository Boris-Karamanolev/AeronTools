# Setting up Windows code signing (SignPath Foundation)

The repository is ready: the MIT `LICENSE`, the [code signing policy](../CODE_SIGNING_POLICY.md), the artifact
configuration in [`.signpath/`](../.signpath/artifact-configuration.xml), and a release step that signs the
Windows `.exe` once the token below exists. Until then, releases are published unsigned as before.

## One-time setup

1. **Turn on two-factor authentication** on GitHub. SignPath requires it for everyone with access.
2. **Apply** at <https://signpath.org/apply>. Give it the repository and point it to `CODE_SIGNING_POLICY.md`.
   Approval is a manual review by SignPath Foundation.
3. **After approval**, in SignPath:
   1. Add the predefined trusted build system **GitHub.com** to the organization and link it to the project.
   2. Install the **SignPath GitHub App** (<https://github.com/apps/signpath>) on this repository.
   3. On the project, create an artifact configuration from `.signpath/artifact-configuration.xml` and make it the
      default.
   4. Create an **API token** for a user that can submit signing requests to the release signing policy.
   5. Note the **organization ID**, the **project slug** and the **signing policy slug**.
4. In GitHub, **Settings → Secrets and variables → Actions**:
   - Secret `SIGNPATH_API_TOKEN`: the API token.
   - Variable `SIGNPATH_ORGANIZATION_ID`: the organization ID.
   - Variable `SIGNPATH_PROJECT_SLUG`: the project slug.
   - Variable `SIGNPATH_SIGNING_POLICY_SLUG`: the signing policy slug.

## Every release

Push the version tag as usual. The Windows job uploads the `.exe` to SignPath and waits up to an hour.
**Approve the signing request in SignPath** within that hour; the release then gets the signed `.exe`.

## If something fails

- **Version check rejected:** compare the `.exe`'s Product Version (Properties → Details) with the tag without its
  `v` (e.g. `1.1.14`), and adjust `product-version` in the artifact configuration to match.
- **Request times out:** it wasn't approved within an hour. Re-run the Windows job from the Actions page.

Windows shows the publisher as "SignPath Foundation", not as you. SmartScreen can still warn on the first signed
releases until they build up download reputation.
