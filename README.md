# Poplar Watch

English | [한국어](README.ko.md)

A tiny CPU, RAM and network monitor that sits on your Windows desktop.\
Its beaver gnaws faster as your CPU gets busier, and curls up to sleep when it is idle.

![Poplar Watch: the beaver eats a branch while the CPU is busy, then falls asleep when it goes idle](docs/demo.gif)

## What it shows

- **CPU**: current usage and a graph of the last 60 readings
- **RAM**: usage as a percentage, as used / total GB, and as a bar
- **NET**: download and upload speed

The widget is drawn straight onto the desktop, behind your windows.\
Clicks pass through it, so it never gets in the way.\
It has no taskbar button.

The tray icon is the same beaver, so you can still see it when windows cover the desktop.\
Point at it to see CPU and RAM usage.

## The beaver

- The busier the CPU, the faster it chews. It reaches full speed at 60% usage.
- The branch gets shorter as it eats. When it is gone, the beaver picks up a new one.
- When CPU usage stays under 10% for a few seconds, it gets drowsy, lies down and sleeps.
- It wakes up when usage reaches 15%.

## Install

1. Download `PoplarWatch.exe` from the [Releases](https://github.com/dwbeaver/poplar-watch/releases) page.
2. Put it in any folder and run it. There is no installer.

Windows 10 or 11, 64-bit.

The first time you run it, Windows may show a blue **Windows protected your PC** screen.\
The file is not code-signed, which is what triggers it.\
Click **More info**, then **Run anyway**.

If you would rather not trust a download, you can [build it yourself](#build-from-source).

## Settings

Right-click the beaver icon in the notification area (the tray).

| Menu | What it does |
| --- | --- |
| **Position** | Which corner of the screen the widget sits in |
| **Update every** | How often the numbers refresh: 1, 2 or 5 seconds |
| **Color** | White, Black, Brown, Yellow, Beige, Cream or Dark brown |
| **Start with Windows** | Starts Poplar Watch when you sign in |
| **Exit** | Closes it |

A choice applies at once and is remembered.\
It is saved to `config.toml` next to `PoplarWatch.exe`.

You can also edit that file by hand, for example to change the distance from the screen edge.\
See [config.example.toml](config.example.toml) for every key.

## Uninstall

Turn off **Start with Windows**, choose **Exit**, then delete `PoplarWatch.exe` and `config.toml`.\
Nothing else is left on your PC.

## Build from source

You need [Rust](https://www.rust-lang.org/tools/install) (stable).

```
cargo build --release
```

The result is `target\release\PoplarWatch.exe`.

## Art

The beaver and the app icon were generated with AI image tools (ChatGPT and Codex).

## License

[MIT](LICENSE)
