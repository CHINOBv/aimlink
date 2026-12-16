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
aimlink --print-default-config > ~/.config/aimlink/config.toml
```

1. Start `aimlink`, then start the Remote Play session in chiaki-ng.
2. Focus the stream and **release `F8`** to capture keyboard and mouse.
3. Release `F8` again to get them back.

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

**Analog (Hall effect) keyboards.** The core already accepts per-key
pressure (0-100 %) and applies it to triggers and sticks. Reading it from a
device is not implemented yet, because keyboards expose analog values in
different ways (or not at all); contributions for specific models are
welcome.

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
- Mouse wheel and hot-plugging devices while running are not supported yet;
  restart `aimlink` after connecting a new keyboard or mouse.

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
| `src/adapters/` | evdev input, uinput gamepad and TOML configuration |
| `src/main.rs` | Command line and wiring |
| `config/default.toml` | Built-in configuration |

## License

[MIT](LICENSE)
