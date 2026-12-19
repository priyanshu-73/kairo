# packaging/

Recipes for the installers Kairo ships. Most installers are produced by `tauri build` (see `apps/desktop/src-tauri/tauri.conf.json`: `.deb` for Linux, NSIS `.exe` for Windows). This folder holds the ones Tauri doesn't make. They're added in M6:

| Format | File (M6) | Notes |
|---|---|---|
| Flatpak | `flatpak/dev.kairo.Desktop.yml` | Needs `--talk-name=org.freedesktop.portal.Desktop` (screen cast + remote desktop portals) and `--socket=pipewire`. |
| winget | `winget/` | Manifest for `winget install Kairo`. |
| AUR | `aur/PKGBUILD` | Community-maintained. |

**Code signing:** Windows builds must be signed (Authenticode) to avoid SmartScreen warnings. Tauri updater artifacts are signed with `TAURI_SIGNING_PRIVATE_KEY` (see `.github/workflows/release-desktop.yml`).
