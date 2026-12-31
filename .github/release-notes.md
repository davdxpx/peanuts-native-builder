<!-- Developed by @davdxpx -->
<!-- The text of every release. "What's new" is written fresh for each release; earlier releases keep their own text on GitHub. The workflow fills in the builder version, the Peanuts Native version, the upstream commit, whether the files are signed and the checksums. -->
**Peanuts Native Builder {builder}** builds Peanuts Native packs on a Windows or Linux PC and looks after the phones and handhelds that play them. It is based on **Peanuts Native {version}**. You bring your own `prod.keys` and your own game files.

## What's new in 1.4.9

This update fixes the missing Start button in Tasks and cleans up a large batch of build, device, library, and interface bugs from 1.4.8.

### Tasks and builds

- **Added an optional "Create a subfolder for each game" setting under Settings › Build › Save to** ([#96](https://github.com/davdxpx/peanuts-native-builder/issues/96)). When turned on, each game's `.nup`, cover image, and `-work` folder are kept together in their own subfolder under **Save to**, while Library and Storage track them automatically. Off by default to keep the existing layout.
- **The Start and Clear finished buttons show in Tasks again** ([#95](https://github.com/davdxpx/peanuts-native-builder/issues/95)). Before, adding a folder of games left them waiting with no Start button until you restarted.
- **Move up and Move down update right away** as the list moves on, and removing a restored waiting task no longer leaves the restored banner stuck on later tasks.
- **Bring it up to date and Library rebuilds stay separate from the Build page.** They no longer add or build an unrelated game sitting on the Build page, and if a single build is already running they wait and start when it ends.
- **Collection rebuilds keep all games in the collection**, fetching every member kit and writing each pack into its own record.
- **Waiting copy tasks keep their finished pack** after you clear finished builds or restart the app.
- **Dropping `prod.keys` on the window saves it** for the next launch.
- **Taskbar progress tracks the whole queue**, the PC stays awake during Library copies and exports, and the elapsed clock carries over after kit downloads.
- **Stale cover art and old step rows no longer linger** when switching games or opening finished entries in Tasks.

### Devices, saves, sessions, and watched folders

- **Automatic save backups, Continue on another device, crash reports, and play sessions run again** when a device settles.
- **Watched folders start scanning again after a restart**, and **Build and copy** updates when connected devices change.
- **Clean up and Move to the PC work with `/sdcard/` game paths**, and interrupted save restores no longer leave behind `.tmp` files that block Clean up.
- **SD card storage is now shown on the Devices tab** alongside internal storage, marking which volume holds the app's game folder and using that volume's free space for **Bring it up to date** and setup plans.
- **Copies over Wi-Fi share copy records and speed estimates** with the device's real serial instead of its changing IP and port.
- **Device status updates cleanly across disconnects**, and a game that crashed no longer keeps the device stuck in "A game is running".
- **Continue on another device keeps the offer** if a device is unplugged or another save transfer is still running.
- **Closing the window now warns and cleans up** during Build page exports, file checks, kit downloads, save transfers, moves, Storage deletes, and self-updates.

### Interface and reliability

- **The running-build pill in the top bar stays compact on narrow windows** so it no longer covers the Tools and Settings tabs.
- **Saves, Clean up, Missing files, Tests, Setup, and Plan popups scroll and fit inside 600 px windows** instead of clipping their buttons off-screen.
- **Pressing Enter in Rename and Pair over Wi-Fi respects disabled buttons**, global shortcuts wait while modal popups are open, toasts stay visible above modals, and `Choice` dropdowns toggle closed and fit their longest option.
- **Library search has a Clear button**, jumping from Games clears any active filter, and Remove and Show in folder handle busy builds and missing pack folders safely.
- **Settings › Kits disables Import and Remove while a build runs**, and kit/state writes use unique temp files so concurrent updates do not collide.
- **Self-update checks no longer stamp the last-checked time when offline**, keep waiting updates queued, and handle downloads without a `Content-Length` header cleanly.
- **Games table headers, Tests rows, Live log, Sessions, and Storage rows no longer collide or clip** on smaller windows.
- **Windows 10 picks the right dark or light title bar**, non-square game covers center-crop cleanly, and Linux AppImage self-updates relaunch without carrying over old AppImage environment variables.
- **Device scans reuse cached build rules**, build log updates append incrementally instead of resetting the list, and progress bars, spinners, and FPS lines read more clearly in Light mode.
- **Report preview popups scroll cleanly**, disabled buttons show why they are unavailable on hover, the stop-build dialog focuses **Keep building** by default, export shows an active progress strip, failed self-update notices display the failure clearly, and search boxes keep text clear of the Clear button.
- **Themed tooltips match Light and Dark mode**, modal popups trap and restore keyboard focus, **Look again** and **Make a report** show active spinners while running, the **Games** table adapts better on mid-size windows, empty search states include a **Clear search** button, and the empty drop zone opens the file picker on click.
- **Library refreshes, save counts, session reports, and verified kit feed snapshots are cached and moved off the UI thread**, and kit downloads stream digests and resume interrupted transfers per game instead of blocking unrelated downloads.
- **Linux builds inhibit system sleep via `systemd-inhibit`** and cache animation checks without blocking startup; Windows silent updates respect your desktop shortcut choice, record swap failures clearly, and harden revocation checks, serial folder names, ADB frame bounds, session timestamps, and setup launch error handling.

Builder 1.5.0 will follow alongside Peanuts Native 0.3.0.

Since 1.4 the builder also runs on Linux as one AppImage, `PeanutsBuilder-Linux-x86_64-{builder}.AppImage`, with nothing to install, and it updates itself like the Windows builder.

## Download

| File | What it is |
|---|---|
| **PeanutsBuilder-Setup-{builder}.exe** | Installs for your user only, no admin rights needed, with a Start menu entry and a desktop icon. Over an older version it replaces the program and keeps your settings. |
| **PeanutsBuilder-Windows-Portable-{builder}.zip** | Nothing to install: unpack it into its own folder and start `PeanutsBuilder.exe`. |
| **PeanutsBuilder-Linux-x86_64-{builder}.AppImage** | Linux: one file, nothing to install and no root. Make it executable (its Properties, or `chmod +x`), then start it. It updates itself where it is. |

Windows 10 or 11, 64-bit, or Linux on 64-bit x86 with glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36 and newer), X11 or Wayland. The space a game needs is shown before a build starts.

{signing} On Linux, a device plugged in by USB needs the udev rules for Android (`android-sdk-platform-tools-common` on Debian and Ubuntu, `android-udev` on Arch). The checksums below match the files the builder's own update checks.

## Three steps

| Drop a game | Ready to build | Building |
|---|---|---|
| ![The start](https://raw.githubusercontent.com/davdxpx/peanuts-native-builder/main/docs/builder-start.png) | ![A game recognised from its files](https://raw.githubusercontent.com/davdxpx/peanuts-native-builder/main/docs/builder-ready.png) | ![A build with its steps](https://raw.githubusercontent.com/davdxpx/peanuts-native-builder/main/docs/builder-building.png) |

1. Drop your game files on the window (or **Choose files**). Several games go into **Tasks**.
2. Check what it says about the game, then **Build**. The builder asks once before it fetches the kits.
3. Copy the pack to your device, or export it. Later, find it again in **Library**.

What came before 1.4.9 is in the notes of the [earlier releases](https://github.com/davdxpx/peanuts-native-builder/releases).

Built from [igawa6/peanuts-native@{sha}](https://github.com/igawa6/peanuts-native/commit/{sha}), the Peanuts Native {version} release.

SHA-256:

```text
{sums}
```
