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

## What a Firefox version would need

Not built and not tried. From the documentation of Firefox:

- A second manifest of the extension: `background.scripts` in place of `service_worker`, an add-on id in
  `browser_specific_settings.gecko.id`, and no `key`. Firefox has `tabs.group` since version 138 and the `tabGroups`
  interface since 139. The steps then need a test, above all where a moved tab joins a group.
- A signature from Mozilla, because the release version of Firefox loads an unsigned add-on only until it is closed.
- Another host manifest: `allowed_extensions` with the add-on id in place of `allowed_origins`, in
  `~/Library/Application Support/Mozilla/NativeMessagingHosts` or `~/.mozilla/native-messaging-hosts`.
- Another test for the host mode: Firefox gives the path of the manifest and the add-on id as arguments.

The frames, the socket, the protocol, the planner and the commands would stay as they are.
