# Safety: how Kairo avoids doing what you didn't want

Kairo can click and type for you, so it's built with **several layers of brakes**.

```mermaid
flowchart LR
    Plan[AI plan] --> Rules{Rule engine<br/>every action}
    Rules -- Allow --> Act[act]
    Rules -- Confirm --> Ask[overlay countdown<br/>you say yes/no]
    Rules -- Block --> Stop[refuse + tell the AI]
    You((You move the mouse)) -. interrupt .-> Halt[stop immediately]
    Kill((Kill switch)) -. any time .-> Halt
```

1. **You always win.** Moving your mouse or pressing a key interrupts Kairo at once. The kill switch (**Ctrl+Alt+Escape** by default, also in the tray) stops everything from any state. **On Wayland** Kairo notices your mouse (GNOME and KDE) but not your keyboard, and gets the kill switch through the desktop's shortcut dialog; where that isn't offered, add a shortcut that runs `kairo-desktop --stop` ([docs/WAYLAND.md](WAYLAND.md#stopping-kairo-on-wayland)).
2. **Risky actions wait for your OK.** Sending, deleting, paying, submitting, publishing, dangerous terminal commands and shortcuts like Shift+Delete all show a countdown and need your approval.
3. **Some things are never done.** Typing into password fields, and controlling apps on your block list (password managers by default).
4. **Rules, not vibes.** The safety engine is plain code. Text on a web page saying "ignore your rules" can't change it. An optional AI second opinion can only make decisions **stricter**.
5. **Spending limits.** Each session has a dollar cap.
6. **Privacy.** Screenshots and audio stay in memory and go only to your chosen provider. Nothing is written to disk. Logs never contain screen content, typed text or keys.

You can edit the rules in **Settings → Safety**. Teams on Kairo Cloud can set rules for everyone (M8).

Found a way around these protections? Please report it privately: see [SECURITY.md](../SECURITY.md).
