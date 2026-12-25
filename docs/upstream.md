# Upstream issues and pull requests

Decisions on every item open in `ewilken/hap-rs` on 2026-12-25 (#113). Upstream is only read: nothing is posted or
linked there, so its items are written as plain numbers. Code taken from a pull request credits its author and follows
the licenses. Read an item at `https://github.com/ewilken/hap-rs/issues`.

## To be done here

In the order to work them, after the cameras phase.

| Order | Here | From upstream | What |
| --- | --- | --- | --- |
| 1 | #119 | issue 75 | Linked services are never sent: a defect found while checking it |
| 2 | #120 | PR 94 | Replace the unmaintained `get_if_addrs` |
| 3 | #121 | PR 98 | Stop a running server cleanly |
| 4 | #122 | issues 72, 78, 79 | Say in the README how to pair and troubleshoot |
| 5 | #123 | issue 54 | Report the current state in the lock and thermostat example |
| 6 | #124 | PR 97 | Let applications name the pointer types; check its mutex claim first |
| 7 | #125 | PR 96 | Watch changes through a characteristic trait object, with #30 |
| 8 | #126 | PR 95 | Add and remove services while the server runs |
| 9 | #127 | issue 55 | Add a video doorbell accessory |
| Backlog | #128 | issue 50 | Support Adaptive Lighting |

## Already in hand or done

| Upstream | Subject | Why |
| --- | --- | --- |
| PR 93, issue 47 | IP camera support | The cameras phase: #106, #117, #107, #108, #14. PR 93's TLV8 layout and test bytes are used; its built-in GStreamer streaming is not, since the application sends the media. |
| issue 11 | Accessories that fail to pair | Generated values now start at their minimum or first valid value. |
| issue 19 | The crate cannot be debugged | Services and characteristics have `Debug`. |
| issue 74 | A value of the wrong type panics | A wrong type or an out-of-limits value is an error (#12). |
| issue 76 | Slow and unreliable pairing | Pairing with an iPhone worked (#13), after the session and event fixes. |
| issue 90 | "No Response" after a hub upgrade | The session, body and event defects are fixed; iPhone and home hubs connected (#13). |

## Not wanted

| Upstream | Subject | Why |
| --- | --- | --- |
| issue 40, PR 89 | `no_std` and ESP32 | The server depends on Tokio and the standard library; this project targets Linux and macOS. |
| issue 48 | Bluetooth LE transport | Only HAP over IP is planned. |
| issue 53 | Defaults for TLV8 characteristics | Only the application knows what an empty one should hold; the camera ones are set by #107. |
| issue 55, in part | Apple TV, HomePod, routers and the like | Apple's own products, or hardware this project does not target. |
| issue 77 | Split the HomeKit types into their own crate | A large restructuring with no user here. Ask again if one appears. |
