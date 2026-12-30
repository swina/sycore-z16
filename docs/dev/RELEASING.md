# Releasing

One workflow, `.github/workflows/release.yml`, builds every file to distribute:

| System | Files |
|---|---|
| Windows | setup (app, VST3, CLAP), zip with the plugins |
| macOS | app, universal `.dmg` (ad-hoc signed) |
| Linux | app, `.AppImage` and `.deb` (ALSA, JACK) |

## Try the build

GitHub → *Actions* → *Release* → *Run workflow*, and choose the branch. No release is made: the files are
in the run's *Artifacts*.

## ASIO and licenses

The Windows app is built with ASIO. Steinberg's SDK may be used under the GPL v3, which is the license
of SY.CORE Z-16: that is why no signed agreement is needed. **A version under another license (closed,
or sold under other terms) must be built without ASIO** (*Run workflow*, ASIO off), or needs Steinberg's
agreement. The SDK itself is never in the repository.

After changing dependencies run `node scripts/notices.mjs`, which updates `THIRD-PARTY-NOTICES.txt`.

## Release

1. On `main`, set the version and commit it (three numbers; the lock files are updated too):
   ```sh
   node scripts/version.mjs 1.0.0
   git commit -am "Version 1.0.0"
   ```
2. Tag it and push:
   ```sh
   git tag v1.0.0
   git push origin main v1.0.0
   ```
3. The workflow refuses a tag different from the version in the files. At the end there is a **draft**
   under *Releases*: try the files, edit the notes, then press *Publish*.

A wrong tag: delete the draft, then `git push --delete origin v1.0.0` and `git tag -d v1.0.0`.

## Windows signature (SignPath)

[SignPath Foundation](https://signpath.org) signs open source projects for free; Windows then shows **SignPath
Foundation** as the publisher. The workflow is ready and does nothing until it is set up: without the variable
`SIGNPATH_ORGANIZATION_ID` the files are made as always, unsigned.

**Refused on 2026-12-30**: the project is not well known enough yet. The Foundation looks for stars, forks,
contributors, independent articles or discussions, and activity that goes on. A new application is welcome when
there are some to show. Until then the releases are not signed, and the workflow stays as it is.

What happens on a tag: app, plugins and uninstaller are sent to be signed; the setup is made with them and
sent too. **Each of the two requests has to be approved by hand** on SignPath, within two hours: they are the
rules of the Foundation. A job that ran out of time can be run again.

To set it up:

1. **Publish a release first**, not signed: the Foundation takes only projects already released. Turn on
   two-factor authentication on GitHub.
2. Put the *Code signing policy* (below) in the README and in the release notes, then apply again at
   <https://signpath.org/apply>.
3. On SignPath, with the project accepted:
   - project with slug `sycore-z16`, repository `https://github.com/swina/sycore-z16`, trusted build system **GitHub.com**;
   - two artifact configurations, slugs `files` and `setup`, from `.signpath/artifact-configurations/`;
   - signing policies `test-signing` and `release-signing` (other slugs: change them in the workflow);
   - an API token of a user who is a submitter in both.
4. On GitHub, *Settings → Secrets and variables → Actions*: the **secret** `SIGNPATH_API_TOKEN` and, last, the
   **variable** `SIGNPATH_ORGANIZATION_ID`.
5. Try it: *Run workflow* with **Try the Windows signature**. The test certificate is not trusted by Windows.
6. In the release notes, take away for Windows the lines on the unknown developer.

Every signed file must say *SY.CORE Z-16* and the version in its properties, or SignPath refuses it.

Text for the README and the release notes (true only once the project is accepted; for the application say that
it is being asked for):

> ## Code signing policy
> Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).
> Committer, reviewer and approver: [swina](https://github.com/swina).
> Privacy: this program will not transfer any information to other networked systems unless specifically requested by
> the user or the person installing or operating it. The setup downloads Microsoft WebView2 from Microsoft if it is missing.

## Windows setup on this PC

```powershell
powershell -ExecutionPolicy Bypass -File installer\build-windows.ps1            # everything -> dist\
powershell -ExecutionPolicy Bypass -File installer\build-windows.ps1 -SkipBuild  # only the setup
```

It uses the NSIS that Tauri downloads, or an installed one. `-TestRoot <folder>` makes
`dist\test-setup.exe`, which installs under that folder without administrator rights. The setup installs
for all users, keeps the user's sounds and settings when uninstalled, installs WebView2 if it is
missing, and accepts `/S` (silent). The plugins contain the Visual C++ runtime.

## Not done

- Signed files: a new application to SignPath (Windows, see above), Apple Developer ID and notarization (macOS).
- Plugins for macOS and Linux.
