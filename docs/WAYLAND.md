# Kairo on Wayland

Wayland is the modern Linux display system, used by default in Ubuntu, Fedora and others. It's **private by design**: apps can't look at the screen or control the mouse unless you allow it. That's good for security, and Kairo follows the rules.

## What you'll notice

| Thing | X11 | Wayland |
|---|---|---|
| Screen capture | Works directly | A **"Share your screen"** dialog the first time. Kairo saves a token so you aren't asked every time (if your desktop supports it). |
| Mouse and keyboard control | Works directly | A **"Allow remote control"** dialog (RemoteDesktop portal) |
| Global hotkey | Works | **GNOME:** apps can't grab global shortcuts. Add your own shortcut (see below). **KDE/Hyprland/Sway:** usually works, or use the same trick. |
| See-through overlay | Works | **KDE, Sway, Hyprland:** full support via *layer-shell* (M3). **GNOME:** best-effort fullscreen window. It may not stay on top of fullscreen apps. |
| Tray icon | Works | GNOME needs the "AppIndicator" extension. |
| Button names (accessibility tree) | Every app, with positions | Apps running through XWayland (many Electron apps, older programs): the same as X11. **Native Wayland apps** (GTK 4, most GNOME apps, Firefox): Kairo gets their buttons' names but not where they are (Wayland keeps window positions private), so it presses them **by name** through the accessibility system, with no mouse move. The window title comes from the same place. |

## A shortcut on GNOME (Ubuntu's default)

1. Open *Settings → Keyboard → View and Customize Shortcuts → Custom Shortcuts* and press **+**.
2. Name: `Kairo`. Command: `kairo-desktop --toggle`.
3. Pick the keys, for example **Super+K**.

It opens and closes the typing panel. To talk, press the microphone in the panel: hold-to-talk needs a shortcut that tells Kairo when you let go, which GNOME on Wayland doesn't offer. If you want hold-to-talk, choose **"Ubuntu on Xorg"** (or "GNOME on Xorg") with the gear on the login screen, if your system still has it.

## X11 notes

- If Kairo says **"your screen looks blank"**, the screen is asleep or locked. Wake it and try again.
- On the rare X11 desktop whose compositor never shows its pixels to other apps, start Kairo with `KAIRO_X11_CAPTURE=portal`. It then reads the screen through the same ScreenCast portal as on Wayland, which means one "Share your screen" dialog. Mouse and keyboard still go through X11.

## Required packages

Install the portal backend for your desktop:

- GNOME: `xdg-desktop-portal-gnome`
- KDE: `xdg-desktop-portal-kde`
- Sway / Hyprland / wlroots: `xdg-desktop-portal-wlr` or `xdg-desktop-portal-hyprland`

plus `pipewire` and `wireplumber`, which are installed on most modern distros.

## Troubleshooting

- **Black screenshots:** the wrong or missing portal backend. Install the one for your desktop and log out and in.
- **Dialog appears every time:** your portal backend ignores restore tokens. Updating it usually helps.
- **Check what Kairo detects:** `kairo-probe env`.
