# Burrow SSH

SSH tunnels with jump hosts for Windows, controlled from the tray.

Each tunnel has its own switch, and any number of them can run at once:

```
localhost:15432  →  bastion  →  inner host  →  db.internal:5432
```

- **Jump hosts** in any number and order. Pick known ones from `~/.ssh/config` or type `user@host:port`. The destination offers the same list.
- **No jump host needed.** Without one, the app logs in to the destination over SSH and forwards to a port on that server.
- **Reconnects** by itself after a lost connection or sleep, after 2, 5, 10 and 30 seconds, then every minute.
- **Passwords** are asked for in a Windows dialog, separately for each server, and kept in Windows Credential Manager if you choose so. Keys work as in plain `ssh`.
- **Nothing is left behind.** When the app ends, even by a crash, Windows ends its ssh processes too.

The app reads `~/.ssh/config` but never changes it. It runs the `ssh.exe` that comes with Windows, so your keys and known hosts work as usual.

## Build

Needs Rust with the MSVC toolchain and the Windows OpenSSH client.

```powershell
cargo build --release
```

A debug build can run at the same time as the release one. Give it its own data with the variable `SSH_TUNNEL_MANAGER_DIR`.

The program is `target\release\ssh-tunnel-manager.exe`. A click on its tray icon opens the window, a right click the menu.

## Command Palette and its Dock

With [PowerToys Command Palette](https://learn.microsoft.com/windows/powertoys/command-palette/overview) you can switch tunnels without opening the window. The extension only talks to the app, and starts it if needed.

1. Start the app once, so that the extension knows where it is.
2. Turn on Developer Mode in Windows settings. The extension is not signed, and Windows refuses it otherwise.
3. Run `command-palette\install.ps1` in PowerShell 7.

In the palette, look for "SSH Tunnels". A row shows how a tunnel connects, and Enter turns it on or off.

In the Dock, choose to edit it and add what you like:

- **SSH Tunnels** opens the window of the app right at the button. A second click closes it.
- **SSH Tunnels, All switches** has a button for every tunnel.
- **A tunnel by its name** is just that one button.

`Get-AppxPackage KnausDev.SshTunnelManager.CommandPalette | Remove-AppxPackage` removes the extension.

## Microsoft Store package

The app and the Command Palette extension go into one MSIX package. Command Palette finds the extension by itself once the package is installed.

```powershell
.\package\build.ps1
```

This builds `target\package\BurrowSSH_<version>_x64.msix` for upload in Partner Center. The identity in `package\AppxManifest.xml` is the one Partner Center gives the product, and the Store signs the package. `.\package\build.ps1 -Install` registers the same files for the current user instead, which needs Developer Mode. It replaces the extension from `install.ps1`.

`package\assets.py` draws the pictures. The version comes from `Cargo.toml`.


| Key | In the list | On other pages |
| --- | --- | --- |
| Typing | Filters tunnels by name | |
| Up, Down | Selects a tunnel | |
| Enter | Switches the selected tunnel | |
| Esc | Closes the window, tunnels keep running | Goes back |

## Files

Everything is in `%USERPROFILE%\.config\ssh-tunnel-manager`:

- `tunnels.toml`: your tunnels. The app reads it when it starts.
- `state.toml`: which tunnels were on, so that they start again with the app.
- `app-path`: where the program is, for the Command Palette extension.
- `log`: output of ssh and state changes for the last seven days. It has host names in it, but no passwords.

```toml
[[tunnel]]
name = "database"
local_port = 15432
via = ["bastion", "me@inner.example.com:2222"]
to = "db.internal:5432"
```

## Good to know

- The local port listens on `127.0.0.1` only, so other computers can't use your tunnels.
- `to` is the address as the last host in `via` sees it, or an alias from `~/.ssh/config`. The part between that host and the destination is outside SSH, so it is only encrypted if the service does that itself.
- Without `via`, `to` can name a user, as in `me@server.example.com:80`. If that server has SSH on an unusual port, put it in `via` instead and use `localhost:80` as `to`.
- Green means that the tunnel is open. If the service behind it doesn't answer, the tunnel turns yellow the first time something connects.

## Code

The library in `src` is the core and has no user interface: `manager` holds all tunnels, `supervisor` keeps one ssh process alive, `ssh` builds its arguments and reads its output, `askpass` answers its questions. The tray app is in `src/app`, and what it needs from Windows in `src/system`.

`remote` lets other programs of the same user see and switch the tunnels, through a named pipe. The Command Palette extension in `command-palette` uses it. Its interfaces are generated from `Microsoft.CommandPalette.Extensions.winmd`, which is part of [PowerToys](https://github.com/microsoft/PowerToys) and under the MIT license.

`cargo run --example run -- tunnels.toml 30` runs tunnels from a file in the terminal for 30 seconds.

## License

MIT, see [LICENSE](LICENSE). Third-party parts are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
