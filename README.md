# Aster

Aster is a fullscreen, trackpad-first Jellyfin native client. Browse your
library, watch videos, and navigate from a trackpad or a phone.

## Screenshots

**Browse your library**

![Aster library](docs/screenshots/library.png)

<table>
  <tr>
    <td><strong>Item details</strong><br><img src="docs/screenshots/detail.png" alt="Item details"></td>
    <td><strong>More information</strong><br><img src="docs/screenshots/more-info.png" alt="More information about an item"></td>
  </tr>
  <tr>
    <td><strong>Player</strong><br><img src="docs/screenshots/player.png" alt="Video player controls"></td>
    <td><strong>Settings</strong><br><img src="docs/screenshots/settings.png" alt="Settings menu"></td>
  </tr>
</table>

The player screenshot shows *Big Buck Bunny* © Blender Foundation, licensed
under [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/). [Film and
credits](https://peach.blender.org/).

## Features

- Browse and search your Jellyfin library;
- Play videos with audio and subtitle controls;
- Navigate with a trackpad, keyboard, or a phone used as a touchpad.

## Quick start (Nix)

If you have Nix installed you can easily run the application with: `nix run github:raung0/aster`.

## Build from source

### Requirements

- Rust 1.88 or newer
- libmpv 0.35 or newer
- X11, Wayland, and xkbcommon development libraries on linux

### Build

You can build and run the project using the following command:

```sh
cargo run --release --bin aster-jellyfin
```

## Controls

Use the trackpad to navigate and select items. You may also use keys for
navigation, using the arrow keys, enter/backspace and 1-3.

To use a phone as a touchpad, open **Settings → controller**, select an address,
and scan the QR code or open the displayed URL on your phone.

## Web support

An experimental web build is also available for browsers supporting WebAssembly.
Set `url.txt` to the Jellyfin server URL, install the `wasm32-unknown-unknown`
Rust target and [Trunk](https://trunk-rs.github.io/trunk/), then run `trunk
serve`. Make sure CORS and network configuration are set correctly.

## AI disclosure

Yes, this is mostly vibe coded. No, the design was not. While care was taken to
make the end result as qualitative as possible, the same can not be said about
the code. There will be an ongoing effort in actually getting the code to a
higher quality at some point in the future.

## License

This project is licensed under the [GNU General Public License, version
3](./LICENSE).
