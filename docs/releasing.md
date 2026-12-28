# Releasing Drift

How a version gets from a tag to testers, and the one-time setup the in-app updater needs.

Releases are published in the public **releases repository**, `chrisplange/drift-releases`.
It holds the downloads, the release notes and the public issues, and no source. This
repository builds and signs each release and drafts it there. The in-app updater
(`RELEASES_URL` in `crates/drift-app/src/update/mod.rs`) and the website
(`repo` in `website/src/site.config.mjs`) read it. Keep the three names in step with
`RELEASES_REPO` in `.github/workflows/package.yml`.

## One-time setup: the token for the releases repository

The **Package** workflow drafts releases in the releases repository with a fine-grained
token that can write to that repository and nothing else.

1. On GitHub, open your **Settings → Developer settings → Personal access tokens →
   Fine-grained tokens → Generate new token**.
2. Name it, for example `Drift releases`. Set an expiry (a year at most) and note the date:
   releases fail with "the RELEASES_TOKEN secret is missing" or an authentication error
   once it lapses.
3. **Resource owner:** you. **Repository access:** *Only select repositories*, then pick
   `drift-releases` alone.
4. **Permissions → Repository permissions → Contents: Read and write.** Leave everything
   else at *No access* (Metadata: Read-only is added by itself).
5. Generate it and copy it. In this repository, open **Settings → Secrets and variables →
   Actions → New repository secret**, name it `RELEASES_TOKEN`, and paste it. Don't keep
   another copy: make a new token if you ever need it again.

To renew it, generate a new token the same way and replace the secret's value.

## One-time setup: the release signing key

Drift's updater installs a release only if its `SHA256SUMS.txt` is signed with the release
key. The public half is built into the app (`crates/drift-app/src/update/release-key.pub`).
The secret half is a GitHub Actions secret that signs each release. Until the key exists,
releases can't be signed, and the updater offers new versions only as a link to the
release page.

1. Make the key, with the secret half outside the repository:

   ```powershell
   cargo run -p drift-app --example update_key -- $HOME\drift-keys
   ```

   This writes `drift-release.key` (secret) into that folder. It also replaces
   `crates/drift-app/src/update/release-key.pub` with the public key.

2. On GitHub, open **Settings → Secrets and variables → Actions → New repository secret**.
   Name it `MINISIGN_SECRET_KEY` and paste the whole contents of `drift-release.key`, both
   lines.

3. Keep a backup of `drift-release.key` somewhere safe and offline, such as a password
   manager, then delete it from the computer. Anyone who has it can sign an update that
   every copy of Drift would install.

4. Commit `release-key.pub`. Copies of Drift built from then on trust that key.

The key file isn't password-protected, because CI has to use it unattended. The GitHub
secret is what protects it.

**If the key is lost or leaked:** make a new one. Delete `release-key.pub` first, since the
tool won't overwrite it. Then replace the secret and release a new version. Copies built
with the old key can't verify releases signed with the new one, so their testers must
install that version by hand once. After a leak, also delete the old secret straight away.

## Third-party notices

`THIRD-PARTY-NOTICES.txt` lists the licences and copyright notices of the fonts and crates
built into Drift. Their licences ask for it to go with every copy, so the packaging scripts
put it in the Windows installer and zip and in the macOS app's `Contents/Resources`, the web
build serves it next to the app, and **About → Licences…** shows it in every build.

It is made from `Cargo.lock`, so it changes whenever a dependency does. The CI check
**Third-party notices** fails until it is regenerated:

```powershell
cargo install cargo-about --locked --features cli
python scripts/notices.py
```

Commit the new file with the dependency change. `about.toml` says which platforms and
licences it covers; a dependency under a licence not listed there (or in `deny.toml`) needs
a look before it goes in.

## Each release

1. Set the version, for example `0.1.0-beta.1.5`, in `Cargo.toml`
   (`[workspace.package] version`), `README.md`, `docs/guide/README.md` and the example in
   `.github/ISSUE_TEMPLATE/bug.yml`, and run `cargo update -w` for `Cargo.lock`. Run
   `python scripts/package-blender-addon.py` to stamp the same version into
   `integrations/blender/drift_profiles/blender_manifest.toml` (CI's Blender check fails until
   it matches). Merge it to `main`. The CI checks must pass, including **Third-party notices**
   (see above).
2. Tag `main` and push: `git tag v0.1.0-beta.1.5 origin/main`, then
   `git push origin v0.1.0-beta.1.5`.
3. The **Package** workflow builds the Windows installer and zip and the macOS disk image.
   It writes `SHA256SUMS.txt` and signs it into `SHA256SUMS.txt.minisig`, with the trusted
   comment `Drift 0.1.0-beta.1.5`. It then checks the signature against the committed
   `release-key.pub`, and stops if that fails. It refuses a tag that doesn't match
   `Cargo.toml`.
4. The files go on a **draft** pre-release in the releases repository. Its notes list the
   pull requests merged since the previous tag, by title, without links (this repository
   isn't public). Drafts are invisible to the updater. Look it over and edit the notes (the
   update notice shows them). While this repository is still public, the same draft is also
   made here, for copies of Drift up to Beta 1.4, which look for updates here.
5. Publish it (and the copy here, if there is one):

   ```powershell
   gh release edit v0.1.0-beta.1.5 --repo chrisplange/drift-releases --draft=false --prerelease
   ```

   From then on, copies of Drift offer it.
6. Rebuild the website so its download links and release notes catch up:

   ```powershell
   gh workflow run website.yml --ref main
   ```

The updater expects these names on a release. Keep them if the packaging changes:

- `Drift-<version>-windows-x64-setup.exe`
- `Drift-<version>-macos-universal.dmg`
- `SHA256SUMS.txt`
- `SHA256SUMS.txt.minisig`

Each release also carries `drift_profiles-<version>.zip`, the Blender add-on that reads the
profiles files Drift writes (see the guide's
[Profiles in Blender](guide/tutorials/13-profiles-in-blender.md)). The Package workflow
builds it with `python scripts/package-blender-addon.py`, which stamps Drift's version into
its manifest. CI fails if the version in
`integrations/blender/drift_profiles/blender_manifest.toml` isn't Cargo.toml's. After a
version bump, run the script once and commit the manifest.

## The Blender add-on on extensions.blender.org

Listed there, the add-on is installed and updated from inside Blender. It isn't listed yet: it is
sent in with your Blender ID, so only you can do it.

**Before each upload,** check the zip as the site does, with any Blender from 5.0 on:

```powershell
python scripts/package-blender-addon.py
blender --command extension validate dist/drift_profiles-<version>.zip
```

The manifest has what the site asks for: a tagline of at most 64 characters with no full stop, the
reason for its one permission (`files`) in as few, a GPL license, a website, tags from Blender's list
and a `blender_version_min` of three numbers.

**The first time:**

1. Sign in at <https://extensions.blender.org> with your Blender ID, and choose to upload an
   extension.
2. Upload the zip from the release. The name, tagline, version and license are read from it.
3. Add a description (what [Plans in Blender](guide/tutorials/16-plans-in-blender.md) and
   [Profiles in Blender](guide/tutorials/13-profiles-in-blender.md) say it does, and that it needs
   Drift), an icon and a picture or two, and the releases repository as its support page.
4. Send it for review. Blender's volunteers read the code and may ask for changes. Say on #970 when it
   is listed, or why it isn't.
5. Once it is, make Get Extensions the first way to install it: in the guide's
   [Profiles in Blender](guide/tutorials/13-profiles-in-blender.md#3-install-the-add-on) and in the
   message in `crates/drift-app/src/app/open_in_blender.py`.

**Each release after that:** upload the release's zip as a new version, with a line on what
changed. If only Drift changed, that can be skipped: the files Drift writes for Blender have a
`"version"` of their own, so an add-on from another release goes on working until that number changes,
and then says to update.

## Building the Mac download on your own Mac

When GitHub has no macOS runner to give, the Package workflow can build the disk image on a
self-hosted one:

1. On the Mac, install Xcode's command line tools (`xcode-select --install`) and Rust
   (<https://rustup.rs>).
2. In the repository's Settings › Actions › Runners, choose **New self-hosted runner**,
   macOS, and run the commands it shows. When asked for labels, add `drift-mac`.
3. In Settings › Actions › General, require approval for workflows from **all outside
   collaborators**. The source repository is public, and a pull request from a fork could
   otherwise run its code on the Mac.
4. Set the repository variable `MACOS_PACKAGE_RUNNER` (Settings › Secrets and variables ›
   Actions › Variables) to `drift-mac`. Delete the variable to go back to GitHub's runner.

CI's macOS tests move to the Mac in the same way, with the variable `MACOS_CI_RUNNER`. The runner
then has to stay running and awake, takes one job at a time, and runs the code of every branch CI
tests, as the account it was started from. It keeps `target` between runs; delete
`actions-runner/_work` to free the space.

## Code signing (not set up)

Releases aren't code-signed yet, so Windows SmartScreen and macOS Gatekeeper warn on the
first install. Updates through the app don't warn again. An Authenticode certificate would
remove the Windows warning. An Apple Developer ID with notarisation would remove the macOS
one, and would let the updater also check the new app's signature before swapping it in.
