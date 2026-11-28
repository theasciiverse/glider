# Roadmap

Glider is at 0.9.0 (2026-11-28): the whole of Glider 4 plays, from
Calhoun's own files; the Room Editor is still to come. 1.0.0 is when
everything below is in.

## 0.8.0: built

- [x] The play loop translated from Calhoun's Pascal, reading his files
  directly: every built-in house, and any Glider 4 house file from disk
- [x] Sounds and music
- [x] Keyboard (hold or tap), the original's mouse control, gamepad
- [x] Two views: Calhoun's art, and the silhouette view (V switches)
- [x] High scores per house; "Ozma"

## 0.8.1: built

- [x] Gamepads work on Windows: gilrs reads them through XInput, since its
  default (Windows Gaming Input) only reports to a program with a focused
  window of its own, which a terminal game never has

## 0.9.0: the rest of the game (built 2026-11-28)

- [x] Saved games, in Glider 4's own file format; S on the pause screen,
  G on the title screen, or a saved game named on the command line
- [x] Air currents shown, as the original draws them (ppat 128 and 129;
  C or `--air` switches, off by default as in Glider)
- [x] The title screen's idle demos: STR# 131's messages with the balloon,
  'copter and dart, gliders crossing the sky, the cycling frame (Space
  knocks through them)
- [x] Relative mouse control (R switches the mouse between absolute and
  relative, kept in glider.cfg)
- [x] The black-and-white art: a third view (V, `--bw`) from B&W Art,
  with the furniture in QuickDraw's gray patterns

## 1.0.0

- [x] The Room Editor, for building houses (E on the title screen, or
  `--edit`, `--new-house`): built 2026-11-28, from Calhoun's Room Editor 1.03
- [ ] Everything above played through and tuned
