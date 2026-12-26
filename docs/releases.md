# Releasing Store List Helper

## Set up signing once

1. Keep the zipsign private key at `.local/release/signing.key` and commit its matching 32-byte public key at `assets/release.pub`. Back up the private key securely and keep it out of Git.
2. In the repository, open **Settings → Environments** and create `release`. Under **Deployment branches and tags**, choose **Selected branches and tags** and add a **Branch** rule for `main`. Add a required reviewer for the environment where your GitHub plan supports it. [GitHub environment settings](https://docs.github.com/en/actions/how-tos/deploy/configure-and-manage-deployments/manage-environments)
3. With GitHub CLI signed into the repository owner's account, run this once
   from the project root in PowerShell. It passes the private key directly
   to the environment secret without printing it or putting it on the clipboard.

   ```powershell
   $keyPath = (Resolve-Path -LiteralPath '.local/release/signing.key').Path
   [Convert]::ToBase64String([IO.File]::ReadAllBytes($keyPath)) |
       gh secret set SLH_SIGNING_KEY_BASE64 --env release --repo sveken/Store-List-Helper
   ```

   Alternatively, save the Base64 encoding of the 64-byte signing key as
   `SLH_SIGNING_KEY_BASE64` under **Environment secrets** in `release`.
   Keep the same signing key for future releases. An installed copy only
   trusts its embedded public key.

The app reads public releases anonymously. Before changing visibility,
review the files and Git history for private orders, scans and credentials.
Publish only after checking the draft. Enable immutable releases if desired.

## Build and publish

1. Update the package version in `Cargo.toml` and update `Cargo.lock` to match. Have the full release commit on `main`, including the workflow and public key. The `v<version>` tag must be available for GitHub to create at publication.
2. Open **Actions → Build Release → Run workflow**, select `main` and run it. Approve the `release` job if the environment requires review.
3. After it succeeds, open the draft linked in the run summary. Check that the target commit and signed `StoreListHelper-<version>-windows-x64.zip` match the run. Edit the release notes and select **Publish release** when ready.

If GitHub leaves a partial draft after a failed upload or verification, inspect the draft and workflow log before retrying. A retry stops if the version already has a release or tag.

For a local signing test after running `scripts/package.ps1`, use zipsign
0.3.0 with the final ZIP filename. The signature covers that filename.

```powershell
$version = (cargo metadata --no-deps --locked --format-version 1 | ConvertFrom-Json).packages[0].version
$zip = "dist/StoreListHelper-$version-windows-x64.zip"
zipsign sign zip $zip .local/release/signing.key
zipsign verify zip $zip assets/release.pub
```
