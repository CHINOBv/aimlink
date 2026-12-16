# aimlink

Keyboard and mouse as a virtual gamepad on Linux, with **mouse motion mapped to
the right stick**. Built for PS5 Remote Play through
[chiaki-ng](https://github.com/streetpea/chiaki-ng), where games such as GTA VI
only accept controller input, but it works with anything that reads gamepads
through SDL.

```
keyboard + mouse ──evdev──▶ aimlink ──uinput──▶ virtual Xbox 360 pad ──SDL──▶ chiaki-ng ──▶ PS5
```

## How it works

- Reads keyboards and mice directly from `/dev/input` (works the same on
  Wayland and X11).
- Creates a virtual Xbox 360 pad through `/dev/uinput`. SDL ships a mapping for
  it, so chiaki-ng picks it up with no configuration and merges it with any
  real controller.
- Mouse velocity becomes right-stick deflection: smoothed, shaped by a response
  curve and pushed past the game's inner dead zone.
- **Capture mode** (toggle with `F8` by default): while on, keyboard and mouse
  are grabbed exclusively and drive the gamepad; while off, they go back to
  the desktop and the gamepad stays neutral.

## Setup

1. Let your user read input devices. Some desktops grant access to keyboards
   but not to mice, so add yourself to the `input` group and log in again,
   then check that `aimlink --list-devices` lists your mouse:

   ```fish
   sudo usermod -aG input $USER
   ```

   `/dev/uinput` is usually already accessible to the logged-in user; if
   `aimlink --test-pad` fails, add a udev rule granting it to the `input` group.

2. Build and install:

   ```fish
   cargo install --path .
   ```

3. Check the virtual gamepad: run `aimlink --test-pad` while chiaki-ng (or any
   gamepad tester) is open; the right stick spins for 8 seconds.

## Usage

```fish
aimlink                       # run with ~/.config/aimlink/config.toml or built-in defaults
aimlink --config gta.toml     # run with a specific file
aimlink --list-devices        # keyboards and mice it can use
aimlink --list-keys           # input names accepted in the config
aimlink --analog-monitor      # live key travel of an EPOMAKER HE68
aimlink --ui                  # web UI: 3D gamepad to edit bindings, plus tuning
aimlink --tune                # terminal UI to tune aim, driving and analog keys
aimlink --print-default-config > ~/.config/aimlink/config.toml
```

1. Start `aimlink`, then start the Remote Play session in chiaki-ng.
2. Focus the stream and **release `F8`** to capture keyboard and mouse.
3. Release `F8` again to get them back.

Changes saved to the config file apply while `aimlink` runs, so you can tune
the aim mid-game, by hand or with `aimlink --tune` in another terminal
(↑/↓ select, ←/→ adjust, Shift for bigger steps, `r` resets, `q` quits; it
keeps your comments); an invalid file keeps the previous settings and shows the
error. Device choices (`[devices]`, `[analog]`) and `notifications` apply
after a restart.

**Configuration UI.** `aimlink --ui` opens a local page in your browser with
a 3D gamepad: click a button or stick to see which keys drive it, add an input
by pressing a key, clicking a mouse button or scrolling, and switch between
the on-foot and vehicle layouts. A second section tunes the aim, driving ramps
and analog keys with sliders. Every change is validated and saved at once
(keeping your comments), and a running `aimlink` applies it immediately. The
page is served only on `127.0.0.1` and every change requires the secret token
in the link the command prints; set `AIMLINK_NO_OPEN=1` to only print it. On a computer
shared with other users, set it and paste the link yourself: the browser
launcher's command line, which includes the token, is visible to them.

Set `RUST_LOG=debug` for more detail.

## Default layout (GTA-style)

| Input | Gamepad | | Input | Gamepad |
|---|---|---|---|---|
| WASD | left stick | | Mouse | right stick |
| Left Alt (hold) | walk (45 % stick) | | Left click | R2 (shoot) |
| Left Shift | Cross (sprint) | | Right click | L2 (aim) |
| Space | Square (jump) | | Middle click / C | R3 |
| F | Triangle + vehicle layout | | Mouse side / Tab | L1 (weapon wheel) |
| R | Circle (reload) | | Q | R1 (cover) |
| Left Ctrl | L3 (crouch) | | T / G / X / E | D-pad up / left / down / right |
| Esc | Options | | Backspace | Create |
| Home | PS | | Caps Lock | fix layout (toggle **vehicle**) |
| | | | Wheel up / down | D-pad up / down (one tap per notch) |

**Driving.** F enters or exits a vehicle *and* switches the layout, so W/S
become throttle/brake (R2/L2), Space the handbrake (R1), E the horn (L3) and
H the lights (D-pad right). A desktop notification shows the active layout.

aimlink cannot see the game, so it only knows you left a vehicle when you
press F. After leaving one any other way (falling off a bike, crashing,
dying) the notification still says `vehicle`: press **Caps Lock** to return
to the on-foot layout. Set `notifications = false` to disable the popups.

Any key can trigger several actions with a list, e.g.
`KEY_F = ["triangle", "toggle_layer:vehicle"]`.

**Ramps.** Keys are on/off, so throttle and steering would jump between 0 and
100 %. In the vehicle layout they ramp instead: holding W builds up throttle,
a tap gives a little, and steering eases in and back to centre. Tune or
disable them per layout:

```toml
[ramps.vehicle]
trigger_rise_ms = 350   # throttle/brake from 0 to 100 %
trigger_fall_ms = 100   # back to 0 on release
steer_rise_ms = 180     # centre to full lock
steer_return_ms = 120   # full lock back to centre
```

**Analog keys (EPOMAKER HE68).** Hall effect keyboards measure how deep each
key is pressed. The HE68 (USB `3151:502d`) reports it over a vendor protocol,
which aimlink enables when the keyboard is connected by USB: half pressing W
walks slowly or accelerates halfway, and A/D steer gradually. Configure it in
`[analog]` (keys, dead zone, full travel). Other keyboards keep working
digitally, and with analog keys you may want shorter `[ramps.vehicle]`.

The keyboard's hidraw nodes need a udev rule so your user can open them:

```fish
echo 'KERNEL=="hidraw*", ATTRS{idVendor}=="3151", ATTRS{idProduct}=="502d", TAG+="uaccess"' | sudo tee /etc/udev/rules.d/70-epomaker-he68.rules
sudo udevadm control --reload; sudo udevadm trigger --subsystem-match=hidraw
```

Run `aimlink --analog-monitor` to see the travel of each key live. Notes:

- Closing the Actuation Test in the EPOMAKER Hub turns the stream off for
  every app. Keys pressed past actuation still release normally, but a key
  held only part way could stay pressed until touched again, so keep the Hub
  closed while playing.
- Only keys on the number, Q, A and space rows have a known position; other
  models or keys need their matrix positions added in `src/adapters/he68.rs`.
  Contributions for other analog keyboards are welcome.

## Tuning the aim

All settings live under `[aim]` in the config file. Tune one at a time:

1. `inner_deadzone`: raise it until tiny mouse movements turn the camera
   immediately, lower it if the camera drifts or jumps when you start moving.
2. `sensitivity`: how fast the camera turns for a given mouse speed.
3. `exponent`: below 1 gives more precision on small movements; 1 is linear.
4. `smoothing`: raise it if aiming feels jittery, lower it if it feels laggy.
5. `vertical_ratio` and `invert_y` for vertical feel.

The game's own controller sensitivity, response curve and dead zone also
apply. Setting the in-game dead zone to its minimum and the response curve to
linear (when available) makes the mouse much more predictable.

## Limitations

- A stick encodes turn speed, so very fast flicks are capped at the game's
  maximum turn rate. It will feel close to, but not exactly like, a native PC
  mouse.
- The virtual pad is an Xbox 360 pad: there is no touchpad. Use chiaki-ng's
  own controls for touchpad actions.
- Hot-plugging devices while running is not supported yet; restart
  `aimlink` after connecting a new keyboard or mouse.

## Development

```fish
cargo test
cargo clippy --all-targets -- -D warnings
```

The code follows a ports-and-adapters layout:

| Path | Role |
|---|---|
| `src/domain/` | Pure logic: gamepad state, aim curve, bindings and layers, input mapper |
| `src/ports.rs` | `InputSource`, `VirtualPad` and `Clock` contracts |
| `src/app.rs` | Runtime loop: capture toggle, fixed tick, publish on change |
| `src/adapters/` | evdev input, HE68 analog keys, uinput gamepad, notifications and TOML configuration |
| `ui/` | web configuration UI (vanilla JS, three.js), embedded in the binary |
| `src/main.rs` | Command line and wiring |
| `config/default.toml` | Built-in configuration |

## License

[MIT](LICENSE)

Bundles [three.js](https://threejs.org) r170 (`ui/vendor/three.module.min.js`), MIT License, Copyright 2010-2024 Three.js Authors.
