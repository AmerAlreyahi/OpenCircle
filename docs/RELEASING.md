# Releasing OpenCircle

Only the owner publishes. The workflow (`.github/workflows/release.yml`) builds
and signs everything and creates a **draft**; it never publishes.

## Stable release, step by step

0. **Clean-up pass (last step before the tag); the security review only in the last release before a new 0.x.0.** Remove
   every dead or old config key, code path, test, asset, script and tool that is no
   longer used and won't be (keep what a planned feature needs), and every outdated
   doc: public docs show only what ships; old internal docs, samples, rejected takes,
   old designs and spikes go to an archive outside the repo after the owner sees the list. Old config keys are
   still read without a warning and dropped on the next save (migration with a
   backup); the CLI and the update channel keep working. In the last release before
   a new 0.x.0 (e.g. the last 0.1.x before 0.2.0), then run the security review of the whole diff since the last
   reviewed release. Gate and CI green after both.
1. **Docs match the release.** README, `docs/privacy.md` and
   `docs/getting-started.md` describe what this version really does (features,
   shortcuts, network actions, install steps). Add the version to the `<releases>`
   list of `packaging/com.opencircle.app.metainfo.xml` (AppStream; in the AppImage,
   .deb and .rpm) and run `appstreamcli validate --no-net` on it.
   Replace the list in `src/shared/whats_new.rs` (`VERSION` and `CHANGES`: a page, new / better /
   fixed, one short line in every language): the app tells it after the update.
2. **CI is green on `main`**, including the installer job (`gh run list -b main`).
3. **Test machine pass.** Install the build on a clean Windows 10 test machine
   without WebView2 and run the release gate (capture, search, copy text,
   translate, snip, settings, install and uninstall).
4. **Version.** `Cargo.toml` stays at `0.0.0` in git: the workflow stamps the
   version from the tag on the runner only. Nothing to bump; pick the tag. The Store
   refuses a version starting with 0, so the first Store release is the tag `v1.0.0`
   (package version `1.0.0.0`); a 0.x tag builds no Store package.
5. **Tag.** `git tag v<ver>` and push the tag (for example `v0.2.0`). A manual
   "Run workflow" is a dry run: it builds and uploads workflow artifacts and
   creates no release.
6. **The workflow** builds Windows (setup exe, portable exe; the MSI is built only to sit inside the setup and is not uploaded) and Linux
   (AppImage, deb, rpm), builds the Store package (below; a separate artifact), writes `SHA256SUMS.txt`, signs it with minisign
   (`SHA256SUMS.txt.minisig`, trusted comment `OpenCircle v<ver>`, checked by
   the app; this format is frozen), and creates a draft release.
7. **Code signing.** When available (SignPath is not active yet), sign the
   Windows files as the README's Code signing policy says, before checksums.
   Until then the files are unsigned and the README explains SmartScreen.
8. **Release notes.** Write them in the draft from
   `.github/RELEASE_NOTES_TEMPLATE.md`.
9. **Update test on the draft (blocks publishing).** Before the owner is asked
   to publish, the DRAFT's assets are served from a local server on the Windows
   test machine, and the previous published version updates itself to them
   through `OPENCIRCLE_TEST_UPDATE_URL` (published builds honour it). Both ways
   users install: the previous Setup exe (installed in Program Files, run as a
   normal user) and the previous portable exe. Pass = each one ends on the new
   version, starts and shows the notes. Any failure: no publish.
   Script: `scripts/update-gate.ps1` (run elevated in the test machine's desktop):
   `gh release download v<prev> -p "OpenCircle-Setup-*" -p "*-x64-portable.exe" -D prev`,
   `gh release download v<new> -D draft`, then
   `update-gate.ps1 -Previous prev -New draft [-Notes notes.md] [-Shots shots]`; it prints
   PASS / FAIL per install kind and exits non-zero on any FAIL. A Setup install of a
   version before 0.1.2 can't update itself (#151: it can't write Program Files); from
   0.1.2 on it offers "Install now" (one admin prompt), which the script clicks and approves.
   From the release after 0.1.4 on nothing installs by itself: both kinds show the ready pill above the tray
   and the script clicks its "Restart now" (the setup's prompt approved for the run).
   Store checks in the same session (from 0.1.7 on; the draft's Setup, a local manifest from
   `scripts/store-manifests.sh` pointed at the draft): Setup `/quiet` returns promptly with 0 and
   starts nothing; the exe's Details tab shows Company "Amer Alreyahi" and the release version; Apps & features
   Publisher is "Amer Alreyahi" and the 0.1.6 -> new upgrade is in place (one entry, same folder, Start menu
   shortcut kept); a copy installed with `/managed=winget` (HKLM `ManagedBy` in its Apps & features key) or with `opencircle.managed` beside it downloads nothing and Settings > General says who
   updates it. Then `winget install --manifest`, `winget upgrade`, `winget uninstall` and `scoop install <json>`,
   `scoop update`, `scoop uninstall` (packaging/stores/README.md).
10. **Publish by hand.** The owner reads the draft and presses Publish.
11. **Post-release check** (on the test machine):
    - Install the previous version, let it auto-update to the new one, check
      the new version starts and its release notes show.
    - Rollback check: a new version that fails to start must be rolled back by
      the updater (`update::roll_back`, `src/shared/update/swap.rs`).
    - Re-download the published assets; verify them against `SHA256SUMS.txt`
      and verify the signature of `SHA256SUMS.txt` with the public key in
      `src/shared/update/verify.rs`.

## Microsoft Store (MSIX)

The same `opencircle.exe` as the portable build, packaged (`packaging/msix/AppxManifest.xml.in`,
logos baked by `scripts/app-icon.py --msix`) with `onnxruntime.dll` inside. The Store copy never
updates itself and never asks GitHub (`shared/platform/package.rs`: Settings says "Updates come
from the Microsoft Store"); autostart uses the manifest's startup task. The package is **not** a
GitHub release asset and **not** in `SHA256SUMS.txt` (the update channel is frozen).

Identity (Partner Center > Product identity; the manifest must match exactly): Name
`AmerAlreyahi.250627D672972`, Publisher `CN=658C22F3-C82E-4F84-82B5-7503977789C2`,
PublisherDisplayName `Amer Alreyahi`, DisplayName `Open Circle` (the Store's reserved name; the
app itself stays "OpenCircle"). The package version is `X.Y.Z.0` (`scripts/msix-version.sh`;
a 0.x release builds no package).

**What the workflow gives you** (every run of the `build` job: a tag, or a manual dry run):
- artifact `store-msix`: `OpenCircle-<ver>-x64.msix`, **unsigned**: this is the Store upload
  (the Store signs it). MakeAppx validated the manifest while packing, and the job unpacked it
  and checked the identity, version and name.
- artifact `store-msix-test`: the same package signed with a throwaway certificate (made in the
  job, the private key is not kept) + `OpenCircle-test.cer`. For the Windows test VM only.

**Test on the VM** (Windows 10 22H2), elevated PowerShell:
1. `Import-Certificate OpenCircle-test.cer -CertStoreLocation Cert:\LocalMachine\TrustedPeople`, then
   `Add-AppxPackage OpenCircle-<ver>-x64-test.msix`. Start menu: "Open Circle" and "OpenCircle Studio".
2. Run the checks in `docs/internal/reports-064/msix-study.md` section 5 (autostart through Task
   Manager's Startup tab, `opencircle --version/capture/quit`, OCR + Translate with the package's
   ORT, recording then Open with / Show in folder on the unsaved file, Open with > Studio from
   Explorer, no GitHub request in the log, uninstall removes
   `%LOCALAPPDATA%\Packages\AmerAlreyahi.250627D672972_4ywyx2kvm9z1y`). Put back the VM's
   HKCU `Run\OpenCircle` afterwards.
3. Optional: the Windows App Certification Kit on the unsigned package
   (`appcert.exe test -appxpackagepath <msix> -reportoutputpath report.xml`).

**The owner, in Partner Center** (product "Open Circle", Store ID 9P2SD5QMXQ35):
1. Pricing and availability: free, markets; category Productivity or Utilities & tools.
2. Properties: privacy policy URL (`docs/privacy.md` on GitHub), website, support contact.
3. Age ratings questionnaire (no violence, no user-generated content; the AI chat sends the user's
   text to the provider the user picks).
4. Store listing: description (Search in browser "opens Google Lens in your browser"), at least one
   desktop screenshot of 1366x768 or more (four to eight are better; no Windows 10 identity
   visible), the 1:1 tile icon 300x300 (bake it from `assets/logo`), optional 16:9 hero.
5. Submission options > restricted capabilities, `runFullTrust`: "A desktop screen-capture and OCR
   app packaged from Win32; runs as a full-trust desktop app." Notes for certification: "Tray app:
   press Ctrl+Shift+Space or click the tray icon; AI keys are optional."
6. Packages (**by hand, every release for now**): `gh run download <release.yml run of the tag> -n store-msix`
   (or the Actions run page, artifact `store-msix`, kept 30 days), then Partner Center > Open Circle >
   Update > Packages > upload `OpenCircle-<ver>-x64.msix` > Submit. The Store publishes it after
   certification. The 1.0.0 package is always uploaded by hand.
7. After the first publish, check a Store update of a running copy with a package flight (the
   app asks Windows to restart it, `RegisterApplicationRestart`).

### Automatic submission (optional, off until the secrets exist)

`.github/workflows/store-submit.yml` runs when a release is **published** (never on the draft or a
pre-release): it takes the tag's commit (annotated tags dereferenced), accepts only the release workflow's
**tag-push** run on exactly that commit (never a manual run or a same-named branch), checks the
package against the sha256 file in the artifact, refuses (job fails, nothing sent) on no match,
several different packages or a hash mismatch, and submits it with Microsoft's `msstore` CLI (`msstore reconfigure`, then
`msstore publish <msix> -id 9P2SD5QMXQ35`); the Store publishes it after certification. The action
and the CLI version are pinned. **Without the four secrets the job ends with a notice and succeeds**
(`scripts/store-submit.sh`; also when the tag is a 0.x or the artifact has expired), and it is a
separate workflow, so it can never fail or change a release.

One-time setup (owner): Partner Center > Account settings > User management > Microsoft Entra
applications: add (or create) an application and give it the **Manager** role. Then add the
repository secrets `MSSTORE_TENANT_ID`, `MSSTORE_CLIENT_ID`, `MSSTORE_CLIENT_SECRET` (the app's
tenant, client ID and a client secret) and `MSSTORE_SELLER_ID` (Account settings > Organization
profile > Legal info > Seller ID). Check the first run's log; if a submission is already in progress
the CLI refuses, and the package is uploaded by hand.

Downgrades: an old build does not know `--autostart`, so after going back to an older copy over a
1.0.0 autostart entry it fails to auto-start until that old copy is started by hand once (it
rewrites its own entry).

## Frozen: the update channel

Asset names, `SHA256SUMS.txt`, `SHA256SUMS.txt.minisig` and the trusted comment
`OpenCircle v<ver>` are what installed copies depend on. Do not change them.

## Beta releases

- Tag `v<ver>-beta.<n>` (for example `v0.2.0-beta.1`). The same workflow runs;
  the draft is created as a **pre-release**. Publish it by hand like any release.
- The binaries are stamped `<ver>` (the MSI needs a numeric version), so a beta
  looks like the final version to itself. A tester installs the final release by
  hand when it comes.
- **Stable users never get a beta.** The updater asks only GitHub's "latest
  release" (which excludes pre-releases and drafts), refuses pre-releases, and
  ignores any tag that is not `X.Y.Z`. A test (`a_beta_prerelease_is_never_picked`)
  fails if that changes.
- There is **no beta opt-in in the app** for now. Testers download betas from the
  releases page by hand.

## Tester retest of a beta

1. Open the beta's release notes: they list the fixed issues.
2. Download the beta by hand; check it against `SHA256SUMS.txt`.
3. For each fixed issue (the board's "Needs your check" items), repeat the steps
   from the issue on the new build. Comment on the issue: fixed, or still
   broken with what you saw (and "Copy diagnostics" from Settings if useful).
4. Fixed and confirmed: the issue is closed at the next stable release.

## The update signing key

- The private minisign key exists only in the `release` environment's secret
  (usable by `v*` tag runs only) and in the maintainer's offline backup. There is
  no repository-level copy. The public key is built into the app
  (`src/shared/update/verify.rs`).
- Every installed copy checks that `SHA256SUMS.txt.minisig` verifies with that key
  and that its trusted comment is exactly `OpenCircle v<version>` of the release it
  downloads. A replayed signature from another version, a missing comment or an
  older version is refused.
- **Backup:** keep an offline copy of the private key (for example in a password
  manager and on an encrypted USB stick). Losing it means installed copies can no
  longer auto-update.
- **Rotation** (key lost or exposed, or planned):
  1. Make a new key pair.
  2. Release N, still signed with the OLD key, ships the NEW public key.
     Installed copies verify N with the old key, update, and from then on trust
     the new key.
  3. From release N+1 on, sign with the new key: replace the `release`
     environment secret, then delete the old private key.
  4. If the old key was exposed, say so in N's release notes. Copies that skip
     release N must update by hand once.
