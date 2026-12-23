# Praxel

Ten image tools in one fast Windows app. Praxel is the new ImageGen, rebuilt from scratch in Rust.

![Praxel](assets/praxel.png)

## New in v2.0.0
- **A new app from the ground up.** One small program instead of a Python install, opening almost instantly
- **Every tool shows you what it does** with a small moving preview on Home and when you point at its tab
- **14 themes** plus your own accent colour, in light and dark
- **Faster conversions** that use every core of your PC, and never overwrite your files
- **Web Images uses the Edge or Chrome you already have**, so the download is far smaller
- **Everything is built in.** No more extra components to download for video, web images or flipbooks

## The tools

| Tool | What it does |
| --- | --- |
| Images | Convert and resize in batches, from 27 formats including HEIC, PSD and camera RAW |
| Video to GIF | Turn a clip into a GIF and see its real size before saving |
| GIF Optimiser | Shrink a GIF to fit Discord emoji, stickers or any limit |
| Image Optimiser | Make a picture's file much smaller while it still looks the same |
| WebP to GIF | Convert moving or still WebP files, lots at a time |
| Video to Image | Step through a video and save the exact frame |
| Web Images | Browse the web and collect every picture on a page |
| Overlay Studio | Put one picture or GIF on top of another (inside Web Images) |
| WebP Flipbook | Turn sprite sheets and moving WebP into GIFs |
| Background Remover | Cut out the subject with AI, a magic wand or brushes |

## Good to know
- AVIF saves a still picture. A moving AVIF opens as its first frame.
- The AI cutout downloads its model the first time you use it, and checks it before use.
- Web Images needs Microsoft Edge (part of Windows) or Google Chrome.

## Building it yourself
Install [Rust](https://rustup.rs), then double-click `build.bat`. For the installer, also run `winget install NSIS.NSIS`.
`publish.bat` puts a finished build on GitHub and hands the announcement to the App Updates Bot.

Made by Tryppy1. Open-source parts are listed in `LICENCES.txt`.
