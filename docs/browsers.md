# Browsers

The names for `marshal install --browser`, and the folders in which `install` registers the program. On macOS they are in
`~/Library/Application Support`, on Linux in `~/.config`.

| Browser | Name | Folder on macOS | Folder on Linux |
|---|---|---|---|
| Chrome | `chrome` | `Google/Chrome` | `google-chrome` |
| Chrome Beta | `chrome-beta` | `Google/Chrome Beta` | `google-chrome-beta` |
| Chromium | `chromium` | `Chromium` | `chromium` |
| Brave | `brave` | `BraveSoftware/Brave-Browser` and `Google/Chrome` | `BraveSoftware/Brave-Browser` and `google-chrome` |
| Edge | `edge` | `Microsoft Edge` | `microsoft-edge` |
| Vivaldi | `vivaldi` | `Vivaldi` | `vivaldi` |

The rules file is yours: it is at `~/.config/marshal/rules.yaml` on both systems, so you can keep it with your other
settings. The extension and the sockets belong to the program: they are in `~/.config/marshal` on Linux and in
`~/Library/Application Support/marshal` on macOS, where macOS programs keep their files.

Brave looks for native programs in the folder of Chrome. Browsers from Snap or Flatpak run in a sandbox
that can block native programs; they are not tested.
