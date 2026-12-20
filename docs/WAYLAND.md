# Kairo on Wayland

Wayland is the modern Linux display system, used by default in Ubuntu, Fedora and others. It's **private by design**: apps can't look at the screen or control the mouse unless you allow it. That's good for security, and Kairo follows the rules.

## What you'll notice

| Thing | X11 | Wayland |
|---|---|---|
| Screen capture | Works directly | A **"Share your screen"** dialog the first time. Kairo saves a token so you aren't asked every time (if your desktop supports it). |
| Mouse and keyboard control | Works directly | A **"Allow remote control"** dialog (RemoteDesktop portal). **GNOME and KDE only** for now, see [Which desktops](#which-desktops-work). |
| Taking over by moving the mouse | Moving your mouse or typing stops Kairo at once | **Moving the mouse stops Kairo** on GNOME and KDE. **Typing doesn't**: Wayland tells apps nothing about the keyboard. See [Stopping Kairo](#stopping-kairo-on-wayland). |
| Global shortcuts (open Kairo, kill switch) | Work | Kairo asks the desktop for them. A **"Global shortcuts"** dialog appears the first time (KDE, Hyprland, GNOME 48 or newer), and **hold-to-talk works**. On older GNOME, add your own shortcuts that run `kairo-desktop --toggle` and `kairo-desktop --stop` (see below). |
| See-through overlay | Works | **KDE, Sway, Hyprland:** full support via *layer-shell* (M3). **GNOME:** best-effort fullscreen window. It may not stay on top of fullscreen apps. |
| Tray icon | Works | GNOME needs the "AppIndicator" extension. |
| Button names (accessibility tree) | Every app, with positions | Apps running through XWayland (many Electron apps, older programs): the same as X11. **Native Wayland apps** (GTK 4, most GNOME apps, Firefox): Kairo gets their buttons' names but not where they are (Wayland keeps window positions private), so it presses them **by name** through the accessibility system, with no mouse move. The window title comes from the same place. |

## Stopping Kairo on Wayland

On X11 and Windows, Kairo watches your mouse and keyboard: the moment you move or type, it stops and hands control back. Wayland keeps your input private from apps, so Kairo uses a trick: the screen-sharing portal tells it **where the pointer is**. Kairo knows where it last put the pointer, so if the pointer is somewhere else, you moved it, and Kairo stops.

- **Works on:** GNOME and KDE (their portals report the pointer). The log says `pointer_data=true` when the portal session starts.
- **Doesn't notice:** typing on the keyboard, or a mouse move that ends exactly where Kairo put the pointer.

Kairo draws the pointer into its screenshots itself, so the AI still sees it.

Other ways to stop Kairo on Wayland:

- **The stop shortcut** (Ctrl+Alt+Escape by default). Kairo asks the desktop for it (see the next section). On desktops that can't give it, add your own shortcut that runs `kairo-desktop --stop`.
- **The tray:** *Stop Kairo*.
- **Say "stop"** if voice is on.

## Shortcuts

**KDE, Hyprland, and GNOME 48 or newer** (Ubuntu 25.04 and later): when Kairo starts, the desktop shows a **"Global shortcuts"** dialog listing *Open Kairo* and *Stop Kairo* with Kairo's keys (Alt+Space and Ctrl+Alt+Escape unless you changed them). Accept it, or pick other keys there. The desktop then tells Kairo when you press **and release** a key, so **hold-to-talk works**. To change these keys later, use your desktop's settings (GNOME: *Settings → Apps → Kairo*; KDE: *System Settings → Shortcuts*), not Kairo's.

**Older GNOME** (Ubuntu 24.04) has no such dialog. Add the shortcuts yourself:

1. Open *Settings → Keyboard → View and Customize Shortcuts → Custom Shortcuts* and press **+**.
2. Name: `Kairo`. Command: `kairo-desktop --toggle`.
3. Pick the keys, for example **Super+K**.
4. Press **+** again for the stop shortcut: name `Kairo stop`, command `kairo-desktop --stop`, keys for example **Ctrl+Alt+Escape**.

The first opens and closes the typing panel; the second stops whatever Kairo is doing. To talk, press the microphone in the panel: hold-to-talk needs a shortcut that tells Kairo when you let go, which these shortcuts can't do. For hold-to-talk on older GNOME, choose **"Ubuntu on Xorg"** with the gear on the login screen.

## X11 notes

- If Kairo says **"your screen looks blank"**, the screen is asleep or locked. Wake it and try again.
- On the rare X11 desktop whose compositor never shows its pixels to other apps, start Kairo with `KAIRO_X11_CAPTURE=portal`. It then reads the screen through the same ScreenCast portal as on Wayland, which means one "Share your screen" dialog. Mouse and keyboard still go through X11.

## Which desktops work

Kairo sees the screen and moves the mouse through the desktop's *portal*, a helper program that asks you for permission. Each desktop has its own portal, and not all of them can do everything:

| Desktop | Portal package | See the screen | Mouse and keyboard |
|---|---|---|---|
| GNOME | `xdg-desktop-portal-gnome` | ✅ | ✅ |
| KDE Plasma | `xdg-desktop-portal-kde` | ✅ | ✅ |
| Sway and other wlroots desktops | `xdg-desktop-portal-wlr` | ✅ | ❌ not in any release yet (see below) |
| Hyprland | `xdg-desktop-portal-hyprland` | ✅ | ❌ this portal has no remote control |

On Sway and Hyprland Kairo can look at the screen and answer questions about it, but it can't click or type for you. Kairo notices this by itself, says so when a task needs the mouse, and keeps working with the screen only. If you need clicking and typing, log in to an X11 session instead.

- **Sway:** remote control was added to `xdg-desktop-portal-wlr` in December 2026, after its latest release (0.9.0). Once a release with it reaches your distro, Kairo will use it without any change. This hasn't been tested yet.
- **Hyprland:** its portal has global shortcuts, so hold-to-talk works there, but no remote control.

These two desktops haven't been tested with Kairo itself; what's above comes from what their portals offer.

You also need `pipewire` and `wireplumber`, which most modern distros install already.

## Troubleshooting

- **Black screenshots:** the wrong or missing portal backend. Install the one for your desktop and log out and in.
- **Dialog appears every time:** your portal backend ignores restore tokens. Updating it usually helps.
- **Check what Kairo detects:** `kairo-probe env`.
