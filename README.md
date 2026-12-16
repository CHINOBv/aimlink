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

1. Check that your user can read input devices: `aimlink --list-devices`
   must list your keyboard and mouse. Many desktops already grant this; if the
   list is empty, add yourself to the `input` group and log in again:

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
| F | Triangle (enter vehicle) | | Mouse side / Tab | L1 (weapon wheel) |
| R | Circle (reload) | | Q | R1 (cover) |
| Left Ctrl | L3 (crouch) | | T / G / X / E | D-pad up / left / down / right |
| Esc | Options | | Backspace | Create |
| Home | PS | | Caps Lock | toggle **vehicle** layer |

The **vehicle** layer moves throttle and brake to the triggers (W = R2,
S = L2), Space to R1 (handbrake) and H to L3 (horn). Press Caps Lock again to
return to the on-foot layout.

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
