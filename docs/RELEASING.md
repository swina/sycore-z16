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

- Signed files: a code signing certificate (Windows), Apple Developer ID and notarization (macOS).
- Plugins for macOS and Linux.
