# Kairo on Wayland

Wayland is the modern Linux display system, used by default in Ubuntu, Fedora and others. It's **private by design**: apps can't look at the screen or control the mouse unless you allow it. That's good for security, and Kairo follows the rules.

## What you'll notice

| Thing | X11 | Wayland |
|---|---|---|
| Screen capture | Works directly | A **"Share your screen"** dialog the first time. Kairo saves a token so you aren't asked every time (if your desktop supports it). |
| Mouse and keyboard control | Works directly | A **"Allow remote control"** dialog (RemoteDesktop portal). **GNOME and KDE only** for now, see [Which desktops](#which-desktops-work). |
| Taking over by moving the mouse | Moving your mouse or typing stops Kairo at once | **Kairo can't notice it.** Wayland doesn't tell apps what your hands are doing. Stop Kairo with the stop shortcut instead, see [Stopping Kairo](#stopping-kairo-on-wayland). |
| Global shortcuts (open Kairo, kill switch) | Work | Apps can't grab global shortcuts, so **Ctrl+Alt+Escape may do nothing**. Add your own shortcuts that run `kairo-desktop --toggle` and `kairo-desktop --stop` (see below). |
| See-through overlay | Works | **KDE, Sway, Hyprland:** full support via *layer-shell* (M3). **GNOME:** best-effort fullscreen window. It may not stay on top of fullscreen apps. |
| Tray icon | Works | GNOME needs the "AppIndicator" extension. |
| Button names (accessibility tree) | Every app, with positions | Apps running through XWayland (many Electron apps, older programs): the same as X11. **Native Wayland apps** (GTK 4, most GNOME apps, Firefox): Kairo gets their buttons' names but not where they are (Wayland keeps window positions private), so it presses them **by name** through the accessibility system, with no mouse move. The window title comes from the same place. |

## Stopping Kairo on Wayland

On X11 and Windows, Kairo watches your mouse and keyboard: the moment you move or type, it stops and hands control back. **On Wayland it can't do that.** Wayland keeps your input private from apps, and Kairo's own moves arrive through the same "remote control" channel, so it has no way to tell your hand from its own. While Kairo works on Wayland, moving the mouse **does not stop it**; the two of you just fight over the pointer.

So on Wayland, stop Kairo with one of these:

- **The stop shortcut.** Add it once, the same way as below: name `Kairo stop`, command `kairo-desktop --stop`, keys for example **Ctrl+Alt+Escape**. It works like the kill switch.
- **The tray:** *Stop Kairo*.
- **Say "stop"** if voice is on.

## Shortcuts on GNOME (Ubuntu's default)

1. Open *Settings → Keyboard → View and Customize Shortcuts → Custom Shortcuts* and press **+**.
2. Name: `Kairo`. Command: `kairo-desktop --toggle`.
3. Pick the keys, for example **Super+K**.
4. Press **+** again for the stop shortcut: name `Kairo stop`, command `kairo-desktop --stop`, keys for example **Ctrl+Alt+Escape**.

The first opens and closes the typing panel; the second stops whatever Kairo is doing. On KDE, add the same two commands under *System Settings → Shortcuts → Add New → Command or Script*. To talk, press the microphone in the panel: hold-to-talk needs a shortcut that tells Kairo when you let go, which GNOME on Wayland doesn't offer. If you want hold-to-talk, choose **"Ubuntu on Xorg"** (or "GNOME on Xorg") with the gear on the login screen, if your system still has it.

## X11 notes

- If Kairo says **"your screen looks blank"**, the screen is asleep or locked. Wake it and try again.
- On the rare X11 desktop whose compositor never shows its pixels to other apps, start Kairo with `KAIRO_X11_CAPTURE=portal`. It then reads the screen through the same ScreenCast portal as on Wayland, which means one "Share your screen" dialog. Mouse and keyboard still go through X11.

## Which desktops work

Kairo sees the screen and moves the mouse through the desktop's *portal*, a helper program that asks you for permission. Each desktop has its own portal, and not all of them can do everything:

| Desktop | Portal package | See the screen | Mouse and keyboard |
|---|---|---|---|
| GNOME | `xdg-desktop-portal-gnome` | ✅ | ✅ |
| KDE Plasma | `xdg-desktop-portal-kde` | ✅ | ✅ |
| Sway and other wlroots desktops | `xdg-desktop-portal-wlr` | ✅ | ❌ this portal has no remote control |
| Hyprland | `xdg-desktop-portal-hyprland` | ✅ | ❌ not supported or tested yet |

On Sway and Hyprland Kairo can look at the screen and answer questions about it, but it can't click or type for you. If you need that, log in to an X11 session instead.

You also need `pipewire` and `wireplumber`, which most modern distros install already.

## Troubleshooting

- **Black screenshots:** the wrong or missing portal backend. Install the one for your desktop and log out and in.
- **Dialog appears every time:** your portal backend ignores restore tokens. Updating it usually helps.
- **Check what Kairo detects:** `kairo-probe env`.
