<!-- Developed by @davdxpx -->
# Sessions

**What the user gains:** how a game ran on the device, on the PC, and a picture of it to share.

- Peanuts Native 0.2.3 on writes a report of each session (`files/reports/<title ID>-<start>.json`). The PC fetches the newest 60 when it reads the device and after a game (`devices/<serial>/sessions/`). It reads them only and writes nothing back.
- Sessions under a minute or without a frame rate are left out.
- The last session shows its frame rate as a line with its clear dip, and average, 1% low, stutters, power, energy and heat. A value that was not measured is left out. The sessions before it are a list.
- **Session card**: the app's own card (SessionCard.java, 1310 x 688), drawn by the window (`cpp/window.cpp`). The report holds no picture of the game, so the blurred cover is the background. It is saved as a PNG or copied; Show my device can be turned off.
- **Report how it runs**: see [Games](games.md).
